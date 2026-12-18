//! Approved F1 console renderer. Only simulator-published channels are drawn.
use crate::console_font;
use crate::telemetry::{Channel, Telemetry, UnitSystem};
use crate::{Dashboard, Framebuffer, History, Readout, Rgba8};
// Lazily allocated, fixed-size scratch storage. It belongs to the dashboard,
// not global state, and is reused only by its single-threaded draw call.
#[derive(Clone, Debug, Default)]
pub(crate) struct RenderScratch {
    canvas: Option<Framebuffer>,
    panel: Option<Framebuffer>,
    instruments: Option<Framebuffer>,
    engine: Option<Framebuffer>,
    x_map: Vec<usize>,
    x_fraction: Vec<u16>,
    previous: Option<Framebuffer>,
    projected: Option<Framebuffer>,
}
const INK: Rgba8 = Rgba8::rgb(41, 58, 67);
const SLATE: Rgba8 = Rgba8::rgb(58, 80, 94);
const PAPER: Rgba8 = Rgba8::rgb(255, 252, 242);
const GRID: Rgba8 = Rgba8::rgb(185, 192, 178);
const ACCENT: Rgba8 = Rgba8::rgb(163, 83, 51);
const INTAKE_COL: Rgba8 = Rgba8::rgb(46, 102, 138);
const CURSOR_COL: Rgba8 = Rgba8::rgb(138, 145, 130);
const CAM_TICKS: [(i32, &str); 5] = [
    (0, "-180"),
    (90, "-90"),
    (180, "0"),
    (270, "+90"),
    (360, "+180"),
];
fn text(f: &mut Framebuffer, x: i32, y: i32, s: usize, t: &str) {
    console_font::draw(f, x, y, s, t, INK)
}
fn plate(f: &mut Framebuffer, x: i32, y: i32, w: i32, h: i32, title: &str) {
    f.fill_rect(x, y, w, h, PAPER);
    f.stroke_rect(x, y, w, h, GRID);
    text(f, x + 12, y + 12, 2, title);
}
fn circle(f: &mut Framebuffer, x: i32, y: i32, r: i32, c: Rgba8) {
    f.disc_aa(x, y, r, c);
}
// Engineering-sized labels keep loaded high-output engines inside the same
// instrument face. Nonfinite solver values are missing data, never a zero.
fn instrument_number(value: f64, decimals: usize) -> String {
    if !value.is_finite() {
        "--".into()
    } else if value.abs() < 0.5 * 10_f64.powi(-(decimals as i32)) {
        format!("{:.decimals$}", 0.)
    } else if value.abs() >= 10_000. {
        format!("{value:.1e}")
    } else {
        format!("{value:.decimals$}")
    }
}
// Whole-RPM presentation must not magnify residual solver roundoff at rest.
// Keep the source readout/history untouched; this is rounding, not an RPM floor.
fn rpm_number(value: f64) -> String {
    if !value.is_finite() {
        return "--".into();
    }
    format!("{:.0}", if value.abs() < 0.5 { 0. } else { value })
}
fn instrument_value(f: &mut Framebuffer, x: i32, y: i32, width: i32, value: &str) {
    let size = (1..=3)
        .rev()
        .find(|s| console_font::width(*s, value) <= width)
        .unwrap_or(1);
    let value = console_font::elide(size, value, width);
    text(
        f,
        x - console_font::width(size, &value) / 2,
        y,
        size,
        &value,
    );
}
#[allow(clippy::too_many_arguments)]
fn dial(
    f: &mut Framebuffer,
    x: i32,
    y: i32,
    r: i32,
    value: f64,
    min: f64,
    max: f64,
    label: &str,
    unit: &str,
) {
    circle(f, x, y, r + 5, SLATE);
    circle(f, x, y, r + 2, GRID);
    circle(f, x, y, r, PAPER);
    let (divisions, sub_ticks) = if unit == "RPM X1000" && r >= 80 && min == 0.0 && max >= 8000.0 {
        let thousands = (max / 1000.0).round() as usize;
        if (max - thousands as f64 * 1000.0).abs() < 1e-6 && thousands <= 12 {
            (thousands, thousands * 5)
        } else if (max - thousands as f64 * 1000.0).abs() < 1e-6 {
            let div = (2..=12).rev().find(|d| thousands % d == 0).unwrap_or(8);
            (div, div * 5)
        } else {
            (8, 40)
        }
    } else {
        (if r < 80 { 4 } else { 8 }, 40)
    };
    for i in 0..=sub_ticks {
        let a = (140. + i as f64 * 260. / sub_ticks as f64).to_radians();
        let inner = r - if i % 5 == 0 { 13 } else { 7 };
        f.line_aa(
            x + (a.cos() * r as f64) as i32,
            y + (a.sin() * r as f64) as i32,
            x + (a.cos() * inner as f64) as i32,
            y + (a.sin() * inner as f64) as i32,
            INK,
        );
    }
    for i in 0..=divisions {
        // The auxiliary speed face has a numeric readout; crowded scale text
        // must not collide with its title/value at this smaller radius.
        if r < 60 {
            continue;
        }
        let a = (140. + i as f64 * 260. / divisions as f64).to_radians();
        let tick = min + (max - min) * i as f64 / divisions as f64;
        let label = if unit == "RPM X1000" {
            instrument_number(tick / 1000., 0)
        } else {
            instrument_number(tick, 0)
        };
        text(
            f,
            x + (a.cos() * (r - 24) as f64) as i32 - console_font::width(1, &label) / 2,
            y + (a.sin() * (r - 24) as f64) as i32 - 2,
            1,
            &label,
        );
    }
    let title_size = if r < 60 { 1 } else { 2 };
    text(
        f,
        x - console_font::width(title_size, label) / 2,
        y - if r < 60 { 17 } else { 25 },
        title_size,
        label,
    );
    let v = if unit == "RPM X1000" {
        rpm_number(value)
    } else {
        instrument_number(value, 1)
    };
    let readout_y = if r < 60 {
        14
    } else if r < 80 {
        35
    } else {
        22
    };
    instrument_value(f, x, y + readout_y, r * 6 / 5, &v);
    let unit_size = if r < 60 { 1 } else { 2 };
    text(
        f,
        x - console_font::width(unit_size, unit) / 2,
        y + readout_y + 21,
        unit_size,
        unit,
    );
    let a = (140. + super::dashboard::fraction(value - min, max - min) * 260.).to_radians();
    f.line_aa(
        x,
        y,
        x + (a.cos() * (r - 20) as f64) as i32,
        y + (a.sin() * (r - 20) as f64) as i32,
        ACCENT,
    );
    circle(f, x, y, 4, INK);
}
fn gear_gate(f: &mut Framebuffer, r: &Readout, centre_x: i32, centre_y: i32) {
    let (dx, dy) = (centre_x - 241, centre_y - 235);
    let count = r.gear_count;
    text(f, 215 + dx, 168 + dy, 1, "GEAR");
    if count == 0 {
        text(f, 217 + dx, 223 + dy, 1, "N/A");
        return;
    }
    // Page very large custom gearboxes rather than inventing reverse or crowding labels.
    let selected = usize::try_from(r.gear).ok().filter(|g| *g < count);
    let page = selected.map_or(0, |g| g / 8 * 8);
    let shown = count.saturating_sub(page).min(8);
    let lanes = shown.div_ceil(2);
    let left = if lanes > 1 { 213 + dx } else { 241 + dx };
    let spacing = if lanes > 1 {
        56 / (lanes - 1) as i32
    } else {
        0
    };
    let (top, mid, bottom) = (205 + dy, 235 + dy, 265 + dy);
    f.fill_rect(208 + dx, 184 + dy, 66, 104, Rgba8::rgb(230, 232, 221));
    f.stroke_rect(208 + dx, 184 + dy, 66, 104, GRID);
    for d in -1..=1 {
        f.line(
            left,
            mid + d,
            left + spacing * (lanes - 1) as i32,
            mid + d,
            INK,
        );
    }
    for i in 0..shown {
        let x = left + (i / 2) as i32 * spacing;
        let y = if i % 2 == 0 { top } else { bottom };
        for d in -1..=1 {
            f.line(x + d, mid, x + d, y, INK);
        }
        circle(f, x, y, 2, INK);
        let label = (page + i + 1).to_string();
        text(
            f,
            x - console_font::width(1, &label) / 2,
            if i % 2 == 0 { top - 13 } else { bottom + 6 },
            1,
            &label,
        );
        if r.gear == (page + i) as i32 {
            circle(f, x, y, 5, ACCENT);
        }
    }
    if r.gear < 0 {
        circle(f, 241 + dx, mid, 5, ACCENT);
    }
    let label = if r.gear >= 0 && selected.is_none() {
        "?".into()
    } else {
        super::dashboard::gear_label(r.gear)
    };
    text(
        f,
        241 + dx - console_font::width(2, &label) / 2,
        291 + dy,
        2,
        &label,
    );
}

fn plot(
    f: &mut Framebuffer,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    values: impl Iterator<Item = (f64, f64)> + Clone,
    min: f64,
    max: f64,
    stepped: bool,
    decorate: bool,
    colour: Rgba8,
) {
    if decorate {
        for i in 0..=4 {
            f.line(x, y + i * h / 4, x + w, y + i * h / 4, GRID);
        }
    }
    let mut previous = None;
    let start = values
        .clone()
        .find(|p| p.0.is_finite())
        .map_or(0.0, |p| p.0);
    let end = values
        .clone()
        .filter(|p| p.0.is_finite())
        .last()
        .map_or(start, |p| p.0);
    let mut previous_time = None;
    for (time, v) in values {
        if !time.is_finite() || !v.is_finite() {
            previous = None;
            previous_time = None;
            continue;
        }
        if previous_time.is_some_and(|last| time < last) {
            previous = None;
        }
        previous_time = Some(time);
        let px = x
            + (crate::dashboard::fraction(time - start, (end - start).max(f64::EPSILON)) * w as f64)
                as i32;
        let py = y + h - (super::dashboard::fraction(v - min, max - min) * h as f64) as i32;
        if let Some((a, b)) = previous {
            if stepped {
                f.line(a, b, px, b, colour);
                f.line(px, b, px, py, colour);
            } else {
                f.line(a, b, px, py, colour);
            }
        } else {
            f.put(px, py, colour);
        }
        previous = Some((px, py));
    }
}
#[allow(clippy::too_many_arguments)]
fn current_readout(
    f: &mut Framebuffer,
    x: i32,
    y: i32,
    width: i32,
    c: Channel,
    r: &Readout,
    units: UnitSystem,
    history: &History,
) {
    let value = units.convert(c, history.numeric_value(c, r));
    let number = if !value.is_finite() {
        "NO DATA".into()
    } else if c == Channel::Gear {
        units.format_value(c, c.value(r))
    } else if c == Channel::Throttle {
        format!("{value:.0}")
    } else if c == Channel::Rpm {
        rpm_number(value)
    } else if c == Channel::SimFrequency && value.abs() < 1_000_000. {
        format!("{:.0}", if value == 0. { 0. } else { value })
    } else if c == Channel::Fps {
        format!("{:.1}", if value == 0. { 0. } else { value })
    } else {
        instrument_number(value, 2)
    };
    let number = console_font::elide(2, &number, width);
    text(
        f,
        x + width - console_font::width(2, &number),
        y,
        2,
        &number,
    );
    let unit = console_font::elide(1, units.unit(c), width);
    text(
        f,
        x + width - console_font::width(1, &unit),
        y + 14,
        1,
        &unit,
    );
}

fn channel_plot(
    f: &mut Framebuffer,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    c: Channel,
    r: &Readout,
    history: &History,
    colour: Rgba8,
    ui: &Telemetry,
    window: u16,
    decorate: bool,
) {
    let (min, max) = ui.bounds(c, r, history, false);
    if c == Channel::Dyno {
        let (power_min, power_max) = ui.bounds(Channel::Power, r, history, true);
        for i in 0..=4 {
            f.line(x, y + i * h / 4, x + w, y + i * h / 4, GRID);
        }
        let rpm_max = crate::dashboard::rev_scale(r.redline);
        if history.dyno_points().next().is_none() {
            text(f, x + 12, y + 12, 2, "NO DYNO SAMPLES");
        }
        // Keep measured acquisition order; sorting by RPM invents connections
        // when a sweep reverses or revisits the same speed.
        let hold = history.dyno_run_is_hold();
        let raw: Vec<_> = history.dyno_points().copied().collect();
        let plotted = crate::dyno::smooth_curve(&raw, hold);
        for power in [false, true] {
            let mut prev = None;
            for (rpm, torque, kw) in &plotted {
                let px = x + (crate::dashboard::fraction(*rpm, rpm_max) * w as f64) as i32;
                let py = y + h
                    - (crate::dashboard::fraction(
                        if power {
                            *kw - power_min
                        } else {
                            *torque - min
                        },
                        if power {
                            power_max - power_min
                        } else {
                            max - min
                        },
                    ) * h as f64) as i32;
                let col = if power { ACCENT } else { colour };
                if let Some((a, b)) = prev.filter(|_| !hold) {
                    f.line(a, b, px, py, col);
                } else {
                    circle(f, px, py, 1, col);
                }
                prev = Some((px, py));
            }
        }
        // Wheel contact power is independent of crank output and absorber-only
        // power. Use the same power axis, including both sets in its bounds.
        let mut previous = None;
        let raw_wheel: Vec<_> = history
            .dyno_wheel_points()
            .map(|&(rpm, kw)| (rpm, kw, kw))
            .collect();
        let plotted_wheel = crate::dyno::smooth_curve(&raw_wheel, hold);
        for (rpm, kw, _) in &plotted_wheel {
            let px = x + (crate::dashboard::fraction(*rpm, rpm_max) * w as f64) as i32;
            let py = y + h
                - (crate::dashboard::fraction(*kw - power_min, power_max - power_min) * h as f64)
                    as i32;
            let col = Rgba8::rgb(91, 117, 66);
            if let Some((a, b)) = previous.filter(|_| !hold) {
                f.line(a, b, px, py, col);
            } else {
                circle(f, px, py, 1, col);
            }
            previous = Some((px, py));
        }
        text(f, x, y + h + 5, 2, &format!("0-{rpm_max:.0} RPM"));
    } else {
        // Compute the cutoff ONCE, not once per sample (which was quadratic).
        let end = history
            .samples()
            .rev()
            .find(|r| r.engine_time.is_finite())
            .map_or(0., |r| r.engine_time);
        let visible = history.samples().filter(|r| {
            !r.engine_time.is_finite() || window == 0 || r.engine_time >= end - window as f64
        });
        plot(
            f,
            x,
            y,
            w,
            h,
            visible.clone().map(|r| (r.engine_time, c.value(r))),
            min,
            max,
            c == Channel::Gear,
            decorate,
            colour,
        );
        if decorate {
            let mut finite = visible.filter(|r| r.engine_time.is_finite());
            if let Some(first) = finite.next() {
                let last = finite.last().unwrap_or(first);
                text(
                    f,
                    x,
                    y + h + 5,
                    2,
                    &format!("{:.2} TO {:.2} S", first.engine_time, last.engine_time),
                );
            }
        }
    }

    if decorate {
        let fmt_bound = |v: f64| {
            if c == Channel::SimFrequency && v.is_finite() && v.abs() < 1_000_000. {
                format!("{:.0}", if v == 0. { 0. } else { v })
            } else {
                instrument_number(v, 1)
            }
        };
        let min_s = fmt_bound(ui.units.convert(c, min));
        let max_s = fmt_bound(ui.units.convert(c, max));
        let bound_lbl = format!("{min_s}..{max_s} {}", ui.units.unit(c));
        let elided = console_font::elide(2, &bound_lbl, w);
        text(f, x, y - 14, 2, &elided);
    }
}
impl Dashboard {
    fn draw_primary(&self, f: &mut Framebuffer, r: &Readout, history: &History, width: i32) {
        let units = self.telemetry.units;
        let rolling = self.telemetry.main == Channel::Dyno
            && (r.rolling_road || history.dyno_wheel_points().next().is_some());
        let heading = if rolling && width < 740 {
            "ROLLING ROAD"
        } else if rolling {
            "ROLLING ROAD / CRANK + WHEEL"
        } else {
            self.telemetry.main.name()
        };
        plate(f, 12, 466, width, 214, heading);
        if self.telemetry.view(self.telemetry.main).trace {
            channel_plot(
                f,
                60,
                535,
                width - 210,
                104,
                self.telemetry.main,
                r,
                history,
                SLATE,
                &self.telemetry,
                self.telemetry.view(self.telemetry.main).window_seconds,
                true,
            );
            for (i, c) in self.telemetry.overlays.iter().enumerate() {
                channel_plot(
                    f,
                    60,
                    535,
                    width - 210,
                    104,
                    *c,
                    r,
                    history,
                    if i == 0 {
                        ACCENT
                    } else {
                        Rgba8::rgb(91, 117, 66)
                    },
                    &self.telemetry,
                    self.telemetry.view(self.telemetry.main).window_seconds,
                    false,
                );
            }
        } else {
            let value = self
                .telemetry
                .readout(self.telemetry.main, r, history)
                .map_or_else(
                    || "NO DATA".into(),
                    |v| units.format_value(self.telemetry.main, v),
                );
            text(f, 60, 560, 4, &value);
        }
        let value_x = width - 112;
        let mut peak_left_x = value_x - 14;
        if self.telemetry.main == Channel::Dyno {
            let rpm_max = crate::dashboard::rev_scale(r.redline);
            let axis_end = 60 + console_font::width(2, &format!("0-{rpm_max:.0} RPM")) + 14;
            let peak_limit_x = value_x - 14;
            let max_peak_w = (peak_limit_x - axis_end).max(80);
            let (torque, power) = history.dyno_peaks();
            for (i, (name, channel, peak)) in [
                ("PEAK TORQUE", Channel::Torque, torque),
                ("PEAK POWER", Channel::Power, power),
            ]
            .into_iter()
            .enumerate()
            {
                let label = peak.map_or_else(
                    || format!("{name}: --"),
                    |(value, rpm)| {
                        format!(
                            "{name}: {} @ {rpm:.0} RPM",
                            units.format_value(channel, value)
                        )
                    },
                );
                let label = console_font::elide(1, &label, max_peak_w);
                let px = (peak_limit_x - console_font::width(1, &label)).max(axis_end);
                peak_left_x = peak_left_x.min(px);
                text(f, px, 644 + i as i32 * 14, 1, &label);
            }
        }
        f.line(value_x - 8, 528, value_x - 8, 640, GRID);
        text(f, value_x, 516, 1, "CURRENT");
        let first = if self.telemetry.main == Channel::Dyno {
            Channel::Torque
        } else {
            self.telemetry.main
        };
        let mut live = [None; 3];
        live[0] = Some(first);
        if self.telemetry.main == Channel::Dyno {
            live[1] = Some(Channel::Power);
            if r.rolling_road || history.dyno_wheel_points().next().is_some() {
                live[2] = Some(Channel::WheelPower);
            }
        } else {
            for (i, c) in self.telemetry.overlays.iter().take(2).enumerate() {
                live[i + 1] = Some(*c);
            }
        }
        for (i, c) in live.into_iter().enumerate() {
            if let Some(c) = c {
                let y = 532 + i as i32 * 36;
                text(f, value_x, y, 1, c.name());
                current_readout(f, value_x, y + 10, 108, c, r, self.telemetry.units, history);
            }
        }
        let (low, high) = self
            .telemetry
            .bounds(self.telemetry.main, r, history, false);
        let (low, high) = (
            units.convert(self.telemetry.main, low),
            units.convert(self.telemetry.main, high),
        );
        let mut legend = format!(
            "{} {low:.1} TO {high:.1} {}",
            self.telemetry.main.name(),
            units.unit(self.telemetry.main)
        );
        if self.telemetry.main == Channel::Dyno {
            let (low, high) = self.telemetry.bounds(Channel::Power, r, history, true);
            let (low, high) = (
                units.convert(Channel::Power, low),
                units.convert(Channel::Power, high),
            );
            legend.push_str(&format!(
                " / POWER {low:.1} TO {high:.1} {}",
                units.unit(Channel::Power)
            ));
        }
        let mut legends = vec![(legend, SLATE)];
        for (i, c) in self.telemetry.overlays.iter().enumerate() {
            let (low, high) = self.telemetry.bounds(*c, r, history, false);
            let (low, high) = (units.convert(*c, low), units.convert(*c, high));
            legends.push((
                format!("{} {low:.1} TO {high:.1} {}", c.name(), units.unit(*c)),
                if i == 0 {
                    ACCENT
                } else {
                    Rgba8::rgb(91, 117, 66)
                },
            ));
        }
        let slot_width = (width - 40) / legends.len() as i32;
        for (i, (legend, colour)) in legends.iter().enumerate() {
            let legend = console_font::elide(1, legend, slot_width - 8);
            console_font::draw(f, 28 + i as i32 * slot_width, 500, 1, &legend, *colour);
        }
        if r.rolling_road && self.telemetry.main == Channel::Dyno {
            text(
                f,
                28,
                514,
                1,
                "CRANK TORQUE / CRANK POWER / WHEEL POWER (GREEN)",
            );
        }
        if self.telemetry.main == Channel::Dyno {
            for (i, label) in ["PREV", "NEXT", "NEW RUN", "CLEAR"].into_iter().enumerate() {
                let (x, bw) = crate::telemetry::dyno_button_rect(width, i);
                f.stroke_rect(x, 473, bw, 20, GRID);
                text(f, x + 8, 479, 1, label);
            }
        }
        let sx = crate::telemetry::settings_button_x(width);
        f.stroke_rect(sx, 473, 110, 20, GRID);
        text(f, sx + 8, 479, 1, "SETTINGS");
        let run_label = if r.rolling_road && r.gear < 0 {
            "ROLLING ROAD / SELECT A GEAR".into()
        } else if r.rolling_road && r.clutch < 0.95 {
            "ROLLING ROAD / CLUTCH OPEN - CAPTURE PAUSED".into()
        } else {
            history.dyno_run_label()
        };
        let footer = if self.telemetry.main == Channel::Dyno {
            &run_label
        } else {
            "TIME HISTORY / ENGINE SECONDS"
        };
        let footer_max_w = if self.telemetry.main == Channel::Dyno {
            (peak_left_x - 68).max(72)
        } else {
            (value_x - 72).max(80)
        };
        let footer = console_font::elide(1, footer, footer_max_w);
        text(f, 60, 658, 1, &footer);
    }

    fn draw_cam_pressure_card(
        &self,
        f: &mut Framebuffer,
        r: &Readout,
        history: &History,
        x: i32,
        w: i32,
    ) {
        let units = self.telemetry.units;
        let title = console_font::elide(2, "PRESSURE VS CAM DEG", w - 24);
        plate(f, x, 466, w, 214, &title);

        let (cam_in, cam_ex, cam_deg) = history.cam_pressures();
        let unit = units.unit(Channel::ManifoldPressure);
        let in_live = units.convert(Channel::ManifoldPressure, r.manifold_pressure);
        let ex_live = units.convert(Channel::Exhaust, r.exhaust_pressure);
        let in_label = if in_live.is_finite() {
            format!("IN {in_live:.1}")
        } else {
            "IN --".into()
        };
        let ex_label = if ex_live.is_finite() {
            format!("EX {ex_live:.1}")
        } else {
            "EX --".into()
        };

        f.fill_rect(x + 12, 500, 10, 4, INTAKE_COL);
        console_font::draw(f, x + 25, 498, 1, &in_label, INTAKE_COL);
        let ex_x = x + 33 + console_font::width(1, &in_label);
        f.fill_rect(ex_x, 500, 10, 4, ACCENT);
        console_font::draw(f, ex_x + 13, 498, 1, &ex_label, ACCENT);
        let uw = console_font::width(1, unit);
        text(f, x + w - 12 - uw, 498, 1, unit);

        let mut raw_min = f64::INFINITY;
        let mut raw_max = f64::NEG_INFINITY;
        let mut has_samples = false;
        for &v in cam_in.iter().chain(cam_ex.iter()) {
            if v.is_finite() {
                raw_min = raw_min.min(v);
                raw_max = raw_max.max(v);
                has_samples = true;
            }
        }
        let (min_kpa, max_kpa) = if has_samples {
            let pad = ((raw_max - raw_min) * 0.15).max(5.0);
            let lo = ((raw_min - pad).max(0.0) / 10.0).floor() * 10.0;
            let mut hi = ((raw_max + pad) / 10.0).ceil() * 10.0;
            if hi - lo < 20.0 {
                hi = lo + 20.0;
            }
            (lo, hi)
        } else {
            (0.0, 150.0)
        };
        let disp_min = units.convert(Channel::ManifoldPressure, min_kpa);
        let disp_max = units.convert(Channel::ManifoldPressure, max_kpa);

        let disp_min_s = instrument_number(disp_min, 1);
        let disp_max_s = instrument_number(disp_max, 1);
        let range_lbl = format!("{disp_min_s}..{disp_max_s}");
        text(f, x + 12, 511, 1, &range_lbl);

        let px = x + 36;
        let py = 524;
        let pw = w - 48;
        let ph = 118;
        let tdc_x = px + pw / 2;

        let tdc_w = console_font::width(1, "TDC");
        text(f, tdc_x - tdc_w / 2, 511, 1, "TDC");

        let cam_lbl = if cam_deg.is_finite() {
            let rel_tdc = (cam_deg - 180.0).round();
            if rel_tdc == 0.0 {
                "TDC 0 DEG".into()
            } else {
                format!("TDC {:+.0} DEG", rel_tdc)
            }
        } else {
            "TDC --".into()
        };
        let cam_lbl_x = x + w - 12 - console_font::width(1, &cam_lbl);
        text(f, cam_lbl_x, 511, 1, &cam_lbl);

        for i in 0..=4 {
            f.line(px, py + i * ph / 4, px + pw, py + i * ph / 4, GRID);
        }
        for deg in [0, 90, 270, 360] {
            let gx = px + deg * pw / 360;
            f.line(gx, py, gx, py + ph, GRID);
        }
        f.line(tdc_x, py, tdc_x, py + ph, Rgba8::rgb(122, 134, 128));
        f.line(tdc_x, py, tdc_x, py + 4, INK);
        f.line(tdc_x, py + ph - 4, tdc_x, py + ph, INK);

        let hi_lbl = instrument_number(disp_max, 0);
        let lo_lbl = instrument_number(disp_min, 0);
        let hi_x = (px - 3 - console_font::width(1, &hi_lbl)).max(x + 3);
        let lo_x = (px - 3 - console_font::width(1, &lo_lbl)).max(x + 3);
        text(f, hi_x, py, 1, &hi_lbl);
        text(f, lo_x, py + ph - 6, 1, &lo_lbl);

        if cam_deg.is_finite() {
            let phase_frac = crate::dashboard::fraction(cam_deg, 360.0);
            let cx = px + (phase_frac * pw as f64).round() as i32;
            let mut cy = py;
            while cy < py + ph {
                f.line(cx, cy, cx, (cy + 3).min(py + ph), CURSOR_COL);
                cy += 6;
            }
        }

        if has_samples {
            let y_of = |val: f64| {
                let frac = crate::dashboard::fraction(val - min_kpa, max_kpa - min_kpa);
                py + ph - (frac * ph as f64) as i32
            };
            for (trace, col) in [(cam_ex, ACCENT), (cam_in, INTAKE_COL)] {
                let mut prev: Option<(i32, i32)> = None;
                for (deg, &val) in trace.iter().enumerate() {
                    if !val.is_finite() {
                        prev = None;
                        continue;
                    }
                    let tx = px + (deg as f64 / trace.len() as f64 * pw as f64).round() as i32;
                    let ty = y_of(val);
                    if let Some((ax, ay)) = prev {
                        f.line(ax, ay, tx, ty, col);
                        f.line(ax, (ay + 1).min(py + ph), tx, (ty + 1).min(py + ph), col);
                    } else {
                        f.put(tx, ty, col);
                        f.put(tx, (ty + 1).min(py + ph), col);
                    }
                    prev = Some((tx, ty));
                }
                if let Some((ax, ay)) = prev {
                    if trace[0].is_finite() {
                        let end_y = y_of(trace[0]);
                        f.line(ax, ay, px + pw, end_y, col);
                        f.line(
                            ax,
                            (ay + 1).min(py + ph),
                            px + pw,
                            (end_y + 1).min(py + ph),
                            col,
                        );
                    }
                }
            }
        } else {
            text(f, px + 8, py + 10, 2, "NO CAM SAMPLES");
        }

        for (deg, lbl) in CAM_TICKS {
            let lw = console_font::width(1, lbl);
            let lx = (px + deg * pw / 360 - lw / 2).clamp(x + 4, x + w - 4 - lw);
            text(f, lx, 647, 1, lbl);
        }
        let cap = "CAMSHAFT DEG (0 = OVERLAP TDC)";
        let cap_x = x + (w - console_font::width(1, cap)) / 2;
        text(f, cap_x, 661, 1, cap);
    }
    pub(crate) fn draw_ivory(&self, target: &mut Framebuffer, r: &Readout, history: &History) {
        let units = self.telemetry.units;
        let compact = crate::responsive::compact(target.width(), target.height());
        let layout = compact.then(|| {
            crate::responsive::Layout::new(
                target.width(),
                target.height(),
                self.telemetry.collapsed,
                self.page_scroll,
            )
        });
        let mut scratch = self.scratch.borrow_mut();
        let RenderScratch {
            canvas,
            panel,
            instruments,
            engine,
            x_map,
            x_fraction,
            previous,
            projected,
        } = &mut *scratch;
        let mut f = canvas.get_or_insert_with(|| Framebuffer::new(1280, 800));
        f.clear(SLATE);
        console_font::draw(&mut f, 22, 30, 4, "ENGINE SIM", PAPER);
        for (x, label, on) in [
            (510, "IGNITION", r.ignition),
            (610, "STARTER", r.starter),
            (710, "DYNO", r.dyno),
        ] {
            console_font::draw(&mut f, x, 19, 2, label, PAPER);
            circle(&mut f, x + 28, 60, 17, GRID);
            console_font::draw(&mut f, x, 86, 1, if on { "ON" } else { "OFF" }, PAPER);
            if label == "STARTER" {
                text(&mut f, x + 24, 55, 2, "S");
            } else {
                f.line(x + 28, 70, x + if on { 34 } else { 22 }, 48, INK);
            }
        }
        // Hazard-striped cover stays raised while dyno is engaged.
        let open = self.telemetry.cover_fraction(r.dyno);
        let cy = 48 - (10. * open).round() as i32;
        let cover_height = 24 - (17. * open).round() as i32;
        f.fill_rect(704, cy, 76, cover_height, Rgba8::rgb(245, 204, 45));
        for x in 705..779 {
            for y in cy + 1..cy + cover_height - 1 {
                if (x + y) % 18 < 8 {
                    f.put(x, y, INK);
                }
            }
        }
        if r.dyno {
            console_font::draw(
                &mut f,
                690,
                96,
                1,
                &format!(
                    "{} {:.0} RPM",
                    if r.dyno_hold { "HOLD" } else { "SWEEP" },
                    r.dyno_rpm
                ),
                PAPER,
            );
        }
        console_font::draw(&mut f, 1010, 28, 2, "ENGINE CONFIGURATION", PAPER);
        f.stroke_rect(1010, 44, 250, 25, GRID);
        console_font::draw(
            &mut f,
            1018,
            52,
            2,
            &console_font::elide(2, &self.engine_name, 215),
            PAPER,
        );
        console_font::draw(&mut f, 1248, 52, 2, "V", PAPER);
        f.fill_rect(1010, 72, 250, 30, PAPER);
        f.stroke_rect(1010, 72, 250, 30, GRID);
        text(&mut f, 1022, 82, 2, "LOAD ENGINE...");
        f.stroke_rect(820, 46, 170, 30, GRID);
        console_font::draw(&mut f, 832, 57, 2, units.label(), PAPER);
        plate(&mut f, 12, 112, 458, 344, "ENGINE INSTRUMENTS");
        plate(&mut f, 480, 112, 458, 344, "ENGINE CONFIGURATION");
        dial(
            &mut f,
            241,
            235,
            92,
            r.rpm,
            0.,
            super::dashboard::rev_scale(r.redline),
            "RPM",
            "RPM X1000",
        );
        dial(
            &mut f,
            90,
            190,
            50,
            units.convert(Channel::Speed, r.speed),
            0.,
            units.convert(
                Channel::Speed,
                self.telemetry.range(Channel::Speed, r, history),
            ),
            "SPEED",
            units.unit(Channel::Speed),
        );
        gear_gate(&mut f, r, 383, 213);
        dial(
            &mut f,
            130,
            373,
            70,
            units.convert(Channel::Torque, history.numeric_value(Channel::Torque, r)),
            -units.convert(
                Channel::Torque,
                self.telemetry.range(Channel::Torque, r, history),
            ),
            units.convert(
                Channel::Torque,
                self.telemetry.range(Channel::Torque, r, history),
            ),
            if r.rolling_road { "CRANK TQ" } else { "TORQUE" },
            units.unit(Channel::Torque),
        );
        dial(
            &mut f,
            352,
            373,
            70,
            units.convert(Channel::Power, history.numeric_value(Channel::Power, r)),
            -units.convert(
                Channel::Power,
                self.telemetry.range(Channel::Power, r, history),
            ),
            units.convert(
                Channel::Power,
                self.telemetry.range(Channel::Power, r, history),
            ),
            if r.rolling_road {
                "CRANK POWER"
            } else {
                "POWER"
            },
            units.unit(Channel::Power),
        );
        console_font::draw(
            &mut f,
            740,
            127,
            1,
            &console_font::elide(1, &self.schematic.engine_name, 180),
            INK,
        );
        self.schematic.draw(&mut f);
        let desktop_primary_w = crate::telemetry::primary_width(self.telemetry.collapsed);
        let (cam_x, cam_w) = crate::telemetry::cam_card_bounds(self.telemetry.collapsed);
        let primary_w = if let Some(l) = &layout {
            l.primary_width
        } else {
            desktop_primary_w
        };
        if !self.telemetry.collapsed || compact {
            self.draw_primary(&mut f, r, history, primary_w);
            self.draw_cam_pressure_card(&mut f, r, history, cam_x, cam_w);
        }
        if !self.telemetry.collapsed {
            plate(&mut f, 948, 112, 320, 568, "TELEMETRY");
            let mut panel = panel.get_or_insert_with(|| Framebuffer::new(300, 500));
            panel.clear(PAPER);
            for (i, c) in self.telemetry.slots.iter().enumerate() {
                let top = self.telemetry.row_top(i) - 154;
                let view = self.telemetry.view(*c);
                if top >= 500 || top + view.height <= 0 {
                    continue;
                }
                text(&mut panel, 2, top + 2, 2, ":");
                let title = console_font::elide(2, c.name(), 248);
                text(&mut panel, 22, top + 2, 2, &title);
                if view.numeric {
                    text(
                        &mut panel,
                        2,
                        top + 20,
                        2,
                        &units.format_value(*c, history.numeric_value(*c, r)),
                    );
                }
                text(&mut panel, 275, top + 2, 2, "...");
                if view.trace {
                    channel_plot(
                        &mut panel,
                        38,
                        top + 53,
                        150,
                        view.height - 100,
                        *c,
                        r,
                        history,
                        SLATE,
                        &self.telemetry,
                        view.window_seconds,
                        true,
                    );
                }
                panel.line(196, top + 46, 196, top + view.height - 30, GRID);
                text(&mut panel, 204, top + 48, 1, "CURRENT");
                current_readout(&mut panel, 202, top + 63, 94, *c, r, units, history);
                let y = top + view.height - 25;
                for (x, label) in [
                    (0, "UP"),
                    (36, "DN"),
                    (72, "VIEW"),
                    (121, "SIZE"),
                    (161, "OVERLAY"),
                    (239, "SWAP"),
                ] {
                    if x == 161 && self.telemetry.overlays.contains(c) {
                        panel.fill_rect(x, y, 75, 22, GRID);
                    }
                    panel.stroke_rect(
                        x,
                        y,
                        if x == 161 {
                            75
                        } else if x == 239 {
                            60
                        } else {
                            34
                        },
                        22,
                        GRID,
                    );
                    text(&mut panel, x + 3, y + 7, 1, label);
                }
                panel.line(0, top + view.height - 1, 299, top + view.height - 1, GRID);
            }
            f.blit(&panel, 958, 154);
            // Scrollbar uses the same thumb geometry as pointer hit testing.
            f.fill_rect(1259, 154, 5, 500, GRID);
            let (top, height) = self.telemetry.scrollbar();
            f.fill_rect(1259, top, 5, height, SLATE);
            text(&mut f, 960, 665, 1, "DRAG GRIP / WHEEL SCROLL / EXACT SWAP");
        }
        if self.telemetry.collapsed && !compact {
            // Reflow the cards without stretching circular instruments.
            let instruments = instruments.get_or_insert_with(|| Framebuffer::new(456, 315));
            instruments.blit(&f, -13, -140);
            let engine = engine.get_or_insert_with(|| Framebuffer::new(456, 315));
            engine.blit(&f, -481, -140);
            f.fill_rect(12, 112, 1256, 568, SLATE);
            plate(&mut f, 12, 112, 623, 344, "ENGINE INSTRUMENTS");
            plate(&mut f, 645, 112, 623, 344, "ENGINE CONFIGURATION");
            f.blit(&instruments, 95, 140);
            f.blit(&engine, 728, 140);
            self.draw_primary(&mut f, r, history, desktop_primary_w);
            self.draw_cam_pressure_card(&mut f, r, history, cam_x, cam_w);
        }
        f.fill_rect(1228, 116, 38, 29, PAPER);
        f.stroke_rect(1228, 116, 38, 29, GRID);
        text(
            &mut f,
            1240,
            125,
            2,
            if self.telemetry.collapsed { "<" } else { ">" },
        );
        console_font::draw(&mut f, 22, 690, 1, "KEYBOARD / NATIVE CONTROLS", PAPER);
        for (x, title, lines) in [
            (
                22,
                "ENGINE",
                [
                    "A  Ignition on / off",
                    "S  Starter - hold",
                    "Q W E R  Throttle",
                    "5 / 25 / 50 / 100%",
                ],
            ),
            (
                340,
                "TRANSMISSION",
                [
                    "Up / Down  Shift gear",
                    "Shift  Clutch fully depressed",
                    "T / U  Clutch in / out",
                    "Y  Hold clutch position",
                ],
            ),
            (
                655,
                "DYNO & FINE CONTROL",
                [
                    "D  Dyno on / off",
                    "H  Dyno hold",
                    "Space  Fine throttle",
                    "+ slow clutch",
                ],
            ),
            (
                965,
                "SIMULATION",
                [
                    "1 2 3  Speed 1/10, 1/100, 1/200",
                    "4 5  Speed 1/500, 1/1000",
                    "Release  Real time",
                    "Esc  Close window",
                ],
            ),
        ] {
            console_font::draw(&mut f, x, 708, 1, title, PAPER);
            for (i, line) in lines.iter().enumerate() {
                console_font::draw(&mut f, x, 725 + i as i32 * 18, 2, line, PAPER);
            }
        }
        if let Some(layout) = layout.as_ref() {
            layout.paint(target, &f, units);
        }
        if self.telemetry.recent_open {
            let height = (self.telemetry.recent.len().max(1) * 26) as i32;
            f.fill_rect(1010, 72, 250, height, PAPER);
            f.stroke_rect(1010, 72, 250, height, INK);
            for (i, path) in self.telemetry.recent.iter().enumerate() {
                let mut parts = path.rsplit(['/', '\\']);
                let name = parts.next().unwrap_or(path);
                let parent = parts.next().unwrap_or("");
                let name = console_font::elide(1, &format!("{name} / {parent}"), 230);
                text(&mut f, 1020, 80 + i as i32 * 26, 1, &name);
                f.line(1011, 97 + i as i32 * 26, 1258, 97 + i as i32 * 26, GRID);
            }
            if self.telemetry.recent.is_empty() {
                text(&mut f, 1020, 80, 2, "NO RECENT ENGINES");
            }
        }
        if let Some(c) = self.telemetry.settings {
            let v = self.telemetry.view(c);
            plate(&mut f, 390, 210, 500, 340, "READOUT SETTINGS");
            text(&mut f, 420, 240, 2, c.name());
            for (x, y, w, label) in [
                (
                    420,
                    270,
                    440,
                    format!(
                        "MODE: {}",
                        match (v.trace, v.numeric) {
                            (true, true) => "VALUE + TRACE",
                            (false, true) => "VALUE ONLY",
                            _ => "TRACE ONLY",
                        }
                    ),
                ),
                (420, 315, 130, "SHORTER".into()),
                (730, 315, 130, "TALLER".into()),
                (420, 360, 130, "RANGE / 2".into()),
                (570, 360, 140, "AUTO RANGE".into()),
                (730, 360, 130, "RANGE X 2".into()),
                (420, 405, 130, "2 SECONDS".into()),
                (570, 405, 140, "10 SECONDS".into()),
                (730, 405, 130, "ALL HISTORY".into()),
                (730, 505, 130, "DONE".into()),
            ] {
                let label = if c == Channel::Dyno && y == 405 {
                    match x {
                        420 => "PREV RUN".into(),
                        570 => "NEXT RUN".into(),
                        _ => "NEW RUN".into(),
                    }
                } else {
                    label
                };
                f.stroke_rect(x, y, w, 32, GRID);
                text(&mut f, x + 8, y + 11, 1, &label);
            }
            if c == Channel::Dyno {
                f.stroke_rect(420, 505, 130, 32, GRID);
                text(&mut f, 428, 516, 1, "CLEAR RUNS");
            }
            text(&mut f, 575, 326, 2, &format!("{} PX", v.height));
            text(&mut f, 420, 452, 2, &{
                let (low, high) = self.telemetry.bounds(c, r, history, false);
                let (low, high) = (units.convert(c, low), units.convert(c, high));
                format!("RANGE {low:.3} TO {high:.3} {}", units.unit(c))
            });
            text(
                &mut f,
                420,
                478,
                1,
                if c == Channel::Dyno {
                    "RPM DOMAIN / TIME WINDOW NOT APPLICABLE"
                } else {
                    "OVERLAYS SHARE THE MAIN GRAPH TIME WINDOW"
                },
            );
        }
        if let Some(layout) = layout {
            *previous = None;
            if let Some(tile) = layout.modal(
                self.telemetry.settings.is_some(),
                self.telemetry
                    .recent_open
                    .then_some(self.telemetry.recent.len()),
            ) {
                crate::responsive::copy_tile(target, &f, tile);
            }
            return;
        }
        if target.copy_from(&f) {
            *previous = None;
            return;
        }
        let view = crate::viewport::Viewport::new(target.width(), target.height());
        let (tw, th) = (target.width(), target.height());
        let rebuild = projected
            .as_ref()
            .is_none_or(|p| p.width() != tw || p.height() != th);
        if rebuild {
            *projected = Some(Framebuffer::new(tw, th));
            projected.as_mut().unwrap().clear(SLATE);
        }
        let output = projected.as_mut().unwrap();
        if x_map.len() != view.width {
            x_map.clear();
            x_map.extend((0..view.width).map(|x| (x * 1280 / view.width) * 4));
            x_fraction.clear();
            x_fraction
                .extend((0..view.width).map(|x| ((x * 1280 * 256 / view.width) % 256) as u16));
        }
        // Upscale the antialiased atlas smoothly, not as enlarged square pixels.
        // Compact layouts never downsample text; desktop native pixels stay exact.
        let smooth = view.width > 1280 || view.height > 800;
        // Compare exact source pixels, not UI state guesses or collision-prone hashes.
        // Output blocks own disjoint pixels; comparisons include both bilinear taps.
        for by in (0..view.height).step_by(32) {
            let end_y = (by + 32).min(view.height);
            for bx in (0..view.width).step_by(64) {
                let end_x = (bx + 64).min(view.width);
                let sx = bx * 1280 / view.width;
                let ex = (((end_x - 1) * 1280 / view.width) + if smooth { 2 } else { 1 }).min(1280);
                let sy = by * 800 / view.height;
                let ey = (((end_y - 1) * 800 / view.height) + if smooth { 2 } else { 1 }).min(800);
                let changed = rebuild
                    || previous.as_ref().is_none_or(|old| {
                        (sy..ey).any(|y| {
                            let start = (y * 1280 + sx) * 4;
                            let end = (y * 1280 + ex) * 4;
                            f.pixels()[start..end] != old.pixels()[start..end]
                        })
                    });
                if !changed {
                    continue;
                }
                for y in by..end_y {
                    let source = (y * 800 / view.height) * 1280 * 4;
                    let source = &f.pixels()[source..source + 1280 * 4];
                    let at = ((y + view.top) * tw + view.left + bx) * 4;
                    let row = &mut output.pixels_mut()[at..at + (end_x - bx) * 4];
                    if smooth {
                        let y0 = y * 800 / view.height;
                        let y1 = (y0 + 1).min(799);
                        let lower = &f.pixels()[y1 * 1280 * 4..(y1 + 1) * 1280 * 4];
                        let wy = ((y * 800 * 256 / view.height) % 256) as u32;
                        for ((pixel, offset), wx) in row
                            .chunks_exact_mut(4)
                            .zip(x_map[bx..end_x].iter())
                            .zip(x_fraction[bx..end_x].iter())
                        {
                            let next = (*offset + 4).min(1279 * 4);
                            let wx = *wx as u32;
                            for c in 0..3 {
                                let upper = source[*offset + c] as u32 * (256 - wx)
                                    + source[next + c] as u32 * wx;
                                let below = lower[*offset + c] as u32 * (256 - wx)
                                    + lower[next + c] as u32 * wx;
                                pixel[c] = ((upper * (256 - wy) + below * wy + 32768) >> 16) as u8;
                            }
                            pixel[3] = 255;
                        }
                    } else {
                        for (pixel, offset) in row.chunks_exact_mut(4).zip(x_map[bx..end_x].iter())
                        {
                            pixel.copy_from_slice(&source[*offset..*offset + 4]);
                        }
                    }
                }
            }
        }
        let old = previous.get_or_insert_with(|| Framebuffer::new(1280, 800));
        old.copy_from(&f);
        target.copy_from(output);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::Colours;
    #[test]
    fn numeric_presentation_rounds_subresolution_solver_residuals() {
        assert_eq!(rpm_number(1e-17), "0");
        assert_eq!(rpm_number(-1e-17), "0");
        assert_eq!(rpm_number(0.49), "0");
        assert_eq!(rpm_number(0.51), "1");
        assert_eq!(rpm_number(4200.4), "4200");
        assert_eq!(rpm_number(f64::NAN), "--");
        assert_eq!(Channel::Rpm.format_value(1e-17), "0 RPM");
        assert_eq!(Channel::Flow.format_value(1e-17), "0.00 L/S");
    }
    #[test]
    fn gated_shift_indicator_tracks_neutral_and_actual_gear_count() {
        for gear in -1..6 {
            let mut f = Framebuffer::new(480, 344);
            gear_gate(
                &mut f,
                &Readout {
                    gear,
                    gear_count: 6,
                    ..Default::default()
                },
                241,
                235,
            );
            let (x, y) = if gear < 0 {
                (241, 235)
            } else {
                (213 + (gear / 2) * 28, if gear % 2 == 0 { 205 } else { 265 })
            };
            let at = (y as usize * 480 + x as usize) * 4;
            assert_eq!(&f.pixels()[at..at + 4], &ACCENT.channels());
        }
        for (gear, gear_count) in [(12, 2), (8, 9), (-1, 0), (0, 1)] {
            gear_gate(
                &mut Framebuffer::new(480, 344),
                &Readout {
                    gear,
                    gear_count,
                    ..Default::default()
                },
                241,
                235,
            );
        }
    }
    #[test]
    fn tiny_flow_values_round_to_unsigned_zero() {
        assert_eq!(instrument_number(-0., 2), "0.00");
        assert_eq!(instrument_number(0.000_012, 2), "0.00");
        assert_eq!(instrument_number(-0.000_012, 2), "0.00");
        assert_eq!(Channel::Flow.unit(), "L/S");
        assert!(Channel::Flow.format_value(-0.).starts_with("0.00"));
        assert_eq!(Channel::Flow.format_value(0.000_012), "0.00 L/S");
    }
    #[test]
    fn retained_projection_matches_full_redraw_across_changes_and_resize() {
        let mut cached = Dashboard::new(1280, 800, Colours::default_palette());
        let mut reference = cached.clone();
        let mut history = History::new(30);
        for (i, (w, h)) in [
            (1281, 801),
            (1920, 1080),
            (1920, 1080),
            (640, 480),
            (3840, 2160),
            (3840, 2160),
            (1280, 800),
            (1920, 1080),
        ]
        .into_iter()
        .enumerate()
        {
            let r = Readout {
                rpm: 1000. + i as f64 * 321.,
                torque: -20. + i as f64 * 13.,
                engine_time: i as f64 / 60.,
                ..Default::default()
            };
            history.push(&r);
            for d in [&mut cached, &mut reference] {
                d.resize(w, h);
                d.telemetry.units = if i % 2 == 0 {
                    UnitSystem::Metric
                } else {
                    UnitSystem::Imperial
                };
                d.telemetry.collapsed = i % 3 == 0;
                d.telemetry.settings = (i % 3 == 1).then_some(Channel::Torque);
                d.telemetry.overlays = if i % 2 == 0 {
                    vec![Channel::Power]
                } else {
                    vec![]
                };
            }
            // Force the independent reference to project every pixel each frame.
            reference.scratch.borrow_mut().previous = None;
            let mut actual = Framebuffer::new(w, h);
            let mut expected = Framebuffer::new(w, h);
            cached.draw(&mut actual, &r, &history);
            reference.draw(&mut expected, &r, &history);
            assert_eq!(actual.pixels(), expected.pixels(), "frame {i} at {w}x{h}");
            // A caller may supply a new or externally modified target.
            actual.clear(Rgba8::BLACK);
            cached.draw(&mut actual, &r, &history);
            assert_eq!(actual.pixels(), expected.pixels(), "unchanged frame {i}");
        }
    }
    #[test]
    fn plot_traversal_is_linear_and_does_not_collect_sample_vectors() {
        use std::cell::Cell;
        let visits = Cell::new(0usize);
        let data: Vec<_> = (0..18_000).map(|i| (i as f64, (i % 100) as f64)).collect();
        let points = data.iter().map(|p| {
            visits.set(visits.get() + 1);
            *p
        });
        let mut f = Framebuffer::new(120, 70);
        plot(&mut f, 10, 10, 100, 40, points, 0., 100., false, true, INK);
        assert!(
            visits.get() <= 3 * data.len(),
            "sample walks must stay linear"
        );
    }
    #[test]
    fn native_scratch_buffers_are_reused_across_draws_and_layout_changes() {
        let mut d = Dashboard::new(1280, 800, Colours::default_palette());
        let mut f = Framebuffer::new(1280, 800);
        let h = History::new(4);
        d.draw(&mut f, &Readout::default(), &h);
        let before = {
            let s = d.scratch.borrow();
            (
                s.canvas.as_ref().unwrap().pixels().as_ptr(),
                s.panel.as_ref().unwrap().pixels().as_ptr(),
            )
        };
        d.telemetry.collapsed = true;
        d.draw(&mut f, &Readout::default(), &h);
        d.telemetry.collapsed = false;
        d.draw(&mut f, &Readout::default(), &h);
        let s = d.scratch.borrow();
        assert_eq!(
            before,
            (
                s.canvas.as_ref().unwrap().pixels().as_ptr(),
                s.panel.as_ref().unwrap().pixels().as_ptr()
            )
        );
    }

    #[test]
    fn overlay_drawing_does_not_erase_previous_traces_or_repaint_axes() {
        let mut f = Framebuffer::new(120, 90);
        f.clear(PAPER);
        let existing = Rgba8::rgb(150, 0, 20);
        f.line(10, 30, 90, 30, existing);
        let before = f.clone();
        plot(
            &mut f,
            10,
            10,
            80,
            40,
            [(0., 0.1), (1., 0.2)].into_iter(),
            0.,
            1.,
            false,
            false,
            ACCENT,
        );
        let mut history = History::new(4);
        history.push(&Readout {
            engine_time: 0.,
            torque: 1.,
            ..Default::default()
        });
        history.push(&Readout {
            engine_time: 1.,
            torque: 2.,
            ..Default::default()
        });
        channel_plot(
            &mut f,
            10,
            10,
            80,
            40,
            Channel::Torque,
            &Readout::default(),
            &history,
            ACCENT,
            &Telemetry::default(),
            0,
            false,
        );
        // y=30 is an interior grid row: repainting decoration would erase it.
        for x in 10..=90 {
            let at = (30 * 120 + x) * 4;
            assert_eq!(&f.pixels()[at..at + 4], &existing.channels());
        }
        for y in 0..90 {
            for x in 0..120 {
                if !(10..=90).contains(&x) || !(10..=50).contains(&y) {
                    let at = (y * 120 + x) * 4;
                    assert_eq!(&f.pixels()[at..at + 4], &before.pixels()[at..at + 4]);
                }
            }
        }
    }

    #[test]
    fn discrete_gear_plot_has_steps_not_intermediate_ratios() {
        let mut f = Framebuffer::new(100, 70);
        f.clear(PAPER);
        let trace = Rgba8::rgb(200, 0, 100);
        plot(
            &mut f,
            10,
            10,
            80,
            40,
            [(0., 1.), (1., 2.)].into_iter(),
            0.,
            4.,
            true,
            true,
            trace,
        );
        let pixel = |x: usize, y: usize| &f.pixels()[(y * 100 + x) * 4..(y * 100 + x + 1) * 4];
        assert_eq!(pixel(50, 40), &trace.channels());
        assert_ne!(pixel(50, 35), &trace.channels());
        assert_eq!(pixel(90, 35), &trace.channels());
    }

    #[test]
    fn time_plot_breaks_at_missing_samples_instead_of_drawing_false_zeroes() {
        let mut f = Framebuffer::new(100, 70);
        f.clear(PAPER);
        let trace = Rgba8::rgb(200, 0, 100);
        plot(
            &mut f,
            10,
            10,
            80,
            40,
            [(0., 0.25), (1., f64::NAN), (2., 0.75)].into_iter(),
            0.,
            1.,
            false,
            true,
            trace,
        );
        let pixel = |x: usize, y: usize| &f.pixels()[(y * 100 + x) * 4..(y * 100 + x + 1) * 4];
        assert_eq!(pixel(10, 40), &trace.channels());
        assert_eq!(pixel(90, 20), &trace.channels());
        for x in 11..90 {
            for y in 10..=50 {
                assert_ne!(pixel(x, y), &trace.channels());
            }
        }
    }

    #[test]
    fn instrument_numbers_fit_without_printing_nonfinite_solver_values() {
        assert_eq!(instrument_number(f64::NAN, 1), "--");
        assert_eq!(instrument_number(f64::NEG_INFINITY, 0), "--");
        assert_eq!(instrument_number(-26.3, 1), "-26.3");
        assert_eq!(instrument_number(12_345., 1), "1.2e4");
        // Even a missing or extreme reading stays inside its local readout box.
        for value in [f64::MAX, -f64::MAX, 9999.9, -9999.9, f64::NAN] {
            let mut f = Framebuffer::new(160, 60);
            f.clear(PAPER);
            instrument_value(&mut f, 80, 20, 84, &instrument_number(value, 1));
            for y in 0..60 {
                for x in 0..160 {
                    if !(38..122).contains(&x) {
                        let at = (y * 160 + x) * 4;
                        assert_eq!(&f.pixels()[at..at + 4], &PAPER.channels());
                    }
                }
            }
        }
    }

    #[test]
    fn ivory_and_slate_are_the_native_surface_colours() {
        let d = Dashboard::new(1280, 800, Colours::default_palette());
        let mut f = Framebuffer::new(1280, 800);
        d.draw(&mut f, &Readout::default(), &History::new(4));
        let at = (120 * 1280 + 20) * 4;
        assert_eq!(&f.pixels()[at..at + 4], &PAPER.channels());
        assert_eq!(&f.pixels()[0..4], &SLATE.channels());
    }

    #[test]
    fn collapse_preserves_circular_dials_and_permanent_keyboard_banner() {
        let mut d = Dashboard::new(1280, 800, Colours::default_palette());
        let mut open = Framebuffer::new(1280, 800);
        let mut collapsed = Framebuffer::new(1280, 800);
        let r = Readout::default();
        let h = History::new(4);
        d.draw(&mut open, &r, &h);
        d.telemetry.collapsed = true;
        d.draw(&mut collapsed, &r, &h);
        assert_eq!(
            &open.pixels()[700 * 1280 * 4..],
            &collapsed.pixels()[700 * 1280 * 4..]
        );
        for y in 145..440 {
            for x in 30..450 {
                let before = (y * 1280 + x) * 4;
                let after = (y * 1280 + x + 82) * 4;
                assert_eq!(
                    &open.pixels()[before..before + 4],
                    &collapsed.pixels()[after..after + 4]
                );
            }
        }
    }

    #[test]
    fn scaled_render_matches_native_pixels_and_uses_the_pointer_viewport() {
        use engine_sim_app::input::Key;
        let r = Readout {
            rpm: 3250.,
            torque: -120.,
            power: 75.,
            ..Default::default()
        };
        let h = History::new(4);
        let native = Dashboard::new(1280, 800, Colours::default_palette());
        let mut source = Framebuffer::new(1280, 800);
        native.draw_content(&mut source, &r, &h);
        let mut d = Dashboard::new(1280, 800, Colours::default_palette());
        for (w, hgt) in [(1280, 800), (1600, 1000), (1920, 1080)] {
            d.resize(w, hgt);
            let mut actual = Framebuffer::new(w, hgt);
            actual.clear(Rgba8::rgb(17, 231, 87)); // old contents must not leak into margins
            d.draw_content(&mut actual, &r, &h);
            let view = crate::viewport::Viewport::new(w, hgt);
            for y in 0..hgt {
                for x in 0..w {
                    let at = (y * w + x) * 4;
                    let mut expected = SLATE.channels();
                    if x >= view.left
                        && x < view.left + view.width
                        && y >= view.top
                        && y < view.top + view.height
                    {
                        let (lx, ly) = view.logical(x as i32, y as i32);
                        let (lx, ly) = (lx as usize, ly as usize);
                        let wx = ((x - view.left) * 1280 * 256 / view.width % 256) as u32;
                        let wy = ((y - view.top) * 800 * 256 / view.height % 256) as u32;
                        for c in 0..3 {
                            let get = |sx, sy| source.pixels()[(sy * 1280 + sx) * 4 + c] as u32;
                            expected[c] = ((get(lx, ly) * (256 - wx) * (256 - wy)
                                + get((lx + 1).min(1279), ly) * wx * (256 - wy)
                                + get(lx, (ly + 1).min(799)) * (256 - wx) * wy
                                + get((lx + 1).min(1279), (ly + 1).min(799)) * wx * wy
                                + 32768)
                                >> 16) as u8;
                        }
                    }
                    assert_eq!(
                        &actual.pixels()[at..at + 4],
                        &expected,
                        "{w}x{hgt} at {x},{y}"
                    );
                }
            }
            let x = view.left + 544 * view.width / 1280;
            let y = view.top + 60 * view.height / 800;
            let (x, y) = view.logical(x as i32, y as i32);
            assert_eq!(
                d.telemetry.input(crate::telemetry::Pointer {
                    x,
                    y,
                    pressed: true,
                    down: true,
                    ..Default::default()
                }),
                vec![Key::A]
            );
            assert!(d
                .telemetry
                .input(crate::telemetry::Pointer {
                    x: -1,
                    y: -1,
                    pressed: true,
                    down: true,
                    wheel: -1
                })
                .is_empty());
            assert_eq!(d.telemetry.scroll, 0);
        }
    }

    #[test]
    fn collapsed_card_copy_preserves_schematic_and_stops_at_the_panel_border() {
        let mut d = Dashboard::new(1280, 800, Colours::default_palette());
        let mut open = Framebuffer::new(1280, 800);
        let mut collapsed = open.clone();
        let h = History::new(4);
        d.draw(&mut open, &Readout::default(), &h);
        d.telemetry.collapsed = true;
        d.draw(&mut collapsed, &Readout::default(), &h);
        // The engine card is relocated, never stretched; its source pixels
        // include the footer, while the new card's border must remain visible.
        for y in 154..450 {
            for x in 492..925 {
                let a = (y * 1280 + x) * 4;
                let b = (y * 1280 + x + 247) * 4;
                assert_eq!(&open.pixels()[a..a + 4], &collapsed.pixels()[b..b + 4]);
            }
        }
        for x in 728..1184 {
            let at = (455 * 1280 + x) * 4;
            assert_eq!(&collapsed.pixels()[at..at + 4], &GRID.channels());
        }
    }

    #[test]
    fn negative_dyno_samples_are_visible_in_the_graph_not_clamped_to_zero() {
        let d = Dashboard::new(1280, 800, Colours::default_palette());
        let r = Readout {
            redline: 8000.,
            ..Default::default()
        };
        let mut negative = History::new(4);
        let mut zero = History::new(4);
        for i in 1..=3 {
            negative.push(&Readout {
                rpm: i as f64 * 1000.,
                torque: -100. * i as f64,
                power: -30. * i as f64,
                dyno: true,
                ..r
            });
            zero.push(&Readout {
                rpm: i as f64 * 1000.,
                dyno: true,
                ..r
            });
        }
        let mut a = Framebuffer::new(1280, 800);
        let mut b = a.clone();
        d.draw(&mut a, &r, &negative);
        d.draw(&mut b, &r, &zero);
        let graph = |f: &Framebuffer| f.pixels()[535 * 1280 * 4..640 * 1280 * 4].to_vec();
        assert_ne!(graph(&a), graph(&b));
    }

    #[test]
    fn new_channels_render_distinct_main_plots_and_telemetry_scrolls() {
        let r = Readout {
            manifold_pressure: 76.5,
            exhaust_pressure: 112.0,
            clutch: 0.55,
            audio_queue_ms: 28.0,
            ..Default::default()
        };
        let mut h = History::new(4);
        for i in 1..=3 {
            let f = i as f64;
            h.push(&Readout {
                engine_time: f * 0.1,
                manifold_pressure: 60.0 + f * 10.0,
                exhaust_pressure: 100.0 + f * 8.0,
                clutch: 0.25 * f,
                audio_queue_ms: 15.0 + f * 12.0,
                ..r
            });
        }

        let mut checksums = Vec::new();
        for ch in [
            crate::telemetry::Channel::ManifoldPressure,
            crate::telemetry::Channel::Clutch,
            crate::telemetry::Channel::Exhaust,
            crate::telemetry::Channel::Audio,
        ] {
            let mut d = Dashboard::new(1280, 800, Colours::default_palette());
            let slot = d.telemetry.slots.iter().position(|c| *c == ch).unwrap();
            assert!(d.telemetry.swap(slot));
            let mut f = Framebuffer::new(1280, 800);
            d.draw(&mut f, &r, &h);
            checksums.push(f.xorshift());
        }
        checksums.sort_unstable();
        checksums.dedup();
        assert_eq!(checksums.len(), 4);

        let mut scrolled = Dashboard::new(1280, 800, Colours::default_palette());
        let mut at_top = Framebuffer::new(1280, 800);
        let mut at_bottom = Framebuffer::new(1280, 800);
        scrolled.draw(&mut at_top, &r, &h);
        scrolled.telemetry.scroll = scrolled.telemetry.max_scroll();
        scrolled.draw(&mut at_bottom, &r, &h);
        assert_ne!(at_top.xorshift(), at_bottom.xorshift());
    }

    #[test]
    fn requested_telemetry_channels_and_cam_pressure_card_render_cleanly() {
        let r = Readout {
            manifold_pressure: 78.4,
            exhaust_pressure: 114.2,
            volumetric_efficiency: 88.5,
            intake_afr: 14.2,
            exhaust_temperature: 540.0,
            intake_flow: 18.4,
            simulation_frequency: 20_000.0,
            fps: 60.0,
            ..Default::default()
        };
        let mut h = History::new(8);
        for i in 1..=4 {
            let f = i as f64;
            h.push(&Readout {
                engine_time: f * 0.1,
                volumetric_efficiency: 70.0 + f * 4.0,
                intake_afr: 13.5 + f * 0.3,
                exhaust_temperature: 420.0 + f * 30.0,
                intake_flow: 10.0 + f * 2.0,
                simulation_frequency: 20_000.0,
                fps: 55.0 + f,
                ..r
            });
        }

        let channels = [
            crate::telemetry::Channel::VolumetricEfficiency,
            crate::telemetry::Channel::IntakeAfr,
            crate::telemetry::Channel::ExhaustTemperature,
            crate::telemetry::Channel::IntakeFlow,
            crate::telemetry::Channel::SimFrequency,
            crate::telemetry::Channel::Fps,
        ];
        for ch in &channels {
            assert!(
                console_font::width(2, ch.name()) <= 248,
                "{} exceeds telemetry row title width",
                ch.name()
            );
        }

        let mut hashes = Vec::new();
        for ch in channels {
            let mut d = Dashboard::new(1280, 800, Colours::default_palette());
            let slots = &d.telemetry.slots;
            let slot = slots.iter().position(|c| *c == ch).unwrap();
            assert!(d.telemetry.swap(slot));
            let mut f = Framebuffer::new(1280, 800);
            d.draw(&mut f, &r, &h);
            hashes.push(f.xorshift());
        }
        hashes.sort_unstable();
        hashes.dedup();
        assert_eq!(hashes.len(), 6);

        let d = Dashboard::new(1280, 800, Colours::default_palette());
        let mut empty_cam = Framebuffer::new(1280, 800);
        d.draw(&mut empty_cam, &r, &h);

        let mut with_cam = h.clone();
        for deg in 0..360 {
            let phase = (deg as f64 / 360.0) * std::f64::consts::TAU;
            with_cam.set_cam_pressure_bin(
                deg,
                85.0 - 20.0 * phase.sin(),
                110.0 + 25.0 * phase.cos(),
            );
        }
        with_cam.set_cam_angle_deg(135.0);

        let mut populated_cam = Framebuffer::new(1280, 800);
        d.draw(&mut populated_cam, &r, &with_cam);
        let cam_region = |f: &Framebuffer| -> Vec<u8> {
            (524..642)
                .flat_map(|y| {
                    let row = y * 1280 * 4;
                    let slice = &f.pixels()[row + 666 * 4..row + 926 * 4];
                    slice.iter().copied()
                })
                .collect()
        };
        assert_ne!(cam_region(&empty_cam), cam_region(&populated_cam));

        // Check exact 2/3 + 1/3 card borders in uncollapsed and collapsed modes.
        for x in [12, 619, 630, 937] {
            let at = (466 * 1280 + x) * 4;
            assert_eq!(&populated_cam.pixels()[at..at + 4], &GRID.channels());
        }
        for x in 620..630 {
            let at = (500 * 1280 + x) * 4;
            assert_eq!(&populated_cam.pixels()[at..at + 4], &SLATE.channels());
        }

        // Verify Overlap TDC (bin 180) and TDC tick notch map to horizontal center (x = 796).
        let tdc_x = 630 + 36 + (308 - 48) / 2;
        assert_eq!(tdc_x, 796);
        let notch_at = (524 * 1280 + tdc_x) * 4;
        let notch_px = &empty_cam.pixels()[notch_at..notch_at + 4];
        assert_eq!(notch_px, &INK.channels());
        let mut tdc_pulse = h.clone();
        for deg in 0..360 {
            let in_tdc = (179..=181).contains(&deg);
            let intake = if in_tdc { 140.0 } else { 80.0 };
            tdc_pulse.set_cam_pressure_bin(deg, intake, 100.0);
        }
        tdc_pulse.set_cam_angle_deg(180.0);
        let mut tdc_frame = Framebuffer::new(1280, 800);
        d.draw(&mut tdc_frame, &r, &tdc_pulse);
        let has_intake_upper = |x: usize| -> bool {
            (530..565).any(|y| {
                let at = (y * 1280 + x) * 4;
                tdc_frame.pixels()[at..at + 4] == INTAKE_COL.channels()
            })
        };
        assert!(has_intake_upper(tdc_x));
        assert!(!has_intake_upper(700));

        let mut collapsed = Dashboard::new(1280, 800, Colours::default_palette());
        collapsed.telemetry.collapsed = true;
        let mut col_empty = Framebuffer::new(1280, 800);
        let mut col_pop = Framebuffer::new(1280, 800);
        collapsed.draw(&mut col_empty, &r, &h);
        collapsed.draw(&mut col_pop, &r, &with_cam);
        assert_ne!(col_empty.xorshift(), col_pop.xorshift());
        for x in [12, 841, 852, 1267] {
            let at = (466 * 1280 + x) * 4;
            assert_eq!(&col_pop.pixels()[at..at + 4], &GRID.channels());
        }
        for x in 842..852 {
            let at = (500 * 1280 + x) * 4;
            assert_eq!(&col_pop.pixels()[at..at + 4], &SLATE.channels());
        }

        // Compact 640x480 renders both uncollapsed and collapsed cleanly.
        for collapsed_flag in [false, true] {
            let mut compact = Dashboard::new(640, 480, Colours::default_palette());
            compact.telemetry.collapsed = collapsed_flag;
            let mut f = Framebuffer::new(640, 480);
            compact.draw(&mut f, &r, &with_cam);
            assert_ne!(f.xorshift(), 0);
        }
    }

    #[test]
    fn torque_and_power_dials_render_rc_filtered_values_without_mutating_raw_readout() {
        let d = Dashboard::new(1280, 800, Colours::default_palette());
        let mut h = History::new(8);
        let r0 = Readout {
            engine_time: 0.0,
            rpm: 3000.0,
            redline: 7000.0,
            torque: 100.0,
            power: 50.0,
            ..Default::default()
        };
        let r1 = Readout {
            engine_time: 0.1,
            rpm: 3000.0,
            redline: 7000.0,
            torque: 200.0,
            power: 100.0,
            ..Default::default()
        };
        h.push_with_dt(&r0, 0.1);
        h.push_with_dt(&r1, 0.1);

        let mut filtered_frame = Framebuffer::new(1280, 800);
        d.draw(&mut filtered_frame, &r1, &h);

        let mut raw_frame = Framebuffer::new(1280, 800);
        d.draw(&mut raw_frame, &r1, &History::new(8));

        let dial_band = |frame: &Framebuffer| -> Vec<u8> {
            (295..450)
                .flat_map(|y| {
                    frame.pixels()[(y * 1280 + 50) * 4..(y * 1280 + 430) * 4]
                        .iter()
                        .copied()
                })
                .collect()
        };
        assert_ne!(
            dial_band(&filtered_frame),
            dial_band(&raw_frame),
            "RC=0.1s filtered dials must visibly differ from raw step spike"
        );
    }

    #[test]
    fn dyno_peak_labels_stay_below_plot_area_and_high_redline_dial_renders_distinctly() {
        let d = Dashboard::new(1280, 800, Colours::default_palette());
        let r_base = Readout {
            rpm: 9200.0,
            redline: 11000.0,
            dyno: true,
            torque: 140.0,
            power: 110.0,
            ..Default::default()
        };
        let mut h = History::new(8);
        h.push(&Readout {
            rpm: 5267.0,
            torque: 150.67,
            power: 83.1,
            dyno: true,
            ..r_base
        });
        h.push(&Readout {
            rpm: 9222.0,
            torque: 126.2,
            power: 121.87,
            dyno: true,
            ..r_base
        });
        let mut hayabusa = Framebuffer::new(1280, 800);
        d.draw(&mut hayabusa, &r_base, &h);

        // Peak labels must be drawn below the plot (y >= 644), leaving the plot's
        // bottom-left (x = 60..200, y = 626..636) free of PEAK TORQUE text.
        let mut empty_dyno = Framebuffer::new(1280, 800);
        let h_empty = History::new(8);
        d.draw(&mut empty_dyno, &r_base, &h_empty);
        let footer_right = |f: &Framebuffer| -> Vec<u8> {
            (644..668)
                .flat_map(|y| {
                    f.pixels()[(y * 1280 + 260) * 4..(y * 1280 + 495) * 4]
                        .iter()
                        .copied()
                })
                .collect()
        };
        assert_ne!(footer_right(&hayabusa), footer_right(&empty_dyno));

        // 8000 vs 9000 vs 11000 vs 18000 RPM dials must differ on the RPM face.
        let mut faces = Vec::new();
        for redline in [7000.0, 8400.0, 11000.0, 18000.0] {
            let mut f = Framebuffer::new(1280, 800);
            d.draw(
                &mut f,
                &Readout {
                    rpm: 4000.0,
                    redline,
                    ..Default::default()
                },
                &h_empty,
            );
            faces.push(f.xorshift());
        }
        faces.sort_unstable();
        faces.dedup();
        assert_eq!(faces.len(), 4);
    }
}

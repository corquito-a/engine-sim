//! Device-independent F1 channel inventory, exact swaps and pointer hit testing.
use crate::Readout;
use engine_sim_app::input::Key;
/// Display-only units. Readout/history and all simulation controls stay canonical.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum UnitSystem {
    #[default]
    Metric,
    Imperial,
}
const DYNO_ACTIONS: [DynoAction; 4] = [
    DynoAction::Previous,
    DynoAction::Next,
    DynoAction::New,
    DynoAction::Clear,
];

/// Desktop primary-plot plate width (`x = 12..12 + primary_width`), reserving
/// ~1/3 of the middle row for the camshaft-degree pressure card.
pub fn primary_width(collapsed: bool) -> i32 {
    if collapsed {
        830
    } else {
        608
    }
}

/// Camshaft-degree pressure card `(x, width)` placed side-by-side with the main plot.
pub fn cam_card_bounds(collapsed: bool) -> (i32, i32) {
    if collapsed {
        (852, 416)
    } else {
        (630, 308)
    }
}

/// Dyno run control button `(x, width)` on `y = 473..493` for a primary card of `primary_w`.
pub fn dyno_button_rect(primary_w: i32, index: usize) -> (i32, i32) {
    if primary_w < 740 {
        (168 + index as i32 * 72, 64)
    } else {
        (340 + index as i32 * 88, 80)
    }
}

/// `SETTINGS` button left `x` coordinate (`width = 110`, `y = 473..493`) for `primary_w`.
pub fn settings_button_x(primary_w: i32) -> i32 {
    primary_w - 116
}

impl UnitSystem {
    pub fn toggle(&mut self) {
        *self = match self {
            Self::Metric => Self::Imperial,
            Self::Imperial => Self::Metric,
        };
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Metric => "UNITS: METRIC",
            Self::Imperial => "UNITS: IMPERIAL",
        }
    }
    pub fn convert(self, c: Channel, value: f64) -> f64 {
        if self == Self::Metric {
            return value;
        }
        match c {
            Channel::ExhaustTemperature => value * 1.8 + 32.,
            Channel::Speed => value / 1.609344,
            Channel::Torque | Channel::Dyno => value / 1.3558179483314004,
            Channel::Power
            | Channel::WheelPower
            | Channel::AbsorberPower
            | Channel::ClutchHeat
            | Channel::RollerStorage => value * (1000. / 745.6998715822702),
            Channel::Flow | Channel::IntakeFlow => value * (60. / 28.316846592),
            Channel::ManifoldPressure | Channel::Exhaust => value / 6.894757293168361,
            Channel::FuelUsed => value / 3.785411784,
            _ => value,
        }
    }
    pub fn unit(self, c: Channel) -> &'static str {
        if self == Self::Metric {
            return c.unit();
        }
        match c {
            Channel::Speed => "MPH",
            Channel::Torque | Channel::Dyno => "LB.FT",
            Channel::Power
            | Channel::WheelPower
            | Channel::AbsorberPower
            | Channel::ClutchHeat
            | Channel::RollerStorage => "HP",
            Channel::Flow => "CFM",
            Channel::IntakeFlow => "SCFM",
            Channel::ExhaustTemperature => "DEG F",
            Channel::ManifoldPressure | Channel::Exhaust => "PSI ABS",
            Channel::FuelUsed => "US GAL",
            _ => c.unit(),
        }
    }
    pub fn format_value(self, c: Channel, value: f64) -> String {
        c.format_in(self.convert(c, value), self.unit(c))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Channel {
    Rpm,
    Torque,
    Power,
    Throttle,
    Flow,
    Dyno,
    Gear,
    Speed,
    ManifoldPressure,
    IntakeAfr,
    Clutch,
    FuelUsed,
    WheelPower,
    AbsorberPower,
    ClutchHeat,
    RollerStorage,
    Exhaust,
    Audio,
    VolumetricEfficiency,
    ExhaustTemperature,
    IntakeFlow,
    SimFrequency,
    Fps,
}
impl Channel {
    pub fn name(self) -> &'static str {
        match self {
            Self::Rpm => "ENGINE SPEED",
            Self::Torque => "TORQUE",
            Self::Power => "POWER",
            Self::Throttle => "THROTTLE",
            Self::Flow => "EXHAUST FLOW",
            Self::Dyno => "DYNO SWEEP",
            Self::Gear => "GEAR",
            Self::Speed => "VEHICLE SPEED",
            Self::ManifoldPressure => "MANIFOLD PRESSURE",
            Self::IntakeAfr => "INTAKE AFR",
            Self::Clutch => "CLUTCH",
            Self::FuelUsed => "FUEL USED",
            Self::WheelPower => "WHEEL POWER",
            Self::AbsorberPower => "ABSORBER POWER",
            Self::ClutchHeat => "CLUTCH HEAT",
            Self::RollerStorage => "ROLLER STORAGE",
            Self::Exhaust => "EXHAUST PRESSURE",
            Self::Audio => "AUDIO QUEUE",
            Self::VolumetricEfficiency => "VOLUMETRIC EFF.",
            Self::ExhaustTemperature => "EXHAUST TEMP",
            Self::IntakeFlow => "INTAKE FLOW",
            Self::SimFrequency => "SIM FREQUENCY",
            Self::Fps => "FPS",
        }
    }
    pub fn unit(self) -> &'static str {
        match self {
            Self::Rpm => "RPM",
            Self::Torque => "N.M",
            Self::Power
            | Self::WheelPower
            | Self::AbsorberPower
            | Self::ClutchHeat
            | Self::RollerStorage => "KW",
            Self::Throttle => "%",
            Self::Flow | Self::IntakeFlow => "L/S",
            Self::Dyno => "N.M",
            Self::Gear | Self::IntakeAfr => "",
            Self::Speed => "KM/H",
            Self::ManifoldPressure | Self::Exhaust => "KPA ABS",
            Self::Clutch | Self::VolumetricEfficiency => "%",
            Self::FuelUsed => "L",
            Self::Audio => "MS",
            Self::ExhaustTemperature => "DEG C",
            Self::SimFrequency => "HZ",
            Self::Fps => "FPS",
        }
    }
    pub fn value(self, r: &Readout) -> f64 {
        match self {
            Self::Rpm => r.rpm,
            Self::Torque | Self::Dyno => r.torque,
            Self::Power => r.power,
            Self::Throttle => r.throttle * 100.,
            Self::Flow => r.exhaust_flow,
            Self::Speed => r.speed,
            Self::ManifoldPressure => r.manifold_pressure,
            Self::IntakeAfr => r.intake_afr,
            Self::Clutch => r.clutch * 100.,
            Self::FuelUsed => r.fuel_used,
            Self::WheelPower => r.wheel_power,
            Self::AbsorberPower => r.absorber_power,
            Self::ClutchHeat => r.clutch_heat,
            Self::RollerStorage => r.roller_storage,
            Self::Exhaust => r.exhaust_pressure,
            Self::Audio => r.audio_queue_ms,
            Self::VolumetricEfficiency => r.volumetric_efficiency,
            Self::ExhaustTemperature => r.exhaust_temperature,
            Self::IntakeFlow => r.intake_flow,
            Self::SimFrequency => r.simulation_frequency,
            Self::Fps => r.fps,
            Self::Gear => {
                if r.gear < 0 {
                    0.
                } else {
                    r.gear as f64 + 1.
                }
            }
        }
    }
    pub fn ceiling(self, r: &Readout) -> f64 {
        match self {
            Self::Rpm => crate::dashboard::rev_scale(r.redline),
            Self::Torque | Self::Dyno => 300.,
            Self::Power
            | Self::WheelPower
            | Self::AbsorberPower
            | Self::ClutchHeat
            | Self::RollerStorage => 150.,
            Self::Throttle => 100.,
            Self::Flow => 0.1,
            Self::Gear => r.gear_count.max(1) as f64,
            Self::Speed => 240.,
            Self::ManifoldPressure => 120.,
            Self::IntakeAfr => 20.,
            Self::Clutch => 100.,
            Self::FuelUsed => 1.,
            Self::Exhaust => 150.,
            Self::Audio => 100.,
            Self::VolumetricEfficiency => 120.,
            Self::ExhaustTemperature => 800.,
            Self::IntakeFlow => 50.,
            Self::SimFrequency => 20_000.,
            Self::Fps => 120.,
        }
    }
    pub fn format_value(self, value: f64) -> String {
        self.format_in(value, self.unit())
    }
    fn format_in(self, value: f64, unit: &str) -> String {
        if !value.is_finite() {
            return "NO DATA".into();
        }
        if self == Self::Throttle {
            return format!("{value:.0} {unit}");
        }
        if self == Self::Rpm {
            return format!("{:.0} {unit}", if value.abs() < 0.5 { 0. } else { value });
        }
        if self == Self::SimFrequency && value.abs() < 1_000_000. {
            let value = if value == 0. { 0. } else { value };
            return format!("{value:.0} {unit}");
        }
        if self == Self::Fps {
            let value = if value == 0. { 0. } else { value };
            return format!("{value:.1} {unit}");
        }
        if self == Self::Gear {
            if value <= 0. {
                "N".into()
            } else {
                format!("{value:.0}")
            }
        } else {
            // Do not magnify roundoff below the two-decimal display resolution.
            let value = if value.abs() < 0.005 { 0. } else { value };
            format!("{value:.2} {unit}")
        }
    }
    pub fn compatible(self, other: Self) -> bool {
        (self == Self::Dyno) == (other == Self::Dyno)
    }
    fn index(self) -> usize {
        self as usize
    }
}
fn automatic_range(base: f64, peak: f64) -> f64 {
    if peak <= base {
        return base;
    }
    let value = (peak + peak / 10.).min(f64::MAX);
    let magnitude = 10f64.powf(value.log10().floor());
    let normalized = value / magnitude;
    let rounded = magnitude
        * if normalized <= 1. {
            1.
        } else if normalized <= 2. {
            2.
        } else if normalized <= 5. {
            5.
        } else {
            10.
        };
    if rounded.is_finite() {
        rounded
    } else {
        value
    }
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Pointer {
    pub x: i32,
    pub y: i32,
    pub down: bool,
    pub pressed: bool,
    pub wheel: i32,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Presentation {
    pub trace: bool,
    pub numeric: bool,
    /// None is automatic; otherwise a percentage of the channel base range.
    pub range_percent: Option<u16>,
    /// Zero means all retained history. Overlays always use the main window.
    pub window_seconds: u16,
    pub height: i32,
}
impl Default for Presentation {
    fn default() -> Self {
        Self {
            trace: true,
            numeric: true,
            range_percent: None,
            window_seconds: 10,
            height: 132,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DynoAction {
    Previous,
    Next,
    New,
    Clear,
}
#[derive(Clone, Debug)]
enum Drag {
    Scrollbar { offset: i32 },
    Channel { channel: Channel },
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Experiments {
    pub corrected_delay: bool,
    pub corrected_pi: bool,
}

#[derive(Clone, Debug)]
pub struct Telemetry {
    pub units: UnitSystem,
    pub main: Channel,
    pub slots: Vec<Channel>,
    pub overlays: Vec<Channel>,
    pub scroll: i32,
    views: [Presentation; 23],
    starter_held: bool,
    pub collapsed: bool,
    load_requested: bool,
    dyno_action: Option<DynoAction>,
    pub recent: Vec<String>,
    pub recent_open: bool,
    pub debug_open: bool,
    pub corrected_exhaust_delay: bool,
    pub corrected_pi: bool,
    pub applied_experiments: Experiments,
    apply_experiments: Option<Experiments>,
    recent_requested: Option<String>,
    pub settings: Option<Channel>,
    drag: Option<Drag>,
    cover_open: f64,
    cover_target: bool,
}
impl Default for Telemetry {
    fn default() -> Self {
        Self {
            units: UnitSystem::Metric,
            main: Channel::Dyno,
            slots: vec![
                Channel::Torque,
                Channel::Power,
                Channel::Throttle,
                Channel::Flow,
                Channel::Rpm,
                Channel::Gear,
                Channel::Speed,
                Channel::ManifoldPressure,
                Channel::IntakeAfr,
                Channel::Clutch,
                Channel::FuelUsed,
                Channel::WheelPower,
                Channel::AbsorberPower,
                Channel::ClutchHeat,
                Channel::RollerStorage,
                Channel::Exhaust,
                Channel::Audio,
                Channel::VolumetricEfficiency,
                Channel::ExhaustTemperature,
                Channel::IntakeFlow,
                Channel::SimFrequency,
                Channel::Fps,
            ],
            overlays: vec![],
            scroll: 0,
            views: [Presentation::default(); 23],
            starter_held: false,
            collapsed: false,
            load_requested: false,
            dyno_action: None,
            recent: Vec::new(),
            recent_open: false,
            debug_open: false,
            corrected_exhaust_delay: false,
            corrected_pi: false,
            applied_experiments: Experiments::default(),
            apply_experiments: None,
            recent_requested: None,
            settings: None,
            drag: None,
            cover_open: 0.,
            cover_target: false,
        }
    }
}
impl Telemetry {
    pub fn record_engine(&mut self, path: &str) {
        self.recent.retain(|p| p != path);
        self.recent.insert(0, path.into());
        self.recent.truncate(8);
        self.recent_open = false;
    }
    pub fn take_recent_request(&mut self) -> Option<String> {
        self.recent_requested.take()
    }
    pub fn cycle_view(&mut self, c: Channel) {
        let v = &mut self.views[c.index()];
        (v.trace, v.numeric) = match (v.trace, v.numeric) {
            (true, true) => (false, true),
            (false, true) => (true, false),
            _ => (true, true),
        };
    }
    pub fn range(&self, c: Channel, r: &Readout, history: &crate::History) -> f64 {
        let base = c.ceiling(r);
        if let Some(percent) = self.view(c).range_percent {
            return base * percent as f64 / 100.;
        }
        let peak = if c == Channel::Dyno {
            history
                .dyno_points()
                .map(|p| p.1.abs())
                .filter(|v| v.is_finite())
                .fold(0., f64::max)
        } else {
            history
                .samples()
                .map(|r| c.value(r).abs())
                .filter(|v| v.is_finite())
                .fold(0., f64::max)
        };
        automatic_range(base, peak)
    }

    /// Keep the simulator's torque/power sign convention visible. A constraint
    /// driving against the crank can publish negative torque; never flatten it.
    pub fn bounds(
        &self,
        c: Channel,
        r: &Readout,
        history: &crate::History,
        dyno_power: bool,
    ) -> (f64, f64) {
        let max;
        let negative;
        if dyno_power {
            let peak = history
                .dyno_points()
                .map(|p| p.2.abs())
                .chain(history.dyno_wheel_points().map(|p| p.1.abs()))
                .filter(|p| p.is_finite())
                .fold(0., f64::max);
            max = if let Some(percent) = self.view(c).range_percent {
                c.ceiling(r) * percent as f64 / 100.
            } else {
                automatic_range(c.ceiling(r), peak)
            };
            negative = history.dyno_points().any(|p| p.2 < 0.)
                || history.dyno_wheel_points().any(|p| p.1 < 0.);
        } else {
            max = self.range(c, r, history);
            negative = if c == Channel::Dyno {
                history.dyno_points().any(|p| p.1 < 0.)
            } else {
                history.samples().any(|r| c.value(r) < 0.)
            };
        }
        (if negative { -max } else { 0. }, max)
    }
    pub fn readout(&self, c: Channel, r: &Readout, history: &crate::History) -> Option<f64> {
        let value = if c == Channel::Dyno {
            history.dyno_latest_point().map(|p| p.1)
        } else {
            Some(history.numeric_value(c, r))
        };
        value.filter(|v| v.is_finite())
    }
    pub fn selected_experiments(&self) -> Experiments {
        Experiments {
            corrected_delay: self.corrected_exhaust_delay,
            corrected_pi: self.corrected_pi,
        }
    }
    pub fn take_experiment_request(&mut self) -> Option<Experiments> {
        self.apply_experiments.take()
    }
    pub fn request_experiments(&mut self) {
        self.apply_experiments = Some(self.selected_experiments());
        self.cancel_pointer();
    }
    pub fn take_dyno_action(&mut self) -> Option<DynoAction> {
        self.dyno_action.take()
    }
    pub fn take_load_request(&mut self) -> bool {
        std::mem::take(&mut self.load_requested)
    }
    fn cancel_drag(&mut self) {
        self.starter_held = false;
        self.drag = None;
    }
    pub fn cancel_pointer(&mut self) {
        self.starter_held = false;
        self.drag = None;
        self.settings = None;
        self.recent_open = false;
    }
    pub fn advance_cover(&mut self, engaged: bool, seconds: f64) {
        self.cover_target = engaged;
        let step = if seconds.is_finite() {
            seconds.clamp(0., 0.1) / 0.35
        } else {
            0.
        };
        self.cover_open = if engaged {
            (self.cover_open + step).min(1.)
        } else {
            (self.cover_open - step).max(0.)
        };
    }
    pub fn cover_fraction(&self, engaged: bool) -> f64 {
        let v = if engaged == self.cover_target {
            self.cover_open
        } else if engaged {
            1.
        } else {
            0.
        };
        v * v * (3. - 2. * v)
    }
    pub fn scrollbar(&self) -> (i32, i32) {
        let max = self.max_scroll();
        let height = (500 * 500 / (500 + max)).max(20);
        let top = 154
            + if max > 0 {
                self.scroll * (500 - height) / max
            } else {
                0
            };
        (top, height)
    }
    pub fn view(&self, c: Channel) -> Presentation {
        self.views[c.index()]
    }
    pub fn swap(&mut self, slot: usize) -> bool {
        if slot >= self.slots.len() {
            return false;
        }
        std::mem::swap(&mut self.main, &mut self.slots[slot]);
        let main = self.main;
        self.overlays.retain(|c| *c != main && c.compatible(main));
        true
    }
    pub fn reorder(&mut self, from: usize, to: usize) -> bool {
        if from >= self.slots.len() || to >= self.slots.len() {
            return false;
        }
        let c = self.slots.remove(from);
        self.slots.insert(to, c);
        true
    }
    pub fn overlay(&mut self, c: Channel) -> bool {
        if let Some(i) = self.overlays.iter().position(|a| *a == c) {
            self.overlays.remove(i);
            return true;
        }
        if c == self.main || !self.main.compatible(c) || self.overlays.len() >= 2 {
            return false;
        }
        self.overlays.push(c);
        true
    }
    pub fn max_scroll(&self) -> i32 {
        (self.slots.iter().map(|c| self.view(*c).height).sum::<i32>() - 500).max(0)
    }
    pub fn row_top(&self, index: usize) -> i32 {
        154 - self.scroll
            + self
                .slots
                .iter()
                .take(index)
                .map(|c| self.view(*c).height)
                .sum::<i32>()
    }
    /// Logical 1280x800 coordinates shared with the renderer. Returns normal
    /// application keys: mouse and keyboard use the same controller safety path.
    pub fn input(&mut self, p: Pointer) -> Vec<Key> {
        let mut keys = Vec::new();
        if self.recent_open {
            if p.pressed {
                if (1010..1260).contains(&p.x) && p.y >= 72 {
                    let row = ((p.y - 72) / 26) as usize;
                    if let Some(path) = self.recent.get(row) {
                        self.recent_requested = Some(path.clone());
                    }
                }
                self.recent_open = false;
                self.starter_held = false;
            }
            return keys;
        }
        if let Some(c) = self.settings {
            if p.pressed {
                if !(390..890).contains(&p.x)
                    || !(210..550).contains(&p.y)
                    || ((730..860).contains(&p.x) && (505..537).contains(&p.y))
                {
                    self.settings = None;
                } else if (420..860).contains(&p.x) {
                    if (270..302).contains(&p.y) {
                        self.cycle_view(c);
                    }
                    if ((550..570).contains(&p.x) || (710..730).contains(&p.x))
                        && (315..437).contains(&p.y)
                    {
                        return keys;
                    }
                    if c == Channel::Dyno && (405..437).contains(&p.y) {
                        self.dyno_action = Some(if p.x < 550 {
                            DynoAction::Previous
                        } else if p.x < 730 {
                            DynoAction::Next
                        } else {
                            DynoAction::New
                        });
                    }
                    if c == Channel::Dyno && p.x < 550 && (505..537).contains(&p.y) {
                        self.dyno_action = Some(DynoAction::Clear);
                    }
                    let v = &mut self.views[c.index()];
                    if (315..347).contains(&p.y) {
                        if p.x < 550 {
                            v.height = (v.height - 24).max(132);
                        } else if p.x >= 730 {
                            v.height = (v.height + 24).min(252);
                        }
                    }
                    if (360..392).contains(&p.y) {
                        if p.x < 550 {
                            v.range_percent = Some((v.range_percent.unwrap_or(100) / 2).max(25));
                        } else if p.x >= 730 {
                            v.range_percent = Some((v.range_percent.unwrap_or(100) * 2).min(1600));
                        } else {
                            v.range_percent = None;
                        }
                    }
                    if c != Channel::Dyno && (405..437).contains(&p.y) {
                        v.window_seconds = if p.x < 550 {
                            2
                        } else if p.x < 730 {
                            10
                        } else {
                            0
                        };
                    }
                }
                self.scroll = self.scroll.clamp(0, self.max_scroll());
            }
            return keys;
        }
        if !self.recent_open && p.pressed && (820..990).contains(&p.x) && (46..76).contains(&p.y) {
            self.units.toggle();
            self.starter_held = false;
            self.drag = None;
            return keys;
        }
        if p.pressed && (1010..1260).contains(&p.x) && (44..69).contains(&p.y) {
            self.recent_open = true;
            self.starter_held = false;
            return keys;
        }
        let primary_w = primary_width(self.collapsed);
        if self.main == Channel::Dyno && p.pressed && (473..493).contains(&p.y) {
            self.dyno_action = None;
            for (i, action) in DYNO_ACTIONS.into_iter().enumerate() {
                let (x, w) = dyno_button_rect(primary_w, i);
                if (x..x + w).contains(&p.x) {
                    self.dyno_action = Some(action);
                    break;
                }
            }
            if self.dyno_action.is_some() {
                self.cancel_drag();
                return keys;
            }
        }
        let settings_x = settings_button_x(primary_w);
        if p.pressed && (settings_x..settings_x + 110).contains(&p.x) && (473..493).contains(&p.y) {
            self.settings = Some(self.main);
            self.cancel_drag();
            return keys;
        }
        if p.pressed && (1010..1260).contains(&p.x) && (72..102).contains(&p.y) {
            self.load_requested = true;
            self.cancel_pointer();
            return keys;
        }
        if p.pressed && (1228..1266).contains(&p.x) && (116..145).contains(&p.y) {
            self.collapsed = !self.collapsed;
            self.cancel_pointer();
            return keys;
        }
        if let Some(drag) = self.drag.take() {
            match drag {
                Drag::Scrollbar { offset } if p.down => {
                    let (_, height) = self.scrollbar();
                    self.scroll = ((p.y - 154 - offset).clamp(0, 500 - height) * self.max_scroll()
                        / (500 - height).max(1))
                    .clamp(0, self.max_scroll());
                    self.drag = Some(Drag::Scrollbar { offset });
                }
                Drag::Channel { channel } => {
                    if !p.down {
                        if (958..1254).contains(&p.x) && (154..654).contains(&p.y) {
                            if let (Some(from), Some(to)) = (
                                self.slots.iter().position(|c| *c == channel),
                                (0..self.slots.len()).find(|i| {
                                    let top = self.row_top(*i);
                                    p.y >= top && p.y < top + self.view(self.slots[*i]).height
                                }),
                            ) {
                                self.reorder(from, to);
                            }
                        }
                    } else {
                        self.drag = Some(Drag::Channel { channel });
                    }
                }
                _ => {}
            }
            return keys;
        }
        if !self.collapsed && p.pressed && (1259..1264).contains(&p.x) && (154..654).contains(&p.y)
        {
            let (top, height) = self.scrollbar();
            let offset = if (top..top + height).contains(&p.y) {
                p.y - top
            } else {
                height / 2
            };
            self.scroll = ((p.y - 154 - offset).clamp(0, 500 - height) * self.max_scroll()
                / (500 - height).max(1))
            .clamp(0, self.max_scroll());
            self.drag = Some(Drag::Scrollbar { offset });
            return keys;
        }
        if !self.collapsed && p.pressed && (958..980).contains(&p.x) && (154..654).contains(&p.y) {
            if let Some(i) = (0..self.slots.len())
                .find(|i| (self.row_top(*i)..self.row_top(*i) + 18).contains(&p.y))
            {
                self.drag = Some(Drag::Channel {
                    channel: self.slots[i],
                });
                return keys;
            }
        }
        if p.pressed && (38..84).contains(&p.y) {
            if (502..586).contains(&p.x) {
                keys.push(Key::A)
            }
            if (700..790).contains(&p.x) {
                keys.push(Key::D)
            }
        }
        if p.pressed {
            self.starter_held = (600..686).contains(&p.x) && (38..84).contains(&p.y)
        }
        self.starter_held &= p.down;
        if self.starter_held {
            keys.push(Key::S)
        }
        if !self.collapsed && p.pressed && (980..1254).contains(&p.x) && (154..654).contains(&p.y) {
            if let Some(i) = (0..self.slots.len())
                .find(|i| (self.row_top(*i)..self.row_top(*i) + 18).contains(&p.y))
            {
                self.settings = Some(self.slots[i]);
                self.cancel_drag();
                return keys;
            }
        }
        if !self.collapsed && (958..1257).contains(&p.x) && (154..654).contains(&p.y) {
            self.scroll = self
                .scroll
                .saturating_sub(p.wheel.saturating_mul(36))
                .clamp(0, self.max_scroll());
            if p.pressed {
                for i in 0..self.slots.len() {
                    let top = self.row_top(i);
                    let c = self.slots[i];
                    let bottom = top + self.view(c).height;
                    if (bottom - 25..bottom - 3).contains(&p.y) {
                        match p.x - 958 {
                            0..=33 => {
                                if i > 0 {
                                    self.reorder(i, i - 1);
                                }
                            }
                            36..=69 => {
                                self.reorder(i, i + 1);
                            }
                            72..=105 => {
                                self.cycle_view(c);
                            }
                            121..=154 => {
                                let v = &mut self.views[c.index()];
                                v.height = if v.height == 132 { 180 } else { 132 };
                            }
                            161..=235 => {
                                self.overlay(c);
                            }
                            239..=298 => {
                                self.swap(i);
                            }
                            _ => {}
                        }
                        break;
                    }
                }
            }
        }
        self.scroll = self.scroll.clamp(0, self.max_scroll());
        keys
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn imperial_conversions_have_explicit_us_and_actual_volume_definitions() {
        let u = UnitSystem::Imperial;
        for (c, value, wanted) in [
            (Channel::Speed, 1.609344, 1.),
            (Channel::Torque, 1.3558179483314004, 1.),
            (Channel::Dyno, -1.3558179483314004, -1.),
            (Channel::Power, 0.7456998715822702, 1.),
            (Channel::Flow, 28.316846592 / 60., 1.),
            (Channel::ManifoldPressure, 6.894757293168361, 1.),
            (Channel::FuelUsed, 3.785411784, 1.),
        ] {
            assert!((u.convert(c, value) - wanted).abs() < 1e-12, "{c:?}");
        }
        assert_eq!(u.unit(Channel::Flow), "CFM");
        assert_eq!(u.unit(Channel::FuelUsed), "US GAL");
        assert_eq!(u.unit(Channel::ManifoldPressure), "PSI ABS");
        assert_eq!(u.convert(Channel::Rpm, 6000.), 6000.);
        assert_eq!(u.convert(Channel::Throttle, 100.), 100.);
        assert_eq!(u.format_value(Channel::Flow, f64::NAN), "NO DATA");
        assert_eq!(u.format_value(Channel::Flow, -0.), "0.00 CFM");
        assert_eq!(
            UnitSystem::Metric.format_value(Channel::Flow, 1.),
            "1.00 L/S"
        );
    }
    #[test]
    fn unit_switch_does_not_change_inventory_settings_domains_or_held_dyno() {
        let mut ui = Telemetry::default();
        let mut history = crate::History::new(10);
        for i in 0..5 {
            history.push(&Readout {
                engine_time: i as f64 / 60.,
                rpm: 3000.,
                torque: 100.,
                power: 30.,
                dyno: true,
                ..Default::default()
            });
        }
        let samples: Vec<_> = history.samples().copied().collect();
        let points: Vec<_> = history.dyno_points().copied().collect();
        let before = ui.clone();
        let r = *samples.last().unwrap();
        let bounds = ui.bounds(Channel::Dyno, &r, &history, false);
        let held = ui.readout(Channel::Dyno, &r, &history);
        assert!(held.is_some());
        for expected in [UnitSystem::Imperial, UnitSystem::Metric] {
            let keys = ui.input(Pointer {
                x: 830,
                y: 55,
                pressed: true,
                ..Default::default()
            });
            assert!(keys.is_empty());
            assert_eq!(ui.units, expected);
            assert_eq!(ui.slots, before.slots);
            assert_eq!(ui.views, before.views);
            assert_eq!(ui.bounds(Channel::Dyno, &r, &history, false), bounds);
            assert_eq!(ui.readout(Channel::Dyno, &r, &history), held);
            let formatted = ui.units.format_value(Channel::Dyno, held.unwrap());
            assert!(formatted.ends_with(ui.units.unit(Channel::Dyno)));
        }
        assert_eq!(history.samples().copied().collect::<Vec<_>>(), samples);
        assert_eq!(history.dyno_points().copied().collect::<Vec<_>>(), points);
    }
    #[test]
    fn expanded_inventory_is_unique_and_every_channel_can_be_promoted() {
        let original = Telemetry::default();
        assert_eq!(original.slots.len() + 1, original.views.len());
        for (i, c) in original.slots.iter().enumerate() {
            assert!(!original.slots[..i].contains(c));
            let mut ui = original.clone();
            assert!(ui.swap(i));
            assert_eq!(ui.main, *c);
            assert!(ui.swap(i));
            assert_eq!(ui.main, original.main);
            assert_eq!(ui.slots, original.slots);
        }
    }
    #[test]
    fn swaps_are_exact_and_reversible() {
        let mut s = Telemetry::default();
        let old = s.slots.clone();
        let main = s.main;
        s.swap(3);
        assert_eq!(s.main, old[3]);
        assert_eq!(s.slots[3], main);
        s.swap(3);
        assert_eq!(s.main, main);
        assert_eq!(s.slots, old);
        assert!(!s.swap(s.slots.len()));
    }
    #[test]
    fn overlays_preserve_domains_and_inventory() {
        let mut s = Telemetry::default();
        s.swap(4);
        assert!(s.overlay(Channel::Power));
        assert!(!s.overlay(Channel::Dyno));
        assert!(s.overlay(Channel::Torque));
        assert!(!s.overlay(Channel::Throttle));
        s.swap(4);
        assert!(s.overlays.is_empty());
        assert_eq!(s.main, Channel::Dyno);
    }
    #[test]
    fn reorder_and_settings_follow_channel() {
        let mut s = Telemetry::default();
        s.views[Channel::Torque.index()].trace = false;
        assert!(s.reorder(0, 3));
        assert_eq!(s.slots[3], Channel::Torque);
        s.swap(3);
        assert!(!s.view(s.main).trace);
        assert!(!s.reorder(s.slots.len(), 0));
    }
    #[test]
    fn input_scrolls_only_telemetry_and_clamps() {
        let mut s = Telemetry::default();
        s.input(Pointer {
            x: 500,
            y: 300,
            wheel: -200,
            ..Pointer::default()
        });
        assert_eq!(s.scroll, 0);
        s.input(Pointer {
            x: 1000,
            y: 300,
            wheel: -200,
            ..Pointer::default()
        });
        assert_eq!(s.scroll, s.max_scroll());
    }
    #[test]
    fn mouse_starter_releases_and_toggles_are_edges() {
        let mut s = Telemetry::default();
        assert_eq!(
            s.input(Pointer {
                x: 630,
                y: 50,
                pressed: true,
                down: true,
                ..Pointer::default()
            }),
            vec![Key::S]
        );
        assert!(s.input(Pointer::default()).is_empty());
        assert_eq!(
            s.input(Pointer {
                x: 730,
                y: 50,
                pressed: true,
                down: true,
                ..Pointer::default()
            }),
            vec![Key::D]
        );
        assert!(s
            .input(Pointer {
                x: 730,
                y: 50,
                down: true,
                ..Pointer::default()
            })
            .is_empty());
    }

    #[test]
    fn displayed_swap_button_hits_its_exact_originating_slot_after_scrolling() {
        let mut s = Telemetry::default();
        s.input(Pointer {
            x: 1000,
            y: 300,
            wheel: -2,
            ..Pointer::default()
        });
        let index = 2;
        let channel = s.slots[index];
        let main = s.main;
        let y = s.row_top(index) + s.view(channel).height - 15;
        s.input(Pointer {
            x: 1220,
            y,
            pressed: true,
            ..Pointer::default()
        });
        assert_eq!(s.main, channel);
        assert_eq!(s.slots[index], main);
    }
    #[test]
    fn presentation_buttons_and_arrow_targets_match_drawn_positions() {
        let mut s = Telemetry::default();
        let c = s.slots[0];
        let y = s.row_top(0) + s.view(c).height - 15;
        s.input(Pointer {
            x: 1045,
            y,
            pressed: true,
            ..Pointer::default()
        });
        assert!(!s.view(c).trace);
        s.input(Pointer {
            x: 1100,
            y,
            pressed: true,
            ..Pointer::default()
        });
        assert_eq!(s.view(c).height, 180);
        let y = s.row_top(0) + s.view(c).height - 15;
        s.input(Pointer {
            x: 1000,
            y,
            pressed: true,
            ..Pointer::default()
        });
        assert_eq!(s.slots[1], c);
    }

    #[test]
    fn load_button_has_one_consumable_request_and_cancels_starter() {
        let mut s = Telemetry::default();
        s.input(Pointer {
            x: 630,
            y: 50,
            pressed: true,
            down: true,
            ..Default::default()
        });
        assert!(s
            .input(Pointer {
                x: 1100,
                y: 85,
                pressed: true,
                down: true,
                ..Default::default()
            })
            .is_empty());
        assert!(s.take_load_request());
        assert!(!s.take_load_request());
        assert!(s
            .input(Pointer {
                down: true,
                ..Default::default()
            })
            .is_empty());
    }
    #[test]
    fn cover_animates_remains_open_and_can_reverse_without_jumping() {
        let mut s = Telemetry::default();
        assert_eq!(s.cover_fraction(false), 0.);
        s.advance_cover(true, 0.1);
        let halfway = s.cover_fraction(true);
        assert!(halfway > 0. && halfway < 1.);
        s.advance_cover(false, 0.01);
        assert!(s.cover_fraction(false) < halfway);
        for _ in 0..5 {
            s.advance_cover(true, 0.1);
        }
        assert_eq!(s.cover_fraction(true), 1.);
        s.advance_cover(true, 0.1);
        assert_eq!(s.cover_fraction(true), 1.);
        for _ in 0..5 {
            s.advance_cover(false, 0.1);
        }
        assert_eq!(s.cover_fraction(false), 0.);
        s.advance_cover(true, f64::NAN);
        assert_eq!(s.cover_fraction(true), 0.);
    }
    #[test]
    fn collapsed_telemetry_cannot_be_scrolled_or_modified() {
        let mut s = Telemetry::default();
        let main = s.main;
        s.input(Pointer {
            x: 1240,
            y: 130,
            pressed: true,
            ..Default::default()
        });
        assert!(s.collapsed);
        s.input(Pointer {
            x: 1220,
            y: 270,
            pressed: true,
            wheel: -5,
            ..Default::default()
        });
        assert_eq!(s.main, main);
        assert_eq!(s.scroll, 0);
        s.input(Pointer {
            x: 1240,
            y: 130,
            pressed: true,
            ..Default::default()
        });
        assert!(!s.collapsed);
    }
    #[test]
    fn scrollbar_drag_and_channel_drag_preserve_inventory_and_settings() {
        let mut s = Telemetry::default();
        let original = s.slots.clone();
        s.input(Pointer {
            x: 1260,
            y: 170,
            pressed: true,
            down: true,
            ..Default::default()
        });
        s.input(Pointer {
            x: 1260,
            y: 650,
            down: true,
            ..Default::default()
        });
        assert_eq!(s.scroll, s.max_scroll());
        s.input(Pointer::default());
        s.scroll = 0;
        let c = s.slots[0];
        s.views[c.index()].trace = false;
        s.input(Pointer {
            x: 965,
            y: 160,
            pressed: true,
            down: true,
            ..Default::default()
        });
        let target = s.row_top(2) + 40;
        s.input(Pointer {
            x: 1000,
            y: target,
            down: false,
            ..Default::default()
        });
        assert_eq!(s.slots[2], c);
        assert!(!s.view(c).trace);
        let mut expected = original;
        expected.remove(0);
        expected.insert(2, c);
        assert_eq!(s.slots, expected);
    }

    #[test]
    fn recent_menu_is_bounded_deduplicated_and_requests_an_exact_path() {
        let mut s = Telemetry::default();
        for i in 0..12 {
            s.record_engine(&format!("dir{i}/same.mr"));
        }
        assert_eq!(s.recent.len(), 8);
        s.record_engine("dir8/same.mr");
        assert_eq!(s.recent[0], "dir8/same.mr");
        assert_eq!(s.recent.len(), 8);
        let expected = s.recent[2].clone();
        s.input(Pointer {
            x: 1100,
            y: 55,
            pressed: true,
            ..Default::default()
        });
        assert!(s.recent_open);
        assert!(s
            .input(Pointer {
                x: 1100,
                y: 72 + 26 * 2 + 10,
                pressed: true,
                ..Default::default()
            })
            .is_empty());
        assert!(!s.recent_open);
        assert_eq!(s.take_recent_request(), Some(expected));
        assert_eq!(s.take_recent_request(), None);
        assert!(!s.take_load_request());
    }
    #[test]
    fn settings_modes_ranges_height_and_window_follow_the_channel() {
        let mut s = Telemetry::default();
        s.swap(4);
        let c = s.main;
        s.input(Pointer {
            x: settings_button_x(primary_width(false)) + 20,
            y: 482,
            pressed: true,
            ..Default::default()
        });
        assert_eq!(s.settings, Some(c));
        let click = |s: &mut Telemetry, x, y| {
            s.input(Pointer {
                x,
                y,
                pressed: true,
                ..Default::default()
            });
        };
        click(&mut s, 500, 280);
        assert!(!s.view(c).trace && s.view(c).numeric);
        click(&mut s, 500, 280);
        assert!(s.view(c).trace && !s.view(c).numeric);
        click(&mut s, 500, 280);
        assert!(s.view(c).trace && s.view(c).numeric);
        click(&mut s, 800, 325);
        assert_eq!(s.view(c).height, 156);
        click(&mut s, 500, 370);
        assert_eq!(s.view(c).range_percent, Some(50));
        click(&mut s, 500, 415);
        assert_eq!(s.view(c).window_seconds, 2);
        click(&mut s, 800, 520);
        assert_eq!(s.settings, None);
        let before = s.view(c);
        s.swap(4);
        s.reorder(4, 0);
        assert_eq!(s.view(c), before);
    }
    #[test]
    fn auto_ranges_preserve_percent_scale_and_signed_solver_outputs() {
        let s = Telemetry::default();
        let mut h = crate::History::new(5);
        let r = Readout {
            throttle: 1.,
            torque: -1200.,
            power: -400.,
            rpm: 3000.,
            dyno: true,
            ..Default::default()
        };
        h.push(&r);
        assert_eq!(s.range(Channel::Throttle, &r, &h), 100.);
        let (lo, hi) = s.bounds(Channel::Dyno, &r, &h, false);
        assert!(lo <= -1200. && hi >= 1200.);
        let (lo, hi) = s.bounds(Channel::Power, &r, &h, true);
        assert!(lo <= -400. && hi >= 400.);
    }
    #[test]
    fn settings_modal_consumes_clicks_without_toggling_engine_switches() {
        let mut s = Telemetry::default();
        s.settings = Some(Channel::Rpm);
        assert!(s
            .input(Pointer {
                x: 730,
                y: 50,
                pressed: true,
                ..Default::default()
            })
            .is_empty());
        assert_eq!(s.settings, None);
    }

    #[test]
    fn dyno_run_buttons_and_modal_actions_are_consumable_and_domain_scoped() {
        let mut ui = Telemetry::default();
        for collapsed in [false, true] {
            ui.collapsed = collapsed;
            let primary_w = primary_width(collapsed);
            for (i, action) in DYNO_ACTIONS.into_iter().enumerate() {
                let (bx, bw) = dyno_button_rect(primary_w, i);
                ui.input(Pointer {
                    x: bx + bw / 2,
                    y: 482,
                    pressed: true,
                    ..Default::default()
                });
                assert_eq!(ui.take_dyno_action(), Some(action));
                assert_eq!(ui.take_dyno_action(), None);
            }
            ui.input(Pointer {
                x: settings_button_x(primary_w) + 10,
                y: 482,
                pressed: true,
                ..Default::default()
            });
            assert_eq!(ui.settings, Some(Channel::Dyno));
            ui.settings = None;
        }
        ui.collapsed = false;
        ui.settings = Some(Channel::Dyno);
        ui.input(Pointer {
            x: 450,
            y: 520,
            pressed: true,
            ..Default::default()
        });
        assert_eq!(ui.take_dyno_action(), Some(DynoAction::Clear));
        ui.settings = None;
        ui.swap(4);
        ui.input(Pointer {
            x: dyno_button_rect(primary_width(false), 3).0 + 10,
            y: 482,
            pressed: true,
            ..Default::default()
        });
        assert_eq!(ui.take_dyno_action(), None);
    }
    #[test]
    fn accumulated_wheel_input_saturates_without_overflow() {
        let mut ui = Telemetry::default();
        ui.input(Pointer {
            x: 1100,
            y: 200,
            wheel: i32::MIN,
            ..Default::default()
        });
        assert_eq!(ui.scroll, ui.max_scroll());
        ui.input(Pointer {
            x: 1100,
            y: 200,
            wheel: i32::MAX,
            ..Default::default()
        });
        assert_eq!(ui.scroll, 0);
    }
    #[test]
    fn new_channels_inventory_metadata_scaling_and_domain_rules() {
        let mut s = Telemetry::default();
        assert_eq!(s.slots.len(), 22);
        assert_eq!(s.slots[15], Channel::Exhaust);
        assert_eq!(s.slots[16], Channel::Audio);
        assert_eq!(s.slots[17], Channel::VolumetricEfficiency);
        assert_eq!(s.slots[18], Channel::ExhaustTemperature);
        assert_eq!(s.slots[19], Channel::IntakeFlow);
        assert_eq!(s.slots[20], Channel::SimFrequency);
        assert_eq!(s.slots[21], Channel::Fps);
        for c in [
            Channel::ManifoldPressure,
            Channel::Exhaust,
            Channel::Clutch,
            Channel::Audio,
            Channel::VolumetricEfficiency,
            Channel::IntakeAfr,
            Channel::ExhaustTemperature,
            Channel::IntakeFlow,
            Channel::SimFrequency,
            Channel::Fps,
        ] {
            assert!(s.slots.contains(&c));
            assert!(s.main != c);
            assert!(!c.name().is_empty());
            assert!(c.name().is_ascii());
            assert!(c.unit().is_ascii());
        }

        let mut h = crate::History::new(4);
        let r = Readout {
            manifold_pressure: 82.5,
            exhaust_pressure: 118.4,
            clutch: 0.72,
            audio_queue_ms: 41.2,
            volumetric_efficiency: 91.5,
            intake_afr: 14.7,
            exhaust_temperature: 100.0,
            intake_flow: 28.316846592 / 60.0,
            simulation_frequency: 20_000.0,
            fps: 59.8,
            ..Default::default()
        };
        h.push(&r);

        assert_eq!(Channel::ManifoldPressure.unit(), "KPA ABS");
        assert_eq!(Channel::Exhaust.unit(), "KPA ABS");
        assert_eq!(Channel::Clutch.unit(), "%");
        assert_eq!(Channel::Audio.unit(), "MS");
        assert_eq!(Channel::VolumetricEfficiency.unit(), "%");
        assert_eq!(Channel::ExhaustTemperature.unit(), "DEG C");
        assert_eq!(Channel::IntakeFlow.unit(), "L/S");
        assert_eq!(Channel::SimFrequency.unit(), "HZ");
        assert_eq!(Channel::Fps.unit(), "FPS");
        assert_eq!(s.readout(Channel::ManifoldPressure, &r, &h), Some(82.5));
        assert_eq!(s.readout(Channel::Exhaust, &r, &h), Some(118.4));
        assert_eq!(s.readout(Channel::Clutch, &r, &h), Some(72.0));
        assert_eq!(s.readout(Channel::Audio, &r, &h), Some(41.2));
        assert_eq!(s.readout(Channel::VolumetricEfficiency, &r, &h), Some(91.5));
        assert_eq!(s.readout(Channel::ExhaustTemperature, &r, &h), Some(100.0));
        let expected_flow = 28.316846592 / 60.0;
        assert!((s.readout(Channel::IntakeFlow, &r, &h).unwrap() - expected_flow).abs() < 1e-12);
        assert_eq!(s.readout(Channel::SimFrequency, &r, &h), Some(20_000.0));
        assert_eq!(s.readout(Channel::Fps, &r, &h), Some(59.8));
        assert_eq!(Channel::SimFrequency.format_value(20_000.0), "20000 HZ");
        assert_eq!(Channel::Fps.format_value(59.8), "59.8 FPS");

        assert_eq!(s.range(Channel::ManifoldPressure, &r, &h), 120.);
        assert_eq!(s.range(Channel::Exhaust, &r, &h), 150.);
        assert_eq!(s.range(Channel::Clutch, &r, &h), 100.);
        assert_eq!(s.range(Channel::Audio, &r, &h), 100.);
        assert_eq!(s.range(Channel::VolumetricEfficiency, &r, &h), 120.);
        assert_eq!(s.range(Channel::ExhaustTemperature, &r, &h), 800.);
        assert_eq!(s.range(Channel::IntakeFlow, &r, &h), 50.);
        assert_eq!(s.range(Channel::SimFrequency, &r, &h), 20_000.);
        assert_eq!(s.range(Channel::Fps, &r, &h), 120.);

        let mut imp = UnitSystem::Imperial;
        assert!((imp.convert(Channel::Exhaust, 6.894757293168361) - 1.).abs() < 1e-12);
        assert_eq!(imp.unit(Channel::Exhaust), "PSI ABS");
        assert!((imp.convert(Channel::ExhaustTemperature, 0.0) - 32.0).abs() < 1e-12);
        assert!((imp.convert(Channel::ExhaustTemperature, 100.0) - 212.0).abs() < 1e-12);
        assert_eq!(imp.unit(Channel::ExhaustTemperature), "DEG F");
        assert!((imp.convert(Channel::IntakeFlow, 28.316846592 / 60.0) - 1.0).abs() < 1e-12);
        assert_eq!(imp.unit(Channel::IntakeFlow), "SCFM");
        assert_eq!(imp.unit(Channel::SimFrequency), "HZ");
        assert_eq!(imp.unit(Channel::Fps), "FPS");
        imp.toggle();
        assert_eq!(imp.unit(Channel::Exhaust), "KPA ABS");
        assert_eq!(imp.unit(Channel::ExhaustTemperature), "DEG C");

        // Promote Audio (slot 16) and the last slot (Fps) after scrolling,
        // then overlay two time-domain channels and verify domain isolation.
        assert!(s.swap(16));
        assert_eq!(s.main, Channel::Audio);
        s.input(Pointer {
            x: 1000,
            y: 300,
            wheel: -200,
            ..Default::default()
        });
        assert_eq!(s.scroll, s.max_scroll());
        let last = s.slots.len() - 1;
        let y = s.row_top(last) + s.view(Channel::Fps).height - 15;
        s.input(Pointer {
            x: 1220,
            y,
            pressed: true,
            ..Default::default()
        });
        assert_eq!(s.main, Channel::Fps);
        assert_eq!(s.slots[last], Channel::Audio);
        assert!(s.overlay(Channel::ManifoldPressure));
        assert!(s.overlay(Channel::Clutch));
        assert!(!s.overlay(Channel::Dyno));
        assert!(!s.overlay(Channel::Exhaust)); // max 2 overlays
    }
    #[test]
    fn gear_is_solver_backed_discrete_and_keeps_settings_on_promotion() {
        let mut ui = Telemetry::default();
        let r = Readout {
            gear: -1,
            ..Default::default()
        };
        assert_eq!(Channel::Gear.value(&r), 0.);
        assert_eq!(Channel::Gear.format_value(1.), "1");
        assert_eq!(Channel::Gear.format_value(0.), "N");
        let slot = ui.slots.iter().position(|c| *c == Channel::Gear).unwrap();
        let view = ui.view(Channel::Gear);
        assert!(ui.swap(slot));
        assert_eq!(ui.main, Channel::Gear);
        assert_eq!(ui.view(Channel::Gear), view);
        assert!(ui.overlay(Channel::Rpm));
        assert!(!ui.overlay(Channel::Dyno));
    }
    #[test]
    fn row_buttons_use_drawn_edges_and_ignore_gaps() {
        for offset in [34, 35, 70, 71, 106, 120, 155, 160, 236, 238] {
            let mut ui = Telemetry::default();
            let old = ui.slots.clone();
            let c = ui.slots[0];
            let before = ui.view(c);
            ui.input(Pointer {
                x: 958 + offset,
                y: ui.row_top(0) + 110,
                pressed: true,
                ..Default::default()
            });
            assert_eq!(ui.slots, old);
            assert_eq!(ui.view(c), before);
            assert!(ui.overlays.is_empty());
            assert_eq!(ui.main, Channel::Dyno);
        }
        let mut ui = Telemetry::default();
        ui.input(Pointer {
            x: 958 + 239,
            y: ui.row_top(0) + 110,
            pressed: true,
            ..Default::default()
        });
        assert_eq!(ui.main, Channel::Torque);
    }
    #[test]
    fn modal_button_gaps_do_not_change_state_or_queue_destructive_actions() {
        let mut ui = Telemetry::default();
        ui.settings = Some(Channel::Dyno);
        for x in [550, 560, 569, 710, 720, 729] {
            ui.input(Pointer {
                x,
                y: 405,
                pressed: true,
                ..Default::default()
            });
            assert_eq!(ui.take_dyno_action(), None);
            let before = ui.view(Channel::Dyno);
            ui.input(Pointer {
                x,
                y: 360,
                pressed: true,
                ..Default::default()
            });
            assert_eq!(ui.view(Channel::Dyno), before);
        }
        // The mode button spans the full width; its centre is not a gap.
        let before = ui.view(Channel::Dyno);
        ui.input(Pointer {
            x: 560,
            y: 280,
            pressed: true,
            ..Default::default()
        });
        assert_ne!(ui.view(Channel::Dyno), before);
        ui.input(Pointer {
            x: 450,
            y: 537,
            pressed: true,
            ..Default::default()
        });
        assert_eq!(ui.take_dyno_action(), None);
    }
}

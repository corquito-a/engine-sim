//! Stackable experiment dropdown over the existing dashboard. Opening Debug
//! never changes the renderer's dimensions, coordinates, scroll or arrangement.
use crate::telemetry::Pointer;
use crate::{console_font, Dashboard, Framebuffer, History, Readout, Rgba8};
use engine_sim_app::input::Key;

const WIDTH: i32 = 600;
const HEIGHT: i32 = 168;
const TOP: i32 = 86;
const BUTTON_LEFT: i32 = 22;
const BUTTON_TOP: i32 = 58;
const INK: Rgba8 = Rgba8::rgb(41, 58, 67);
const PAPER: Rgba8 = Rgba8::rgb(255, 252, 242);

impl Dashboard {
    fn debug_left(&self) -> i32 {
        BUTTON_LEFT.min((self.width as i32 - WIDTH).max(0))
    }

    pub fn input(&mut self, p: Pointer) -> Vec<Key> {
        if p.pressed
            && (BUTTON_LEFT..BUTTON_LEFT + 104).contains(&p.x)
            && (BUTTON_TOP..BUTTON_TOP + 24).contains(&p.y)
        {
            self.telemetry.debug_open = !self.telemetry.debug_open;
            self.telemetry.cancel_pointer();
            return vec![];
        }
        let left = self.debug_left();
        if self.telemetry.debug_open
            && (left..left + WIDTH).contains(&p.x)
            && (TOP..TOP + HEIGHT).contains(&p.y)
        {
            if p.pressed {
                let (x, y) = (p.x - left, p.y - TOP);
                if (16..WIDTH - 16).contains(&x) {
                    if (32..58).contains(&y) {
                        self.telemetry.corrected_exhaust_delay =
                            !self.telemetry.corrected_exhaust_delay;
                    }
                    if (64..90).contains(&y) {
                        self.telemetry.corrected_pi = !self.telemetry.corrected_pi;
                    }
                    if (104..134).contains(&y) {
                        if (16..132).contains(&x) {
                            self.telemetry.corrected_exhaust_delay = true;
                            self.telemetry.corrected_pi = true;
                        } else if (144..276).contains(&x) {
                            self.telemetry.corrected_exhaust_delay = false;
                            self.telemetry.corrected_pi = false;
                        } else if (288..500).contains(&x) {
                            self.telemetry.request_experiments();
                        }
                    }
                }
                self.telemetry.cancel_pointer();
            }
            return vec![]; // Never click/scroll through the dropdown.
        }
        self.input_content(p) // Original dashboard coordinates, unchanged.
    }

    pub fn draw(&self, frame: &mut Framebuffer, r: &Readout, history: &History) {
        self.draw_content(frame, r, history);
        if self.telemetry.debug_open {
            let left = self.debug_left();
            frame.fill_rect(left, TOP, WIDTH, HEIGHT, PAPER);
            frame.stroke_rect(left, TOP, WIDTH, HEIGHT, INK);
            console_font::draw(
                frame,
                left + 16,
                TOP + 10,
                2,
                "DEBUG / STACKABLE EXPERIMENTS",
                INK,
            );
            for (y, on, label) in [
                (
                    32,
                    self.telemetry.corrected_exhaust_delay,
                    "B: DELAY USES SIMULATION FREQUENCY",
                ),
                (
                    64,
                    self.telemetry.corrected_pi,
                    "C: CORRECTED CORE PI (PI-ONLY)",
                ),
            ] {
                frame.stroke_rect(left + 16, TOP + y + 2, 20, 20, INK);
                if on {
                    console_font::draw(frame, left + 21, TOP + y + 7, 2, "X", INK);
                }
                console_font::draw(frame, left + 46, TOP + y + 8, 2, label, INK);
            }
            for (x, w, label) in [
                (16, 116, "SELECT ALL"),
                (144, 132, "SELECT NONE"),
                (288, 212, "APPLY & RESTART"),
            ] {
                frame.stroke_rect(left + x, TOP + 104, w, 30, INK);
                console_font::draw(frame, left + x + 8, TOP + 115, 2, label, INK);
            }
            let applied = self.telemetry.applied_experiments;
            let status = format!(
                "APPLIED B:{} C:{} / {}",
                if applied.corrected_delay { "ON" } else { "OFF" },
                if applied.corrected_pi { "ON" } else { "OFF" },
                if self.telemetry.selected_experiments() == applied {
                    "NO PENDING CHANGES"
                } else {
                    "PENDING RESTART"
                }
            );
            console_font::draw(frame, left + 16, TOP + 146, 1, &status, INK);
        }
        frame.fill_rect(BUTTON_LEFT, BUTTON_TOP, 104, 24, INK);
        frame.stroke_rect(BUTTON_LEFT, BUTTON_TOP, 104, 24, PAPER);
        console_font::draw(
            frame,
            BUTTON_LEFT + 8,
            BUTTON_TOP + 7,
            2,
            if self.telemetry.debug_open {
                "DEBUG ^"
            } else {
                "DEBUG V"
            },
            PAPER,
        );
        let fps = self
            .frame_rate
            .value()
            .map_or_else(|| "FPS --".into(), |v| format!("FPS {v:.1}"));
        let x = self.width as i32 - 120;
        frame.fill_rect(x, 3, 112, 24, INK);
        console_font::draw(frame, x + 8, 10, 2, &fps, PAPER);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dashboard::Colours;
    fn click(x: i32, y: i32) -> Pointer {
        Pointer {
            x,
            y,
            pressed: true,
            down: true,
            ..Default::default()
        }
    }
    #[test]
    fn choices_stack_and_are_staged_until_apply() {
        for (w, h) in [(640, 480), (1280, 800), (3840, 2160)] {
            let mut d = Dashboard::new(w, h, Colours::default_palette());
            assert!(d.input(click(BUTTON_LEFT + 50, BUTTON_TOP + 12)).is_empty());
            let left = d.debug_left();
            assert!(d.telemetry.debug_open);
            d.input(click(left + 25, TOP + 42));
            d.input(click(left + 25, TOP + 74));
            assert!(d.telemetry.corrected_pi && d.telemetry.corrected_exhaust_delay);
            assert_eq!(d.telemetry.take_experiment_request(), None);
            assert!(!d.telemetry.applied_experiments.corrected_pi);
            d.input(click(left + 310, TOP + 115));
            let request = d.telemetry.take_experiment_request().unwrap();
            assert!(request.corrected_delay && request.corrected_pi);
            assert_eq!(d.telemetry.take_experiment_request(), None);
            assert!(d.telemetry.debug_open);
            d.input(click(left + 160, TOP + 115));
            assert!(!d.telemetry.corrected_pi && !d.telemetry.corrected_exhaust_delay);
            d.input(click(left + 40, TOP + 115));
            assert!(d.telemetry.corrected_pi && d.telemetry.corrected_exhaust_delay);
            d.input(Pointer {
                x: left + 25,
                y: TOP + 42,
                down: true,
                ..Default::default()
            });
            assert!(d.telemetry.corrected_exhaust_delay);
            d.input(click(BUTTON_LEFT + 50, BUTTON_TOP + 12));
            assert!(!d.telemetry.debug_open);
        }
    }
    #[test]
    fn dropdown_does_not_move_or_change_any_pixels_outside_its_bounds() {
        for (w, h) in [(640, 480), (1280, 800)] {
            let mut d = Dashboard::new(w, h, Colours::default_palette());
            let r = Readout::default();
            let history = History::new(4);
            let mut baseline = Framebuffer::new(w, h);
            d.draw(&mut baseline, &r, &history);
            d.telemetry.debug_open = true;
            let mut overlay = Framebuffer::new(w, h);
            d.draw(&mut overlay, &r, &history);
            let left = d.debug_left();
            for y in 0..h as i32 {
                for x in 0..w as i32 {
                    if ((left..left + WIDTH).contains(&x) && (TOP..TOP + HEIGHT).contains(&y))
                        || ((BUTTON_LEFT..BUTTON_LEFT + 104).contains(&x)
                            && (BUTTON_TOP..BUTTON_TOP + 24).contains(&y))
                    {
                        continue;
                    }
                    let at = (y as usize * w + x as usize) * 4;
                    assert_eq!(
                        &baseline.pixels()[at..at + 4],
                        &overlay.pixels()[at..at + 4]
                    );
                }
            }
            let scroll = d.telemetry.scroll;
            assert!(d
                .input(Pointer {
                    x: left + 30,
                    y: TOP + 80,
                    wheel: -1,
                    ..Default::default()
                })
                .is_empty());
            assert_eq!(d.telemetry.scroll, scroll);
        }
    }
}

/// Completed display frames per wall-clock second, never configured simulation Hz.
#[derive(Clone, Debug, Default)]
pub(crate) struct FrameRate {
    since: Option<std::time::Instant>,
    frames: usize,
    fps: Option<f64>,
}
impl FrameRate {
    fn record(&mut self, now: std::time::Instant) {
        let Some(since) = self.since else {
            self.since = Some(now);
            return;
        };
        self.frames += 1;
        let elapsed = now.duration_since(since).as_secs_f64();
        if elapsed >= 0.5 {
            self.fps = Some(self.frames as f64 / elapsed);
            self.frames = 0;
            self.since = Some(now);
        }
    }
    fn value(&self) -> Option<f64> {
        self.fps
    }
}
impl Dashboard {
    /// Called after a completed native presentation or live-preview frame send.
    pub fn note_frame_presented(&mut self) {
        self.frame_rate.record(std::time::Instant::now());
    }
}

#[cfg(test)]
mod fps_tests {
    use super::FrameRate;
    #[test]
    fn measured_from_completed_frames_and_real_elapsed_time() {
        let start = std::time::Instant::now();
        let mut fps = FrameRate::default();
        assert_eq!(fps.value(), None);
        fps.record(start);
        for i in 1..=30 {
            fps.record(start + std::time::Duration::from_secs_f64(i as f64 / 60.0));
        }
        assert_eq!(fps.value(), Some(60.0));
        // Same number of frames taking twice as long must show half the FPS.
        for i in 1..=15 {
            fps.record(start + std::time::Duration::from_secs_f64(0.5 + i as f64 / 30.0));
        }
        assert_eq!(fps.value(), Some(30.0));
    }
}

//! Bounded, independently selectable dyno runs. Points from different runs are
//! never joined into one RPM curve. Capture continues while an older run is viewed.
use crate::Readout;
use std::collections::VecDeque;
const MAX_RUNS: usize = 4;
#[derive(Clone, Debug)]
pub struct Run {
    pub id: u64,
    pub hold: bool,
    pub gear: Option<i32>,
    pub wheel_points: VecDeque<(f64, f64)>,
    pub points: VecDeque<(f64, f64, f64)>,
    pub discarded: u64,
    last_time: Option<f64>,
}
#[derive(Clone, Debug)]
pub struct Capture {
    runs: VecDeque<Run>,
    capacity: usize,
    selected: Option<u64>,
    active: Option<u64>,
    next_id: u64,
    engaged: bool,
    armed: bool,
    interrupted: bool,
}
impl Capture {
    pub fn new(capacity: usize) -> Self {
        Self {
            runs: VecDeque::new(),
            capacity: capacity.max(2),
            selected: None,
            active: None,
            next_id: 1,
            engaged: false,
            armed: false,
            interrupted: false,
        }
    }
    pub fn selected(&self) -> Option<&Run> {
        self.runs.iter().find(|r| Some(r.id) == self.selected)
    }
    pub fn len(&self) -> usize {
        self.runs.len()
    }
    pub fn selected_is_armed(&self) -> bool {
        self.armed && self.active == self.selected
    }
    pub fn is_capturing_selected(&self) -> bool {
        self.engaged && self.active == self.selected && self.active.is_some()
    }
    pub fn navigate(&mut self, step: i32) {
        if self.runs.is_empty() {
            return;
        }
        let index = self
            .runs
            .iter()
            .position(|r| Some(r.id) == self.selected)
            .unwrap_or(self.runs.len() - 1);
        let next = (index as i32)
            .saturating_add(step)
            .clamp(0, self.runs.len() as i32 - 1) as usize;
        self.selected = Some(self.runs[next].id);
    }
    fn allocate(&mut self, hold: bool, gear: Option<i32>) {
        if self.runs.len() == MAX_RUNS {
            self.runs.pop_front();
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.runs.push_back(Run {
            id,
            hold,
            gear,
            wheel_points: VecDeque::new(),
            points: VecDeque::new(),
            discarded: 0,
            last_time: None,
        });
        self.active = Some(id);
        self.selected = Some(id);
    }
    pub fn begin(&mut self) {
        self.allocate(false, None);
        self.armed = true;
    }
    /// Clearing the captures does not affect ignition, dyno or the time history.
    pub fn clear(&mut self) {
        self.runs.clear();
        self.selected = None;
        self.active = None;
        self.armed = false;
        self.interrupted = false;
    }
    pub fn push(&mut self, r: &Readout) {
        let gear = r.rolling_road.then_some(r.gear);
        let valid = r.dyno
            && (!r.rolling_road || (r.gear >= 0 && r.clutch >= 0.95 && r.wheel_power.is_finite()))
            && r.rpm.is_finite()
            && r.torque.is_finite()
            && r.power.is_finite()
            && r.engine_time.is_finite();
        if valid {
            let active = self.runs.back().filter(|run| Some(run.id) == self.active);
            let boundary = self.interrupted
                || !self.engaged
                || active.is_none_or(|run| {
                    run.hold != r.dyno_hold
                        || run.gear != gear
                        || run.last_time.is_some_and(|t| r.engine_time < t)
                });
            if boundary && !self.armed {
                self.allocate(r.dyno_hold, gear);
            }
            let run = self.runs.back_mut().expect("valid dyno capture has a run");
            run.hold = r.dyno_hold;
            run.gear = gear;
            if run.points.len() == self.capacity {
                run.points.pop_front();
                if !run.wheel_points.is_empty() {
                    run.wheel_points.pop_front();
                }
                run.discarded = run.discarded.saturating_add(1);
            }
            run.points.push_back((r.rpm, r.torque, r.power));
            if r.rolling_road {
                run.wheel_points.push_back((r.rpm, r.wheel_power));
            }
            run.last_time = Some(r.engine_time);
            self.armed = false;
            self.interrupted = false;
        } else if r.dyno {
            // Missing samples cannot silently bridge two measured segments,
            // even if an invalid sample was the first frame after engagement.
            // Allocate only when a valid sample arrives: no phantom runs.
            self.interrupted = true;
        }
        self.engaged = r.dyno;
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn reading(time: f64, on: bool) -> Readout {
        Readout {
            engine_time: time,
            dyno: on,
            rpm: 1000. + time * 100.,
            torque: -80.,
            power: -20.,
            ..Default::default()
        }
    }
    #[test]
    fn road_runs_keep_wheel_results_but_never_join_gears_or_open_clutch() {
        let mut capture = Capture::new(3);
        let base = Readout {
            dyno: true,
            rolling_road: true,
            gear: 3,
            clutch: 1.,
            rpm: 3000.,
            torque: 150.,
            power: 45.,
            wheel_power: 42.,
            ..Default::default()
        };
        for i in 0..5 {
            capture.push(&Readout {
                engine_time: i as f64,
                ..base
            });
        }
        assert_eq!(capture.selected().unwrap().points.len(), 3);
        assert_eq!(capture.selected().unwrap().wheel_points.len(), 3);
        assert_eq!(capture.selected().unwrap().gear, Some(3));
        capture.push(&Readout {
            engine_time: 5.,
            gear: 4,
            ..base
        });
        assert_eq!(capture.len(), 2);
        assert_eq!(capture.selected().unwrap().points.len(), 1);
        capture.push(&Readout {
            engine_time: 6.,
            gear: 4,
            clutch: 0.,
            ..base
        });
        capture.push(&Readout {
            engine_time: 7.,
            gear: 4,
            ..base
        });
        assert_eq!(capture.len(), 3);
        assert_eq!(capture.selected().unwrap().wheel_points[0], (3000., 42.));
        capture.push(&Readout {
            engine_time: 8.,
            gear: -1,
            ..base
        });
        assert_eq!(capture.selected().unwrap().points.len(), 1);
    }
    #[test]
    fn engagement_and_mode_changes_start_distinct_runs() {
        let mut c = Capture::new(8);
        c.push(&reading(0., true));
        c.push(&reading(1., true));
        assert_eq!(c.selected().unwrap().points.len(), 2);
        c.push(&reading(2., false));
        c.push(&reading(3., true));
        assert_eq!(c.len(), 2);
        assert_eq!(c.selected().unwrap().points.len(), 1);
        c.push(&Readout {
            dyno_hold: true,
            ..reading(4., true)
        });
        assert_eq!(c.len(), 3);
        assert!(c.selected().unwrap().hold);
    }
    #[test]
    fn browsing_does_not_redirect_capture_and_storage_is_bounded() {
        let mut c = Capture::new(3);
        for i in 0..8 {
            c.push(&reading(i as f64, false));
            c.push(&reading(i as f64, true));
        }
        assert_eq!(c.len(), 4);
        c.navigate(-1);
        let viewed = c.selected().unwrap().id;
        c.push(&reading(9., true));
        assert_eq!(c.selected().unwrap().id, viewed);
        assert!(!c.is_capturing_selected());
        c.navigate(1);
        assert!(c.is_capturing_selected());
        for i in 10..20 {
            c.push(&reading(i as f64, true));
        }
        assert_eq!(c.selected().unwrap().points.len(), 3);
        assert!(c.selected().unwrap().discarded > 0);
    }
    #[test]
    fn manual_new_clear_and_clock_rewind_do_not_join_old_curves() {
        let mut c = Capture::new(5);
        c.push(&reading(3., true));
        c.begin();
        let id = c.selected().unwrap().id;
        assert!(c.selected().unwrap().points.is_empty());
        c.push(&reading(4., true));
        assert_eq!(c.selected().unwrap().id, id);
        assert_eq!(c.len(), 2);
        c.push(&reading(1., true));
        assert_eq!(c.len(), 3);
        c.clear();
        assert!(c.selected().is_none());
        c.push(&reading(2., true));
        assert_eq!(c.len(), 1);
        assert_eq!(c.selected().unwrap().points.len(), 1);
    }
    #[test]
    fn invalid_measurements_never_create_phantom_runs() {
        let mut c = Capture::new(3);
        c.push(&Readout {
            torque: f64::NAN,
            ..reading(1., true)
        });
        assert_eq!(c.len(), 0);
        c.push(&reading(2., true));
        assert_eq!(c.len(), 1);
    }
    #[test]
    fn invalid_reengagement_and_mode_samples_cannot_rejoin_a_stored_curve() {
        let mut c = Capture::new(8);
        c.push(&reading(0., true));
        c.push(&reading(1., false));
        c.push(&Readout {
            torque: f64::NAN,
            ..reading(2., true)
        });
        assert_eq!(c.len(), 1);
        c.push(&reading(3., true));
        assert_eq!(c.len(), 2);
        assert_eq!(c.selected().unwrap().points.len(), 1);
        c.push(&Readout {
            power: f64::INFINITY,
            dyno_hold: true,
            ..reading(4., true)
        });
        c.push(&reading(5., true));
        assert_eq!(c.len(), 3);
        c.begin();
        let id = c.selected().unwrap().id;
        c.push(&Readout {
            rpm: f64::NAN,
            ..reading(6., true)
        });
        assert!(c.selected_is_armed());
        c.push(&reading(7., true));
        assert_eq!(c.selected().unwrap().id, id);
        assert_eq!(c.len(), 4);
    }

    #[test]
    fn bounded_long_capture_preserves_exact_tail_and_browsing_is_read_only() {
        let mut c = Capture::new(4096);
        // 20,000 samples per run, 12 runs: ~one hour at 60 Hz, no physics,
        // sleeping or unbounded loops. Validate exact retention, not just len.
        for run in 0..12 {
            c.push(&reading(0., false));
            for sample in 0..20_000 {
                c.push(&Readout {
                    torque: run as f64,
                    power: sample as f64,
                    ..reading(sample as f64, true)
                });
                if sample == 10_000 && run > 0 {
                    c.navigate(i32::MIN);
                    let viewed = c.selected().unwrap().id;
                    let old = c.selected().unwrap().points.clone();
                    c.push(&Readout {
                        torque: run as f64,
                        power: sample as f64,
                        ..reading(sample as f64, true)
                    });
                    if viewed != c.active.unwrap() {
                        assert_eq!(c.selected().unwrap().points, old);
                    }
                    c.navigate(i32::MAX);
                }
            }
            let selected = c.selected().unwrap();
            assert_eq!(selected.points.len(), 4096);
            assert_eq!(selected.points.front().unwrap().2, 15_904.);
            assert_eq!(selected.points.back().unwrap().2, 19_999.);
            assert_eq!(selected.discarded, 15_904 + u64::from(run > 0));
            assert_eq!(c.len(), (run as usize + 1).min(4));
            assert!(c.runs.iter().all(|r| r.points.len() <= 4096));
        }
        let last = c.selected().unwrap().id;
        c.clear();
        assert_eq!(c.len(), 0);
        c.push(&reading(20_000., true));
        assert!(c.selected().unwrap().id > last);
        assert_eq!(c.selected().unwrap().points.len(), 1);
    }
}

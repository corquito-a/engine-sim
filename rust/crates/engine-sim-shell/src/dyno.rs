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
    pub limiter_stopped: bool,
    /// (value, RPM), retained independently of bounded trace storage.
    pub peak_torque: Option<(f64, f64)>,
    pub peak_power: Option<(f64, f64)>,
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
    stopped: bool,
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
            stopped: false,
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
        !self.stopped && self.engaged && self.active == self.selected && self.active.is_some()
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
            limiter_stopped: false,
            peak_torque: None,
            peak_power: None,
            last_time: None,
        });
        self.active = Some(id);
        self.selected = Some(id);
    }
    pub fn begin(&mut self) {
        self.stopped = false;
        self.allocate(false, None);
        self.armed = true;
    }
    /// Clearing the captures does not affect ignition, dyno or the time history.
    pub fn clear(&mut self) {
        self.stopped = false;
        self.runs.clear();
        self.selected = None;
        self.active = None;
        self.armed = false;
        self.interrupted = false;
    }
    pub fn push(&mut self, r: &Readout) {
        // Freeze before adding the cut sample. Remain latched through limiter
        // cycling, gear changes and switch toggles; only NEW RUN/CLEAR rearms.
        if r.dyno && r.limiter_active && self.active.is_some() {
            if let Some(run) = self.runs.iter_mut().find(|run| Some(run.id) == self.active) {
                run.limiter_stopped = true;
            }
            self.stopped = true;
        }
        if self.stopped {
            self.engaged = r.dyno;
            return;
        }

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
            if run.peak_torque.is_none_or(|p| r.torque > p.0) {
                run.peak_torque = Some((r.torque, r.rpm));
            }
            if run.peak_power.is_none_or(|p| r.power > p.0) {
                run.peak_power = Some((r.power, r.rpm));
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
/// Three display-only passes of 25/50/25 smoothing. Keep RPM, endpoints and reversal/
/// repeated-RPM boundaries exact; never reorder or alter captured measurements.
/// Call on one run only. Hold-mode scatter is deliberately left untouched.
pub(crate) fn smooth_curve(points: &[(f64, f64, f64)], hold: bool) -> Vec<(f64, f64, f64)> {
    let mut result = points.to_vec();
    if hold {
        return result;
    }
    for _ in 0..3 {
        let input = result.clone();
        for (i, w) in input.windows(3).enumerate() {
            let (a, b, c) = (w[0], w[1], w[2]);
            let forward = a.0 < b.0 && b.0 < c.0;
            let reverse = a.0 > b.0 && b.0 > c.0;
            if (forward || reverse)
                && w.iter()
                    .all(|p| p.0.is_finite() && p.1.is_finite() && p.2.is_finite())
            {
                result[i + 1] = (
                    b.0,
                    0.25 * a.1 + 0.5 * b.1 + 0.25 * c.1,
                    0.25 * a.2 + 0.5 * b.2 + 0.25 * c.2,
                );
            }
        }
    }
    result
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
    fn plot_smoothing_preserves_raw_rpm_edges_and_boundaries() {
        let raw = [(1000., 10., 20.), (2000., 14., 28.), (3000., 10., 20.)];
        let plotted = smooth_curve(&raw, false);
        assert_eq!(plotted, vec![raw[0], (2000., 10.5, 21.), raw[2]]);
        assert_eq!(raw[1], (2000., 14., 28.));
        assert_eq!(smooth_curve(&raw, true), raw);
        for rpms in [[1000., 2000., 1500.], [1000., 1000., 2000.]] {
            let boundary = [
                (rpms[0], 10., 20.),
                (rpms[1], 14., 28.),
                (rpms[2], 10., 20.),
            ];
            assert_eq!(smooth_curve(&boundary, false), boundary);
        }
        assert_eq!(smooth_curve(&[], false), vec![]);
        assert_eq!(smooth_curve(&raw[..2], false), raw[..2]);
    }
    #[test]
    fn limiter_freezes_run_and_peaks_until_explicit_new_run() {
        let mut c = Capture::new(2);
        for (time, rpm, torque, power) in [
            (0., 2000., 180., 35.),
            (1., 3000., 160., 50.),
            (2., 4000., 150., 45.),
        ] {
            c.push(&Readout {
                rpm,
                torque,
                power,
                ..reading(time, true)
            });
        }
        assert_eq!(c.selected().unwrap().points.len(), 2);
        assert_eq!(c.selected().unwrap().peak_torque, Some((180., 2000.)));
        assert_eq!(c.selected().unwrap().peak_power, Some((50., 3000.)));
        c.push(&Readout {
            limiter_active: true,
            torque: 999.,
            power: 999.,
            ..reading(3., true)
        });
        assert!(c.selected().unwrap().limiter_stopped);
        assert!(!c.is_capturing_selected());
        for i in 4..8 {
            c.push(&reading(i as f64, i % 2 == 0));
        }
        assert_eq!(c.len(), 1);
        assert_eq!(c.selected().unwrap().peak_power, Some((50., 3000.)));
        c.begin();
        c.push(&reading(8., true));
        assert_eq!(c.len(), 2);
        assert!(c.is_capturing_selected());
        assert!(!c.selected().unwrap().limiter_stopped);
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

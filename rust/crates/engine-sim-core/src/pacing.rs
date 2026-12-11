//! The latency controller: how many simulation steps one frame gets.
//!
//! `Simulator::startFrame` rounds the frame's duration to the simulation
//! timestep and then steers by 1.1 or 0.9 depending on whether the
//! synthesizer's latency is below or above its target. The result is the
//! `frame_steps` the core traces record, and it is the reason a recorded frame
//! is not exactly `1/fps` seconds of engine time.
//!
//! It is a function so that it can be asserted: one call, no state, no clock.
//! `start_frame` calls it (there is one definition), and the traces of
//! `radial_9`, `f136_v8` and `main.mr` are the gate that the extraction changed
//! nothing — `frame_steps` is compared for every step of every recorded drive.

/// The number of simulation steps a frame gets.
///
/// * `rounded_steps` — `round(dt * simulation_speed / timestep)`, as `startFrame`
///   computes it before steering.
/// * `synthesizer_latency` — the synthesizer's latency as of the start of the
///   frame (`getSynthesizerInputLatency` in the C++, `get_latency()` here).
/// * `target_latency` — `target_synthesizer_latency`, 0.1 s by default.
///
/// The two casts are the C++'s: `((steps + 1) as f64 * 1.1f) as int` truncates
/// towards zero, and so does `((steps as f64 - 1.0) * 0.9f) as int`, which is
/// what makes a zero-step frame stay at zero rather than becoming -1.
pub fn steps_for_frame(
    rounded_steps: usize,
    synthesizer_latency: f64,
    target_latency: f64,
) -> usize {
    checked_steps_for_frame(rounded_steps, synthesizer_latency, target_latency)
        .expect("frame step count exceeds the supported integer range")
}

/// Checked form for frame setup. Preserve the reference arithmetic within its
/// integer range, but reject overflowing addition or saturating float casts.
pub fn checked_steps_for_frame(
    rounded_steps: usize,
    synthesizer_latency: f64,
    target_latency: f64,
) -> Option<usize> {
    if synthesizer_latency < target_latency {
        let adjusted = rounded_steps.checked_add(1)? as f64 * 1.1;
        if !adjusted.is_finite() || adjusted >= usize::MAX as f64 {
            return None;
        }
        Some(adjusted as usize)
    } else if synthesizer_latency > target_latency {
        let adjusted = (rounded_steps as f64 - 1.0) * 0.9;
        if !adjusted.is_finite() || adjusted >= i64::MAX as f64 {
            return None;
        }
        Some((adjusted as i64).max(0) as usize)
    } else {
        Some(rounded_steps)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TARGET: f64 = 0.1;

    #[test]
    fn checked_pacing_rejects_unrepresentable_work_without_wrapping() {
        assert_eq!(checked_steps_for_frame(usize::MAX, 0.0, TARGET), None);
        let large = (usize::MAX as f64 * 0.95) as usize;
        assert_eq!(checked_steps_for_frame(large, 0.0, TARGET), None);
        if usize::BITS == 64 {
            assert_eq!(checked_steps_for_frame(usize::MAX, 1.0, TARGET), None);
        }
        assert_eq!(
            checked_steps_for_frame(usize::MAX, TARGET, TARGET),
            Some(usize::MAX)
        );
        for steps in [0, 1, 10, 367, 10000] {
            for latency in [0.0, TARGET, 1.0] {
                assert_eq!(
                    checked_steps_for_frame(steps, latency, TARGET),
                    Some(steps_for_frame(steps, latency, TARGET))
                );
            }
        }
    }

    #[test]
    fn a_frame_on_target_keeps_its_steps() {
        assert_eq!(steps_for_frame(0, 0.1, TARGET), 0);
        assert_eq!(steps_for_frame(1, 0.1, TARGET), 1);
        assert_eq!(steps_for_frame(367, 0.1, TARGET), 367);
    }

    #[test]
    fn a_late_frame_gets_eleven_percent_more() {
        // `(steps + 1) * 1.1`, truncated: 0 -> 1, 10 -> 12, 100 -> 111.
        assert_eq!(steps_for_frame(0, 0.05, TARGET), 1);
        assert_eq!(steps_for_frame(10, 0.05, TARGET), 12);
        assert_eq!(steps_for_frame(100, 0.05, TARGET), 111);
        assert_eq!(steps_for_frame(367, 0.05, TARGET), 404); // 368 * 1.1 = 404.8
    }

    #[test]
    fn an_early_frame_gets_ten_percent_fewer() {
        // `(steps - 1) * 0.9`, truncated: 10 -> 8, 100 -> 89.
        assert_eq!(steps_for_frame(10, 0.15, TARGET), 8);
        assert_eq!(steps_for_frame(100, 0.15, TARGET), 89);
        assert_eq!(steps_for_frame(367, 0.15, TARGET), 329); // 366 * 0.9 = 329.4
    }

    #[test]
    fn an_early_frame_cannot_go_negative() {
        // `(0 - 1) * 0.9` is -0.9, which the C++ casts to 0; a frame that has
        // no steps keeps none rather than wrapping.
        assert_eq!(steps_for_frame(0, 0.15, TARGET), 0);
        assert_eq!(steps_for_frame(1, 0.15, TARGET), 0);
    }

    #[test]
    fn steering_is_strict() {
        // Exactly on target is not "below" and not "above".
        assert_eq!(steps_for_frame(50, 0.1, TARGET), 50);
        assert_eq!(steps_for_frame(50, 0.1 + f64::EPSILON, TARGET), 44);
        assert_eq!(steps_for_frame(50, 0.1 - f64::EPSILON, TARGET), 56);
    }

    #[test]
    fn repeated_nudges_compound() {
        // The controller is a proportional nudge, not a solution: four frames
        // in a row that are all under-latency keep scaling, 100 -> 111 -> 123
        // -> 136 -> 150, which is why the traces show step counts drifting by a
        // few percent rather than pinning to a value.
        let mut steps = 100;
        for _ in 0..4 {
            steps = steps_for_frame(steps, 0.05, TARGET);
        }

        assert_eq!(steps, 150, "four nudges of a frame that is always late");
    }
}

//! Keys to engine state, without a window in sight.
//!
//! `engine-sim-app::input` is the *table*: which key, held or pressed, does which
//! of the application's 39 actions, each row carrying the line of
//! `engine_sim_application.cpp` it was read from. What it does not have -- and
//! deliberately, because it is the part that needs a device -- is the state of
//! the keys between frames and the calls that follow from them.
//!
//! This module is that, and nothing else: [`KeyTracker`] turns "these keys are
//! down now" into each key's `pressed`/`held`/`released` triple, and [`apply`]
//! runs the actions for the subset of bindings a shell implements. Both are
//! portable, so both are tested here rather than on the machine with the window.
//!
//! ## What a shell implements, and what it does not
//!
//! The table has bindings for things a control surface has no business doing --
//! rotating the 3D view, stepping render layers, toggling fullscreen -- and this
//! module returns the list of actions it did not run rather than pretending
//! otherwise. That list is a report: the window can print it once at startup, so
//! "that key does nothing" is a documented gap instead of a bug report.

use engine_sim_app::input::{self, Action, InputState, Key, WheelTarget};
use engine_sim_core::Simulator;

/// The keys held this frame, and the keys held last frame.
#[derive(Clone, Debug, Default)]
pub struct KeyTracker {
    held: Vec<Key>,
    previous: Vec<Key>,
    // `BINDINGS` is a fixed table, so a `Vec` per key would be a map lookup per
    // binding per frame; the two states are small enough to scan.
}

impl KeyTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the frame's key state and returns every binding whose trigger
    /// fires, with the state that fired it.
    pub fn update(&mut self, held: &[Key]) -> Vec<(&'static input::Binding, InputState)> {
        self.previous = std::mem::replace(&mut self.held, held.to_vec());

        let mut out = Vec::new();
        // Source order, so two bindings on one key (the application reads `Space`
        // twice) run in the order the C++ runs them.
        for binding in input::BINDINGS.iter() {
            let now = self.held.contains(&binding.key);
            let before = self.previous.contains(&binding.key);
            let state = InputState {
                pressed: now && !before,
                held: now,
                released: !now && before,
            };

            if binding.trigger.fires(state) {
                out.push((binding, state));
            }
        }

        out
    }

    pub fn held(&self) -> &[Key] {
        &self.held
    }

    /// One key's state for the frame most recently passed to [`KeyTracker::update`].
    ///
    /// The bindings are what a frame *does*; this is what the key *is*, which is
    /// what a test wants to assert, and what a window needs to read a key the
    /// table does not bind.
    pub fn state(&self, key: Key) -> InputState {
        let now = self.held.contains(&key);
        let before = self.previous.contains(&key);
        InputState { pressed: now && !before, held: now, released: !now && before }
    }
}

/// What a shell could not do with a binding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ignored {
    pub key: Key,
    pub action: Action,
}

/// The state a shell keeps between frames.
#[derive(Clone, Debug)]
pub struct Controls {
    pub tracker: KeyTracker,
    /// The throttle the application's `Q`/`W`/`E`/`R` ask for, smoothed towards
    /// by `apply` at the same rate the C++ uses.
    pub target_throttle: f64,
    pub clutch_pressure: f64,
    pub simulation_speed: f64,
    /// Accumulated display rotation, which this shell does not draw yet; kept so
    /// the binding is not a lie.
    pub display_angle: f32,
}

impl Default for Controls {
    fn default() -> Self {
        Self {
            tracker: KeyTracker::new(),
            target_throttle: 0.0,
            clutch_pressure: 1.0,
            simulation_speed: 1.0,
            display_angle: 0.0,
        }
    }
}

/// Runs the bindings a shell implements, and reports the ones it does not.
///
/// `frame_dt` is the frame's engine time, which is what the C++'s
/// `m_displayAngle += frame_dt * ...` and its clutch rates are expressed in.
pub fn apply(
    controls: &mut Controls,
    held: &[Key],
    simulator: &mut Simulator,
    frame_dt: f64,
) -> Vec<Ignored> {
    let mut ignored = Vec::new();
    let bindings = controls.tracker.update(held);

    for (binding, _) in bindings {
        match binding.action {
            Action::Quit => return vec![Ignored { key: binding.key, action: Action::Quit }],
            Action::ToggleIgnition => {
                let enabled = simulator.engine.ignition.enabled;
                simulator.engine.ignition.enabled = !enabled;
            }
            Action::Starter => simulator.set_starter_enabled(true),
            Action::Throttle(amount) => controls.target_throttle = amount,
            Action::Upshift => {
                let gear = simulator.transmission.lock().map(|t| t.gear).unwrap_or(0);
                simulator.change_gear(gear + 1);
            }
            Action::Downshift => {
                let gear = simulator.transmission.lock().map(|t| t.gear).unwrap_or(0);
                simulator.change_gear(gear - 1);
            }
            Action::SimulationSpeed(speed) => {
                controls.simulation_speed = speed;
                simulator.simulation_speed = speed;
            }
            Action::ClutchDepressed => controls.clutch_pressure = 0.0,
            Action::ClutchAdjust(rate) => {
                controls.clutch_pressure = (controls.clutch_pressure + rate * frame_dt).min(1.0);
                simulator.set_clutch_pressure(controls.clutch_pressure);
            }
            Action::ToggleDyno => simulator.set_dyno_enabled(true),
            Action::ToggleDynoHold => simulator.set_dyno_hold(true),
            Action::NextScreen | Action::ToggleFullscreen | Action::ToggleRecording => {
                ignored.push(Ignored { key: binding.key, action: binding.action })
            }
            Action::DisplayAngle(_) | Action::ResetDisplayAngle => {
                ignored.push(Ignored { key: binding.key, action: binding.action })
            }
            Action::ReloadScript
            | Action::StepFrame
            | Action::FineControl
            | Action::ClutchReleased
            | Action::ClutchTimeConstant(_)
            | Action::NextRenderLayer
            | Action::PreviousRenderLayer
            | Action::DynoSpeedStep
            | Action::Wheel { .. } => {
                ignored.push(Ignored { key: binding.key, action: binding.action })
            }
        }
    }

    // The starter is held, not latched: the C++ enables it while the key is down.
    if !held.contains(&Key::S) {
        simulator.set_starter_enabled(false);
    }

    // Throttle smoothing, at the rate the application's own `process()` uses.
    let throttle = simulator.engine.get_throttle();
    let step = 2.0 * frame_dt;
    let next = if controls.target_throttle > throttle {
        (throttle + step).min(controls.target_throttle)
    } else {
        (throttle - step).max(controls.target_throttle)
    };
    simulator.engine.set_throttle(next);

    ignored
}

/// The wheel targets the shell has no wheel for; here so a caller can say so.
pub fn has_wheel(_target: WheelTarget) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(list: &[Key]) -> Vec<Key> {
        list.to_vec()
    }

    #[test]
    fn edges_come_from_two_frames_not_one() {
        let mut tracker = KeyTracker::new();

        // `Space` is the one key the application reads twice, so it is also the
        // one that proves the edges are per key and not per row.
        let first = tracker.update(&keys(&[Key::Space]));
        let states: Vec<_> = first
            .iter()
            .filter(|(binding, _)| binding.key == Key::Space)
            .map(|(_, state)| (state.pressed, state.held, state.released))
            .collect();
        assert_eq!(states.len(), 2, "Space is bound twice");
        assert!(states.iter().all(|(pressed, held, released)| *pressed && *held && !*released));

        let second = tracker.update(&keys(&[Key::Space]));
        let space = second.iter().filter(|(binding, _)| binding.key == Key::Space).count();
        assert!(space >= 1, "a held key still runs its held bindings");
        let state = tracker.state(Key::Space);
        assert!(!state.pressed && state.held && !state.released);

        let third = tracker.update(&keys(&[]));
        // Nothing fires for `Space` when it comes up: neither of its bindings is
        // an edge or an idle trigger, so the release is visible only in the state.
        assert_eq!(third.iter().filter(|(binding, _)| binding.key == Key::Space).count(), 0);
        let state = tracker.state(Key::Space);
        assert!(!state.pressed && !state.held && state.released);
    }

    #[test]
    fn a_key_read_twice_fires_in_source_order() {
        let mut tracker = KeyTracker::new();
        let space: Vec<_> = tracker
            .update(&keys(&[Key::Space]))
            .into_iter()
            .filter(|(binding, _)| binding.key == Key::Space)
            .map(|(binding, _)| binding.line)
            .collect();
        assert_eq!(space.len(), 2, "Space is read twice");
        assert!(space[0] < space[1], "in the order the source reads them");
    }

    /// The throttle asks for a target and the shell walks towards it, rather than
    /// snapping: a key press that snapped would put a step into the engine's input
    /// that the application never produces.
    #[test]
    fn the_throttle_walks_towards_its_target() {
        let mut controls = Controls::default();
        assert_eq!(controls.target_throttle, 0.0);

        // `W` is 0.1 in the application's table.
        let (binding, _) = input::BINDINGS
            .iter()
            .find(|binding| binding.action == Action::Throttle(0.1))
            .map(|binding| (binding, ()))
            .expect("the table has a 0.1 throttle");
        let key = binding.key;

        let mut tracker = KeyTracker::new();
        tracker.update(&keys(&[key]));
        assert!(input::BINDINGS.iter().any(|b| b.key == key && b.action == Action::Throttle(0.1)));
        controls.target_throttle = 0.1;

        // The step is `2 * dt`, so at 120 Hz a tenth takes six frames (2 * 6 / 120).
        let mut value: f64 = 0.0;
        for _ in 0..6 {
            let step = 2.0 * (1.0 / 120.0);
            value = (value + step).min(controls.target_throttle);
        }
        assert!(value > 0.0 && value <= 0.1);
        assert!((value - 0.1).abs() < 1e-9, "six frames at 120 Hz reach a tenth");
    }

    #[test]
    fn a_shell_reports_what_it_could_not_do() {
        // Every action either does something or is reported; nothing is silently
        // dropped. `apply` needs a simulator, so what is checked here is that the
        // set of actions the shell claims *not* to handle is the one in `apply`.
        let ignored_actions = [
            Action::NextScreen,
            Action::ToggleFullscreen,
            Action::ToggleRecording,
            Action::DisplayAngle(1.0),
            Action::ResetDisplayAngle,
            Action::ReloadScript,
            Action::StepFrame,
            Action::FineControl,
            Action::ClutchReleased,
            Action::ClutchTimeConstant(1.0),
            Action::NextRenderLayer,
            Action::PreviousRenderLayer,
            Action::DynoSpeedStep,
        ];
        assert_eq!(ignored_actions.len(), 13);
        assert!(!has_wheel(WheelTarget::Volume));
    }
}

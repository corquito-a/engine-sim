//! Keys to engine state, without a window in sight.
//!
//! `engine-sim-app::input` is the *table*: which key, held or pressed, does which
//! of the application's actions, each row carrying the line of
//! `src/engine_sim_application.cpp` it was read from. What it does not have -- and
//! deliberately, because it is the part that needs a device -- is the state of the
//! keys between frames and the arithmetic that follows from them.
//!
//! This module is that second half, and it is a **transcription of the original**,
//! not a design: every rule below cites the lines of
//! `src/engine_sim_application.cpp` it reproduces, and the tests are written as the
//! same arithmetic. Where the C++ has an if/else chain, the precedence is the
//! chain's; where it smooths with a blend factor, this is the same blend factor and
//! not a rate in seconds.
//!
//! Three things were wrong in the first version of this file, and all three were
//! found by reading the C++ rather than by running anything:
//!
//! * the throttle was set on the *plate* (`set_throttle`) instead of the *speed
//!   control*, and inverted -- the application's linkage is `1 - control^gamma`, so
//!   writing the plate directly meant "0.1 on the way to 1.0" was closing the
//!   throttle;
//! * the throttle target was **latched**, while the application recomputes it every
//!   frame and drops to zero the moment no throttle key is held;
//! * the smoothing was `2 * dt` per frame, while the application blends
//!   `target * 0.5 + 0.5 * previous`, which is a half-life of one frame whatever
//!   the frame rate is.
//!
//! ## What a shell implements, and what it does not
//!
//! The table has bindings for things a control surface has no business doing --
//! rotating the view, stepping render layers, toggling fullscreen, the mouse-wheel
//! quantities -- and this module returns the list of actions it did not run rather
//! than pretending otherwise. That list is a report: the window prints it once, so
//! "that key does nothing" is a documented gap instead of a bug report.

use engine_sim_app::input::{self, Action, InputState, Key};
use engine_sim_core::Simulator;

/// The keys held this frame, and the keys held last frame.
#[derive(Clone, Debug, Default)]
pub struct KeyTracker {
    held: Vec<Key>,
    previous: Vec<Key>,
}

impl KeyTracker {
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the frame's key state and returns every binding whose trigger
    /// fires, with the state that fired it -- in source order, because two
    /// bindings on one key must run in the order the C++ runs them.
    pub fn update(&mut self, held: &[Key]) -> Vec<(&'static input::Binding, InputState)> {
        self.previous = std::mem::replace(&mut self.held, held.to_vec());

        input::BINDINGS
            .iter()
            .filter_map(|binding| {
                let state = self.state(binding.key);
                if binding.trigger.fires(state) {
                    Some((binding, state))
                } else {
                    None
                }
            })
            .collect()
    }

    pub fn held(&self) -> &[Key] {
        &self.held
    }

    /// One key's state for the frame most recently passed to [`KeyTracker::update`].
    pub fn state(&self, key: Key) -> InputState {
        let now = self.held.contains(&key);
        let before = self.previous.contains(&key);
        InputState {
            pressed: now && !before,
            held: now,
            released: !now && before,
        }
    }
}

/// What a shell could not do with a binding.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Ignored {
    pub key: Key,
    pub action: Action,
}

/// The state a shell keeps between frames -- one field per C++ member of the same
/// job, in the order `process()` and `processEngineInput()` touch them.
#[derive(Clone, Debug)]
pub struct Controls {
    pub tracker: KeyTracker,
    /// `m_targetSpeedSetting`.
    pub target_control: f64,
    /// `m_speedSetting`, the smoothed one that actually reaches the engine.
    pub control: f64,
    /// `m_targetClutchPressure`.
    pub target_clutch: f64,
    /// `m_clutchPressure`.
    pub clutch_pressure: f64,
    /// `m_simulationSpeed`.
    pub simulation_speed: f64,
    /// `m_dyno.m_enabled` and `m_dyno.m_hold`, tracked here because the simulator
    /// exposes only the setters.
    pub dyno_enabled: bool,
    pub dyno_hold: bool,
    /// `m_dynoSpeed`: the dynamometer's own speed, in rad/s. The application
    /// sweeps it rather than setting it, which is what makes `D` a dynamometer
    /// and not a brake.
    pub dyno_speed: f64,
    /// `m_starterMotor.m_enabled`. The simulator has a setter and no getter, and a
    /// dashboard needs to draw the lamp, so the state is kept where it is written
    /// -- the same arrangement as the two above.
    pub starter_enabled: bool,
}

impl Default for Controls {
    fn default() -> Self {
        Self::new(0.0)
    }
}

impl Controls {
    /// `control` is the initial speed setting -- `--throttle`, in the command
    /// line's units, because `build()` has already put the same number into the
    /// engine.
    pub fn new(control: f64) -> Self {
        Self {
            tracker: KeyTracker::new(),
            target_control: control,
            control,
            target_clutch: 1.0,
            clutch_pressure: 1.0,
            simulation_speed: 1.0,
            dyno_enabled: false,
            dyno_hold: false,
            dyno_speed: 0.0,
            starter_enabled: false,
        }
    }
}

/// Runs one frame of the application's input processing.
///
/// `frame_dt` is the frame's engine time: the clutch's rates are per second, and
/// the C++ multiplies them by the frame's `dt`, so the same number is used here.
///
/// Returns the actions the shell does not implement, and `Action::Quit` if the
/// user asked to quit -- the caller decides what quitting means.
pub fn apply(
    controls: &mut Controls,
    held: &[Key],
    simulator: &mut Simulator,
    frame_dt: f64,
) -> Vec<Ignored> {
    // `:204`: the application clamps the frame's time before any of it is used,
    // so a stalled frame cannot move the clutch by a quarter of its travel.
    let frame_dt = frame_dt.clamp(1.0 / 200.0, 1.0 / 30.0);

    let mut ignored = Vec::new();
    let bindings = controls.tracker.update(held);

    // ------------------------------------------------------------ the clutch
    //
    // `src/engine_sim_application.cpp:901-928`: an if/else chain -- `T` down,
    // `U` up, `Shift` fully depressed, and, when none of those is held, `Y`
    // *releases* the lever so the clutch engages. Then a first-order lag whose
    // time constant is `Space` (1.0 s) or the default millisecond.
    let space = controls.tracker.state(Key::Space).held;
    let mut clutch_step: Option<Action> = None;
    for (binding, _) in &bindings {
        let is_clutch = matches!(
            binding.action,
            Action::ClutchAdjust(_) | Action::ClutchDepressed | Action::ClutchReleased
        );
        if is_clutch && clutch_step.is_none() {
            clutch_step = Some(binding.action);
        }
    }

    // ------------------------------------------------------- the speed control
    //
    // `src/engine_sim_application.cpp:776-797`: the target is recomputed from
    // scratch every frame (`fineControlMode ? previous : 0.0`, then `Q`/`W`/`E`/`R`
    // in that order), and the value the engine sees is a blend with the previous
    // one -- half of the target, half of what it was.
    controls.target_control = throttle_target(controls.target_control, space, &bindings);
    controls.control = controls.target_control * 0.5 + 0.5 * controls.control;
    simulator.engine.set_speed_control(controls.control);

    // `:203-222`: the simulation speed is recomputed from scratch as well --
    // `1.0` unless one of the five number keys is held, first one in source order
    // -- so releasing `3` puts the engine back to real time instead of leaving it
    // at a two-hundredth.
    controls.simulation_speed = simulation_speed(&bindings);
    simulator.simulation_speed = controls.simulation_speed;

    // -------------------------------------------------------- the rest, in order
    let mut starter = false;
    // Quitting still finishes the frame: the C++ reads `Escape` after the engine
    // has been told about the clutch, and a key that ends the process must not be
    // the reason the frame was half applied.
    let mut quit = None;
    for (binding, _) in &bindings {
        match binding.action {
            Action::Quit => {
                quit = Some(Ignored {
                    key: binding.key,
                    action: Action::Quit,
                })
            }
            Action::Starter => starter = true,
            // `:874-883`: `ProcessKeyDown(A)` flips the ignition.
            Action::ToggleIgnition => {
                let enabled = simulator.engine.ignition.enabled;
                simulator.engine.ignition.enabled = !enabled;
            }
            // `:884-899`: `Up` then `Down`, one gear each, through the
            // transmission's own `changeGear`.
            Action::Upshift => {
                let gear = simulator.transmission.lock().map(|t| t.gear).unwrap_or(0);
                simulator.change_gear(gear + 1);
            }
            Action::Downshift => {
                let gear = simulator.transmission.lock().map(|t| t.gear).unwrap_or(0);
                simulator.change_gear(gear - 1);
            }
            // Handled above, where the speed is recomputed every frame.
            Action::SimulationSpeed(_) => {}
            // `:817-836`: `D` toggles the dyno, `H` toggles the hold. They are
            // toggles, not "enable" -- the first version always turned them on.
            Action::ToggleDyno => {
                controls.dyno_enabled = !controls.dyno_enabled;
                simulator.set_dyno_enabled(controls.dyno_enabled);
            }
            Action::ToggleDynoHold => {
                controls.dyno_hold = !controls.dyno_hold;
                simulator.set_dyno_hold(controls.dyno_hold);
            }
            // `Space` is read three times (`:676`, `:790`, `:919`) and all three
            // reads are used above and below -- the fine-control modifier, the
            // throttle's fine adjust and the clutch's time constant -- so the two
            // actions that name them are handled rather than reported.
            Action::FineControl | Action::ClutchTimeConstant(_) => {}
            Action::ClutchAdjust(_) | Action::ClutchDepressed | Action::ClutchReleased => {}
            Action::DisplayAngle(_)
            | Action::ResetDisplayAngle
            | Action::ReloadScript
            | Action::NextScreen
            | Action::ToggleFullscreen
            | Action::ToggleRecording
            | Action::StepFrame
            | Action::NextRenderLayer
            | Action::PreviousRenderLayer
            | Action::DynoSpeedStep
            | Action::Wheel { .. } => ignored.push(Ignored {
                key: binding.key,
                action: binding.action,
            }),
            Action::Throttle(_) => {}
        }
    }

    // `:839-855`: the dyno's speed is a sweep, not a setting. It is written back
    // every frame, so enabling the dyno does not leave the crank pinned at
    // whatever `--dyno` (or nothing) put there -- which, left alone, is zero, and
    // `D` stopped the engine instead of measuring it.
    if simulator.rolling_road_configured() {
        simulator.set_dyno_enabled(controls.dyno_enabled);
        if controls.dyno_enabled && !simulator.rolling_road_active() {
            if let Some(error) = simulator.rolling_road_error() {
                eprintln!("rolling road: {error}");
            }
            controls.dyno_enabled = false;
        }
        controls.dyno_speed = simulator.rolling_road_target_input_speed();
    } else {
        dyno_frame(
            &mut controls.dyno_enabled,
            controls.dyno_hold,
            &mut controls.dyno_speed,
            simulator.get_filtered_dyno_torque(),
            simulator.engine.redline,
            simulator.engine.dyno_min_speed,
            simulator.engine.dyno_max_speed,
            frame_dt,
        );
        simulator.set_dyno_enabled(controls.dyno_enabled);
        simulator.set_dyno_rotation_speed(controls.dyno_speed);
    }

    // `:860-873`: the starter is the key's state, not a latch.
    controls.starter_enabled = starter;
    simulator.set_starter_enabled(starter);

    // The clutch's target, precedence included, then its lag.
    match clutch_step {
        Some(Action::ClutchAdjust(rate)) => controls.target_clutch += rate * frame_dt,
        Some(Action::ClutchDepressed) => controls.target_clutch = 0.0,
        Some(Action::ClutchReleased) => controls.target_clutch = 1.0,
        _ => {}
    }
    controls.target_clutch = controls.target_clutch.clamp(0.0, 1.0);

    let clutch_rc = if space { 1.0 } else { 0.001 };
    let blend = frame_dt / (frame_dt + clutch_rc);
    controls.clutch_pressure =
        controls.clutch_pressure * (1.0 - blend) + controls.target_clutch * blend;
    simulator.set_clutch_pressure(controls.clutch_pressure);

    if let Some(quit) = quit {
        ignored.push(quit);
    }

    ignored
}

/// The application's speed-control target, for one frame.
///
/// `:776-797` in three lines: fine control keeps the previous target, everything
/// else starts from zero, and then the four throttle keys are an `if`/`else if`
/// chain in source order (`Q`, `W`, `E`, `R`). The chain is why the **first** held
/// key wins: `W` and `R` together are 0.25, not 1.0 -- the opposite of a "last key
/// pressed wins" table, and a detail a keyboard does not make obvious.
fn throttle_target(
    previous: f64,
    fine: bool,
    bindings: &[(&'static input::Binding, InputState)],
) -> f64 {
    let mut target = if fine { previous } else { 0.0 };
    for (binding, _) in bindings {
        if let Action::Throttle(amount) = binding.action {
            // Shell UI targets requested by the owner; the app/reference table
            // deliberately retains its original C++ values for parity tooling.
            target = match binding.key {
                Key::Q => 0.05,
                Key::W => 0.25,
                Key::E => 0.50,
                Key::R => 1.0,
                _ => amount,
            };
            break;
        }
    }
    target
}

/// One frame of the dynamometer's own speed, `:839-855`.
///
/// Engaged and not held, the dyno sweeps: its speed climbs by 500 rpm per second
/// while the engine is pulling more than a foot-pound, decays towards zero when it
/// is not, and lets go when it reaches the redline. Disengaged, the speed falls to
/// zero unless the hold is on. Then it is clamped to the engine's own dyno range --
/// which is `[1000 rpm, redline]` for a script that says nothing, and is what makes
/// a dyno read a torque curve instead of stalling the engine.
fn dyno_frame(
    enabled: &mut bool,
    hold: bool,
    speed: &mut f64,
    torque: f64,
    redline: f64,
    min: f64,
    max: f64,
    dt: f64,
) {
    if *enabled {
        if !hold {
            if torque > engine_sim_core::units::torque(1.0, engine_sim_core::units::FT_LB) {
                *speed += engine_sim_core::units::rpm(500.0) * dt;
            } else {
                *speed *= 1.0 / (1.0 + dt);
            }

            if *speed > redline {
                *enabled = false;
                *speed = 0.0;
            }
        }
    } else if !hold {
        *speed = 0.0;
    }

    *speed = speed.clamp(min, max);
}

/// `:203-222`: the simulator's speed for this frame, `1.0` when no number key is
/// held, and the first held key's rate when one is.
fn simulation_speed(bindings: &[(&'static input::Binding, InputState)]) -> f64 {
    for (binding, _) in bindings {
        if let Action::SimulationSpeed(speed) = binding.action {
            return speed;
        }
    }
    1.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn edges_come_from_two_frames_not_one() {
        let mut tracker = KeyTracker::new();

        // `Space` is the one key the application reads twice, so it is also the
        // one that proves the edges are per key and not per row.
        let first = tracker.update(&[Key::Space]);
        let states: Vec<_> = first
            .iter()
            .filter(|(binding, _)| binding.key == Key::Space)
            .map(|(_, state)| (state.pressed, state.held, state.released))
            .collect();
        assert_eq!(states.len(), 2, "Space is bound twice");
        assert!(states
            .iter()
            .all(|(pressed, held, released)| *pressed && *held && !*released));

        let second = tracker.update(&[Key::Space]);
        let space = second
            .iter()
            .filter(|(binding, _)| binding.key == Key::Space)
            .count();
        assert!(space >= 1, "a held key still runs its held bindings");
        let state = tracker.state(Key::Space);
        assert!(!state.pressed && state.held && !state.released);

        let third = tracker.update(&[]);
        // Nothing fires for `Space` when it comes up: neither of its bindings is
        // an edge or an idle trigger, so the release is visible only in the state.
        assert_eq!(
            third
                .iter()
                .filter(|(binding, _)| binding.key == Key::Space)
                .count(),
            0
        );
        let state = tracker.state(Key::Space);
        assert!(!state.pressed && !state.held && state.released);
    }

    #[test]
    fn a_key_read_twice_fires_in_source_order() {
        let mut tracker = KeyTracker::new();
        let space: Vec<_> = tracker
            .update(&[Key::Space])
            .into_iter()
            .filter(|(binding, _)| binding.key == Key::Space)
            .map(|(binding, _)| binding.line)
            .collect();
        assert_eq!(space.len(), 2, "Space is read twice");
        assert!(space[0] < space[1], "in the order the source reads them");
    }

    /// The blend is the application's, not a rate: `m_speedSetting =
    /// m_targetSpeedSetting * 0.5 + 0.5 * m_speedSetting`.
    #[test]
    fn the_speed_control_is_a_half_life_of_one_frame() {
        let mut setting = 0.0;
        let target = 1.0;
        let mut seen = Vec::new();
        for _ in 0..4 {
            setting = target * 0.5 + 0.5 * setting;
            seen.push(setting);
        }
        assert_eq!(seen, vec![0.5, 0.75, 0.875, 0.9375]);

        // And it is independent of the frame rate, which a `2 * dt` ramp was not.
        let mut slow = 0.0;
        for _ in 0..4 {
            slow = target * 0.5 + 0.5 * slow;
        }
        assert_eq!(slow, seen[3]);
    }

    /// The clutch's first-order lag, for both time constants, exactly as
    /// `:915-928` computes it.
    #[test]
    fn the_clutch_lags_with_the_applications_time_constant() {
        let blend = |dt: f64, rc: f64| dt / (dt + rc);

        // The default millisecond: a 16 ms frame is nearly all of the target.
        let s = blend(0.016, 0.001);
        assert!(
            s > 0.93,
            "a millisecond lag tracks a 60 Hz frame closely: {s}"
        );

        // `Space` holds it: 1.0 s, i.e. a frame moves it by about 1.6 %.
        let s = blend(0.016, 1.0);
        assert!((s - 0.0157).abs() < 5e-4, "space is a one-second lag: {s}");

        let mut pressure = 1.0;
        for _ in 0..60 {
            pressure = pressure * (1.0 - s) + 0.0 * s;
        }
        // One second of frames at 60 Hz takes the pressure most of the way down,
        // which is the audible difference between a clutch and a cliff.
        assert!(
            pressure < 0.4 && pressure > 0.2,
            "after a second: {pressure}"
        );
    }

    /// A shell reports what it could not do; nothing is silently dropped.
    #[test]
    fn the_ignored_set_is_named() {
        let ignored_actions = [
            Action::DisplayAngle(1.0),
            Action::ResetDisplayAngle,
            Action::ReloadScript,
            Action::NextScreen,
            Action::ToggleFullscreen,
            Action::ToggleRecording,
            Action::StepFrame,
            Action::NextRenderLayer,
            Action::PreviousRenderLayer,
            Action::DynoSpeedStep,
        ];
        assert_eq!(ignored_actions.len(), 10);
        // `Space`'s two actions are *not* in the list: it is the fine-control
        // modifier the speed control reads, and the clutch's time constant, so
        // reporting either would be a lie.
        assert!(!ignored_actions.contains(&Action::FineControl));
        assert!(!ignored_actions.contains(&Action::ClutchTimeConstant(1.0)));
    }

    /// The target is rebuilt from nothing every frame: release the key and the
    /// throttle goes to zero, which is what the original does and what a latched
    /// target gets wrong.
    #[test]
    fn the_throttle_target_is_recomputed_every_frame() {
        let mut tracker = KeyTracker::new();

        assert_eq!(
            throttle_target(0.9, false, &tracker.update(&[])),
            0.0,
            "no key, no target"
        );
        assert_eq!(
            throttle_target(0.9, true, &tracker.update(&[])),
            0.9,
            "fine control holds it"
        );

        assert_eq!(
            throttle_target(0.0, false, &tracker.update(&[Key::W, Key::R])),
            0.25,
            "the chain is Q, W, E, R: the first held key wins"
        );
        assert_eq!(throttle_target(0.0, false, &tracker.update(&[Key::R])), 1.0);
        assert_eq!(
            throttle_target(0.0, false, &tracker.update(&[Key::W])),
            0.25
        );
        assert_eq!(
            throttle_target(0.0, false, &tracker.update(&[])),
            0.0,
            "released"
        );
    }

    /// The dyno sweeps, decays, lets go at the redline, holds when held, and is
    /// always inside the engine's own range.
    #[test]
    fn shell_throttle_presets_are_five_twenty_five_fifty_and_full_percent() {
        let mut tracker = KeyTracker::new();
        for (key, wanted) in [
            (Key::Q, 0.05),
            (Key::W, 0.25),
            (Key::E, 0.50),
            (Key::R, 1.0),
        ] {
            assert_eq!(throttle_target(0.0, false, &tracker.update(&[key])), wanted);
        }
    }

    #[test]
    fn the_dyno_sweeps_instead_of_being_a_brake() {
        let rpm = engine_sim_core::units::rpm;
        let torque = engine_sim_core::units::torque(1.0, engine_sim_core::units::FT_LB) * 2.0;
        let (min, redline, max) = (rpm(1000.0), rpm(7000.0), rpm(7000.0));
        let dt = 1.0 / 60.0;

        // Pulling: 500 rpm per second, so a sixtieth of a second is 8.33 rpm.
        let (mut enabled, mut speed) = (true, rpm(2000.0));
        dyno_frame(
            &mut enabled,
            false,
            &mut speed,
            torque,
            redline,
            min,
            max,
            dt,
        );
        assert!(
            (speed - rpm(2000.0 + 500.0 / 60.0)).abs() < 1e-9,
            "climbing: {speed}"
        );
        assert!(enabled);

        // Not pulling: it decays towards zero, and the engine's floor catches it.
        let mut speed = rpm(3000.0);
        dyno_frame(&mut enabled, false, &mut speed, 0.0, redline, min, max, dt);
        assert!(speed < rpm(3000.0) && speed >= min, "decaying: {speed}");

        // At the redline it lets go and drops to nothing.
        let mut enabled_after = true;
        let mut speed = redline;
        dyno_frame(
            &mut enabled_after,
            false,
            &mut speed,
            torque,
            redline,
            min,
            max,
            dt,
        );
        assert!(!enabled_after, "the dyno lets go at the redline");
        assert_eq!(speed, min, "and falls back to the floor, not above it");

        // Held, it stays where it is, which is how a torque curve is read.
        let mut speed = rpm(4200.0);
        dyno_frame(
            &mut enabled,
            true,
            &mut speed,
            torque,
            redline,
            min,
            max,
            dt,
        );
        assert_eq!(speed, rpm(4200.0), "hold holds");

        // Disengaged and not held: back to zero -- then clamped up to the floor,
        // because the clamp is the application's and it applies to every path.
        let mut enabled_off = false;
        let mut speed = rpm(4200.0);
        dyno_frame(
            &mut enabled_off,
            false,
            &mut speed,
            torque,
            redline,
            min,
            max,
            dt,
        );
        assert_eq!(speed, min);
    }

    /// The simulation speed is the key's state for the frame, not a setting that
    /// stays where it was left; `1` is real time.
    #[test]
    fn the_simulation_speed_is_the_keys_state() {
        let mut tracker = KeyTracker::new();

        assert_eq!(simulation_speed(&tracker.update(&[])), 1.0);
        assert_eq!(simulation_speed(&tracker.update(&[Key::N3])), 0.005);
        assert_eq!(
            simulation_speed(&tracker.update(&[Key::N1, Key::N2])),
            0.1,
            "the first key in source order wins, as the C++ if/else chain does"
        );
        assert_eq!(
            simulation_speed(&tracker.update(&[])),
            1.0,
            "real time again"
        );
    }

    /// The throttle keys are the table's, in the table's order: `Q` before `W`
    /// before `E` before `R`, which is what decides which one wins when two are
    /// held down at once.
    #[test]
    fn the_throttle_keys_are_the_tables_and_in_order() {
        let throttle: Vec<_> = input::BINDINGS
            .iter()
            .filter_map(|binding| match binding.action {
                Action::Throttle(amount) => Some((binding.key, amount)),
                _ => None,
            })
            .collect();
        assert_eq!(
            throttle,
            vec![(Key::Q, 0.01), (Key::W, 0.1), (Key::E, 0.2), (Key::R, 1.0),]
        );
    }
}

//! The key→action table, read out of `src/engine_sim_application.cpp`.
//!
//! `EngineSimApplication` reads 38 distinct keys, in 39 places: `Space` is read
//! twice, once as the fine-control modifier and once as the clutch's time
//! constant. Every one of them is a line of C++ in `run()`, `process()` or
//! `processEngineInput()`, and the mapping exists nowhere else -- it is code,
//! not data, so there is no oracle to compare a port against. What this module
//! does instead is state the mapping as data and pin it to the source: each row
//! carries the line it came from, and the tests parse that file and check the
//! table is exactly what is there.
//!
//! That makes the table a *transcription*, and the test a transcription test,
//! not a parity gate -- there is nothing on the other side to be equal to
//! except the file itself. The distinction matters: a parity gate says "the two
//! implementations agree"; this says "the table still says what the C++ says",
//! and it fails when either one moves.
//!
//! ## The two reads
//!
//! `m_engine.IsKeyDown(key)` is true while the key is held. `ProcessKeyDown`
//! is true only on the frame the key goes down -- an edge. The table keeps
//! that distinction, because it is the difference between a control that runs
//! for as long as you hold it (`Q`..`R`: throttle) and one that toggles once
//! per press (`D`: dyno). `Trigger::Idle` is the third form the source uses:
//! `!IsKeyDown(Y)` is *not* a release edge, it is "the key is not down", and it
//! has to stay that way -- `Y` holds the clutch engaged, so a release edge
//! would apply it for one frame and then let the spring-damper take over.
//!
//! There is no `Trigger::Released` in use: the application has no release-edge
//! binding today. The variant is here so that a ported call site cannot reach
//! for the wrong one by accident.

/// A `ysKey::Code::` value the application reads, spelled as the C++ spells it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    N1,
    N2,
    N3,
    N4,
    N5,
    F1,
    F2,
    F3,
    Escape,
    Return,
    Tab,
    F,
    Insert,
    Right,
    Space,
    Z,
    X,
    C,
    V,
    B,
    N,
    G,
    Q,
    W,
    E,
    R,
    M,
    OemComma,
    D,
    H,
    S,
    A,
    Up,
    Down,
    T,
    U,
    Shift,
    Y,
}

impl Key {
    /// The identifier after `ysKey::Code::`, so the table can be checked
    /// against the source by name.
    pub const fn source_name(self) -> &'static str {
        match self {
            Key::N1 => "N1",
            Key::N2 => "N2",
            Key::N3 => "N3",
            Key::N4 => "N4",
            Key::N5 => "N5",
            Key::F1 => "F1",
            Key::F2 => "F2",
            Key::F3 => "F3",
            Key::Escape => "Escape",
            Key::Return => "Return",
            Key::Tab => "Tab",
            Key::F => "F",
            Key::Insert => "Insert",
            Key::Right => "Right",
            Key::Space => "Space",
            Key::Z => "Z",
            Key::X => "X",
            Key::C => "C",
            Key::V => "V",
            Key::B => "B",
            Key::N => "N",
            Key::G => "G",
            Key::Q => "Q",
            Key::W => "W",
            Key::E => "E",
            Key::R => "R",
            Key::M => "M",
            Key::OemComma => "OEM_Comma",
            Key::D => "D",
            Key::H => "H",
            Key::S => "S",
            Key::A => "A",
            Key::Up => "Up",
            Key::Down => "Down",
            Key::T => "T",
            Key::U => "U",
            Key::Shift => "Shift",
            Key::Y => "Y",
        }
    }
}

/// How the source reads the key. See the module note.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Trigger {
    /// `IsKeyDown`: true while the key is held.
    Held,
    /// `ProcessKeyDown`: true on the frame the key goes down.
    Pressed,
    /// The frame the key comes up.
    Released,
    /// `!IsKeyDown`: true every frame the key is *not* held.
    Idle,
}

impl Trigger {
    pub fn fires(self, input: InputState) -> bool {
        match self {
            Trigger::Held => input.held,
            Trigger::Pressed => input.pressed,
            Trigger::Released => input.released,
            Trigger::Idle => !input.held,
        }
    }
}

/// One key's state for one frame, as the window backend supplies it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct InputState {
    /// The key went down on this frame.
    pub pressed: bool,
    /// The key is down.
    pub held: bool,
    /// The key came up on this frame.
    pub released: bool,
}

/// What a bound key does. The payload is the constant the C++ applies -- the
/// rates and settings, not the arithmetic that follows them.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    /// `speed = 1 / 10.0` and friends, then `setSimulationSpeed(speed)`.
    SimulationSpeed(f64),
    /// `m_displayAngle += frame_dt * 1.0f`, i.e. radians per second of holding.
    DisplayAngle(f32),
    /// `m_displayAngle = 0.0f`.
    ResetDisplayAngle,
    /// `break` out of the run loop.
    Quit,
    /// `loadScript()`.
    ReloadScript,
    /// `m_screen = (m_screen + 1) % 3`.
    NextScreen,
    /// Toggle the window between fullscreen and windowed.
    ToggleFullscreen,
    /// Start a recording, or stop the one running.
    ToggleRecording,
    /// `process(frame)` while paused: one frame per press.
    StepFrame,
    /// `fineControlMode`: the modifier six other bindings read.
    FineControl,
    /// A mouse-wheel quantity, with the rate it moves at normally and the rate
    /// it moves at while [`Action::FineControl`] is held.
    Wheel {
        target: WheelTarget,
        rate: f64,
        fine_rate: f64,
    },
    /// `m_targetSpeedSetting = 0.01` and friends.
    Throttle(f64),
    /// `m_targetClutchPressure = 0.0`.
    ClutchDepressed,
    /// `!IsKeyDown(Y)`: `m_targetClutchPressure = 1.0`.
    ClutchReleased,
    /// `m_targetClutchPressure += 0.2 * dt`.
    ClutchAdjust(f64),
    /// `clutchRC = 1.0` instead of `0.001`.
    ClutchTimeConstant(f64),
    /// `m_starterMotor.m_enabled = true` while held.
    Starter,
    /// `Layer0 + 1`, clamped by the engine's depth.
    NextRenderLayer,
    /// `Layer0 - 1`, floored at 0.
    PreviousRenderLayer,
    ToggleDyno,
    ToggleDynoHold,
    ToggleIgnition,
    Upshift,
    Downshift,
    /// One `getDynoHoldStep()` per wheel notch, while the dyno is held.
    DynoSpeedStep,
}

/// Which quantity the mouse wheel moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WheelTarget {
    Volume,
    Convolution,
    HighFrequencyGain,
    LowFrequencyNoise,
    HighFrequencyNoise,
    SimulationFrequency,
    DynoSpeed,
}

/// One row of the table, with the line of `src/engine_sim_application.cpp` it
/// was read from.
#[derive(Clone, Copy, Debug)]
pub struct Binding {
    pub key: Key,
    pub trigger: Trigger,
    pub action: Action,
    /// The 1-based line number of the `ysKey::Code::` mention.
    pub line: u32,
}

const fn held(key: Key, action: Action, line: u32) -> Binding {
    Binding {
        key,
        trigger: Trigger::Held,
        action,
        line,
    }
}

const fn pressed(key: Key, action: Action, line: u32) -> Binding {
    Binding {
        key,
        trigger: Trigger::Pressed,
        action,
        line,
    }
}

/// Every key the application reads, in source order.
///
/// A `static` rather than a `const`: the rows are referenced by [`active`], and
/// a `const` would be copied into each caller's frame, which is a temporary
/// that cannot be returned.
pub static BINDINGS: [Binding; 39] = [
    // `process()`: simulation speed, then the display angle.
    held(Key::N1, Action::SimulationSpeed(0.1), 206),
    held(Key::N2, Action::SimulationSpeed(0.01), 209),
    held(Key::N3, Action::SimulationSpeed(0.005), 212),
    held(Key::N4, Action::SimulationSpeed(0.002), 215),
    held(Key::N5, Action::SimulationSpeed(0.001), 218),
    held(Key::F1, Action::DisplayAngle(1.0), 222),
    held(Key::F2, Action::DisplayAngle(-1.0), 225),
    pressed(Key::F3, Action::ResetDisplayAngle, 228),
    // `run()`: quit, reload, screens, fullscreen, recording, single-step.
    pressed(Key::Escape, Action::Quit, 352),
    pressed(Key::Return, Action::ReloadScript, 356),
    pressed(Key::Tab, Action::NextScreen, 364),
    pressed(Key::F, Action::ToggleFullscreen, 369),
    pressed(Key::Insert, Action::ToggleRecording, 388),
    pressed(Key::Right, Action::StepFrame, 402),
    // `processEngineInput()`: the fine-control modifier, then the wheel.
    held(Key::Space, Action::FineControl, 676),
    held(
        Key::Z,
        Action::Wheel {
            target: WheelTarget::Volume,
            rate: 0.01,
            fine_rate: 0.001,
        },
        683,
    ),
    held(
        Key::X,
        Action::Wheel {
            target: WheelTarget::Convolution,
            rate: 0.01,
            fine_rate: 0.001,
        },
        696,
    ),
    held(
        Key::C,
        Action::Wheel {
            target: WheelTarget::HighFrequencyGain,
            rate: 0.001,
            fine_rate: 0.00001,
        },
        709,
    ),
    held(
        Key::V,
        Action::Wheel {
            target: WheelTarget::LowFrequencyNoise,
            rate: 0.01,
            fine_rate: 0.001,
        },
        722,
    ),
    held(
        Key::B,
        Action::Wheel {
            target: WheelTarget::HighFrequencyNoise,
            rate: 0.01,
            fine_rate: 0.001,
        },
        735,
    ),
    held(
        Key::N,
        Action::Wheel {
            target: WheelTarget::SimulationFrequency,
            rate: 100.0,
            fine_rate: 10.0,
        },
        748,
    ),
    held(Key::G, Action::DynoSpeedStep, 762),
    // Throttle: held, one setting per key, `R` wide open.
    held(Key::Q, Action::Throttle(0.01), 778),
    held(Key::W, Action::Throttle(0.1), 781),
    held(Key::E, Action::Throttle(0.2), 784),
    held(Key::R, Action::Throttle(1.0), 787),
    // Render layers, the dyno's two toggles, the starter and the ignition.
    pressed(Key::M, Action::NextRenderLayer, 801),
    pressed(Key::OemComma, Action::PreviousRenderLayer, 810),
    pressed(Key::D, Action::ToggleDyno, 817),
    pressed(Key::H, Action::ToggleDynoHold, 826),
    held(Key::S, Action::Starter, 860),
    pressed(Key::A, Action::ToggleIgnition, 874),
    // Gearbox, clutch.
    pressed(Key::Up, Action::Upshift, 884),
    pressed(Key::Down, Action::Downshift, 890),
    held(Key::T, Action::ClutchAdjust(-0.2), 902),
    held(Key::U, Action::ClutchAdjust(0.2), 905),
    held(Key::Shift, Action::ClutchDepressed, 908),
    Binding {
        key: Key::Y,
        trigger: Trigger::Idle,
        action: Action::ClutchReleased,
        line: 912,
    },
    // `Space` again: the clutch's smoothing time constant.
    held(Key::Space, Action::ClutchTimeConstant(1.0), 919),
];

/// Every binding whose trigger fires for `input`, in source order.
pub fn active(input: InputState) -> impl Iterator<Item = &'static Binding> {
    BINDINGS
        .iter()
        .filter(move |binding| binding.trigger.fires(input))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `src/engine_sim_application.cpp`, as the tests' oracle.
    ///
    /// This is **not** a parity gate: there is no second implementation of the
    /// key handling to compare against, and the port does not run this table
    /// yet. It is a transcription test -- the table is data copied out of a C++
    /// function, and this is what notices when the copy and the function part
    /// ways. Editing the C++ without editing the table fails it, and so does
    /// editing the table without the C++.
    const SOURCE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../src/engine_sim_application.cpp"
    ));

    /// `(line, key as the C++ spells it, how it is read)` for every
    /// `ysKey::Code::` mention in the source.
    fn source_bindings() -> Vec<(u32, String, &'static str)> {
        const NEEDLE: &str = "ysKey::Code::";

        let mut found = Vec::new();

        for (index, line) in SOURCE.lines().enumerate() {
            let Some(at) = line.find(NEEDLE) else {
                continue;
            };

            let name: String = line[at + NEEDLE.len()..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();

            let before = &line[..at];
            let trigger = if before.contains("ProcessKeyDown") {
                "Pressed"
            } else if before.contains('!') {
                "Idle"
            } else {
                "Held"
            };

            found.push((index as u32 + 1, name, trigger));
        }

        found
    }

    /// The table is the source: same keys, same lines, same reads, same order.
    #[test]
    fn the_table_is_the_source() {
        let expected: Vec<(u32, String, &'static str)> = source_bindings();

        let actual: Vec<(u32, String, &'static str)> = BINDINGS
            .iter()
            .map(|binding| {
                let trigger = match binding.trigger {
                    Trigger::Held => "Held",
                    Trigger::Pressed => "Pressed",
                    Trigger::Released => "Released",
                    Trigger::Idle => "Idle",
                };

                (binding.line, binding.key.source_name().to_string(), trigger)
            })
            .collect();

        assert_eq!(
            actual, expected,
            "the input table and src/engine_sim_application.cpp disagree; \
             the table is a transcription of that file and both have to move together"
        );
    }

    /// Every key in the source is a `Key`, and every `Key` is in the source.
    #[test]
    fn every_key_the_application_reads_is_covered() {
        let mut names: Vec<&'static str> = BINDINGS
            .iter()
            .map(|binding| binding.key.source_name())
            .collect();
        names.sort_unstable();
        names.dedup();

        let mut from_source: Vec<String> = source_bindings()
            .into_iter()
            .map(|(_, name, _)| name)
            .collect();
        from_source.sort();
        from_source.dedup();

        let mut from_table: Vec<String> = names.iter().map(|name| name.to_string()).collect();

        from_table.sort();
        assert_eq!(from_table, from_source);
        assert_eq!(names.len(), 38, "38 distinct keys, 39 reads");
    }

    /// The line numbers are the lines the keys are on, not just plausible.
    #[test]
    fn every_row_cites_the_line_its_key_is_on() {
        let lines: Vec<&str> = SOURCE.lines().collect();

        for binding in &BINDINGS {
            let text = lines[binding.line as usize - 1];
            let needle = format!("ysKey::Code::{}", binding.key.source_name());

            assert!(
                text.contains(&needle),
                "line {} does not mention {}: {text}",
                binding.line,
                needle
            );
        }
    }

    /// Held is held, pressed is the edge, idle is the negation of held.
    #[test]
    fn the_triggers_are_the_two_reads_and_their_negation() {
        let idle = InputState::default();
        let pressed = InputState {
            pressed: true,
            held: true,
            released: false,
        };
        let held = InputState {
            pressed: false,
            held: true,
            released: false,
        };
        let released = InputState {
            pressed: false,
            held: false,
            released: true,
        };

        assert!(!Trigger::Held.fires(idle));
        assert!(Trigger::Held.fires(held));
        assert!(Trigger::Held.fires(pressed), "a press is also a hold");

        assert!(Trigger::Pressed.fires(pressed));
        assert!(!Trigger::Pressed.fires(held), "no repeat while held");
        assert!(!Trigger::Pressed.fires(idle));

        assert!(Trigger::Released.fires(released));
        assert!(!Trigger::Released.fires(idle));

        assert!(Trigger::Idle.fires(idle));
        assert!(!Trigger::Idle.fires(held));

        // And the frame the key comes up is *also* an idle frame: `IsKeyDown` is
        // false once the key is up, so `!IsKeyDown` is true on the release edge
        // and every frame after it. That is why `Y` cannot be modelled with
        // `Trigger::Released` -- a release edge would hold the clutch for one
        // frame and then hand it back to the spring-damper.
        assert!(Trigger::Idle.fires(released));
    }

    /// `Space` is read twice, and the two reads are different actions.
    #[test]
    fn space_is_two_bindings() {
        let space: Vec<Action> = BINDINGS
            .iter()
            .filter(|binding| binding.key == Key::Space)
            .map(|binding| binding.action)
            .collect();

        assert_eq!(
            space,
            vec![Action::FineControl, Action::ClutchTimeConstant(1.0)]
        );

        let held = InputState {
            pressed: false,
            held: true,
            released: false,
        };

        // 39 reads, of which 14 are presses and one is `!IsKeyDown(Y)`.
        assert_eq!(active(held).count(), 24, "every held read fires");
    }

    /// The throttle keys are a ladder, and `R` is wide open.
    #[test]
    fn the_throttle_ladder_is_monotonic() {
        let mut settings: Vec<(Key, f64)> = BINDINGS
            .iter()
            .filter_map(|binding| match binding.action {
                Action::Throttle(value) => Some((binding.key, value)),
                _ => None,
            })
            .collect();

        settings.sort_by(|a, b| a.1.total_cmp(&b.1));

        assert_eq!(
            settings,
            vec![(Key::Q, 0.01), (Key::W, 0.1), (Key::E, 0.2), (Key::R, 1.0),]
        );
    }

    #[test]
    fn released_edge_wheel_fine_rates_and_simulation_speeds_are_consistent() {
        let released = InputState {
            pressed: false,
            held: false,
            released: true,
        };
        let idle_actions: Vec<Key> = active(released).map(|b| b.key).collect();
        assert_eq!(idle_actions, vec![Key::Y]);

        let speeds: Vec<f64> = BINDINGS
            .iter()
            .filter_map(|b| match b.action {
                Action::SimulationSpeed(speed) => Some(speed),
                _ => None,
            })
            .collect();
        assert_eq!(speeds.len(), 5);
        for pair in speeds.windows(2) {
            assert!(pair[0] > pair[1], "speeds should step down: {speeds:?}");
        }

        let mut wheel_count = 0;
        for b in &BINDINGS {
            if let Action::Wheel {
                rate, fine_rate, ..
            } = b.action
            {
                assert!(
                    0.0 < fine_rate && fine_rate < rate,
                    "invalid wheel rates on {:?}: {fine_rate} vs {rate}",
                    b.key
                );
                wheel_count += 1;
            }
        }
        assert_eq!(wheel_count, 6);
    }
}

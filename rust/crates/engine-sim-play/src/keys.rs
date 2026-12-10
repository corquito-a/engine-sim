//! A keyboard, as far as a terminal can give one.
//!
//! The application's input is a table of 39 bindings with four trigger kinds,
//! including "released" and "not held" (`engine-sim-app/src/input.rs`). A byte
//! stream from a terminal has no key-up at all: `stty -icanon` delivers the
//! bytes a program prints and nothing else, so a binding that is about *holding*
//! a key has no meaning here without a terminal protocol this tree does not
//! implement.
//!
//! So the player implements the subset that survives that difference, with the
//! application's own letters:
//!
//! | key | binding in the application | here |
//! |---|---|---|
//! | `a` | `pressed(ToggleIgnition)` | toggles the ignition |
//! | `s` | `held(Starter)` | toggles the starter (latched, see below) |
//! | `q` | `held(Throttle(0.01))` | throttle to 0.01 |
//! | `w` | `held(Throttle(0.1))` | throttle to 0.1 |
//! | `e` | `held(Throttle(0.2))` | throttle to 0.2 |
//! | `r` | `held(Throttle(1.0))` | throttle wide open |
//! | Ctrl-C | — | restores the terminal and exits 130 |
//!
//! The two `held` rows become *latched* states: a press sets them and the next
//! press clears them, because there is no key-up to clear them for us. That is a
//! real difference from the application and it is why this is a toy keyboard, not
//! the application's input; `--throttle`, `--starter`, `--gear` and `--shift`
//! remain the exact, scriptable way to set the same things.
//!
//! Ctrl-C is a *byte* here, not a signal (`stty -isig` is off), because a signal
//! would kill the process before `RawMode::drop` could put the terminal back: the
//! shell would then be left with echo off, which is the state this module exists
//! to avoid. The reader requests cooperative cancellation; the frame loop drains
//! audio and closes the sink, then the main thread restores the terminal and
//! returns exit code 130 without writing WAV/CSV files. The
//! price is that Ctrl-Z and Ctrl-\ no longer suspend or quit the process; a
//! second terminal can still reach it.
//!
//! `--keys` needs a terminal, so CI gives it one: `tools/parity/run_keys_pty.sh`
//! runs the player under `script(1)`, presses `r` partway through a paced run and
//! requires the engine to end above twice the idle run's rpm, then sends Ctrl-C
//! and reads the settings back. That gate is what the behaviour below is checked
//! by; before it existed, this module was compiled and never run.

use std::collections::{BTreeMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use engine_sim_cli::{Controller, Options};
use engine_sim_core::simulator::Simulator;

/// One thing a key does to the engine.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    ToggleIgnition,
    ToggleStarter,
    /// Set the throttle *control*, the quantity the application's keys set:
    /// one is wide open, as `--throttle` is.
    Throttle(f64),
}

/// The key map, with the application's letters.
pub fn map() -> BTreeMap<char, Action> {
    let mut map = BTreeMap::new();

    map.insert('a', Action::ToggleIgnition);
    map.insert('s', Action::ToggleStarter);
    map.insert('q', Action::Throttle(0.01));
    map.insert('w', Action::Throttle(0.1));
    map.insert('e', Action::Throttle(0.2));
    map.insert('r', Action::Throttle(1.0));

    map
}

/// The terminal's settings, put back when this is dropped -- including when the
/// run ends through `?` or a panic, which is the only reason it is a `Drop` type
/// rather than a pair of calls at the top and bottom of `main`.
struct RawMode {
    saved: String,
}

impl RawMode {
    /// `stty -g` first, so the restore is the exact settings rather than a guess
    /// at the defaults.
    fn enable() -> Result<Self, String> {
        let saved = stty(&["-g"])?.trim().to_string();

        if saved.is_empty() {
            return Err("`stty -g` reported nothing; is stdin a terminal?".to_string());
        }

        // Constructed before the settings are applied, so a persistent setting
        // that `stty` refuses (`-isig` on an unusual terminal, say) is still
        // rolled back by the drop instead of leaving half of them behind.
        let raw = RawMode { saved };

        // `-isig`: Ctrl-C arrives as byte 0x03 rather than as SIGINT, so the
        // terminal can be restored before the process goes away.
        stty(&["-icanon", "-echo", "-isig", "min", "1", "time", "0"])?;

        Ok(raw)
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        let _ = stty(&[self.saved.as_str()]);
    }
}

/// Run `stty` with `arguments` and return its stdout.
fn stty(arguments: &[&str]) -> Result<String, String> {
    let output = std::process::Command::new("stty")
        .args(arguments)
        // `stty` acts on the terminal on its *stdin*, which a spawned process
        // otherwise does not have: hand it ours.
        .stdin(std::process::Stdio::inherit())
        .output()
        .map_err(|error| format!("could not run stty: {}", error))?;

    if !output.status.success() {
        return Err(format!(
            "stty {} failed: {}",
            arguments.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

/// The keyboard, as a controller.
///
/// A thread reads one byte at a time from stdin and queues the ones the map
/// knows; [`Controller::frame`] drains the queue before each frame, so a key
/// pressed while a block was rendering takes effect in the next frame -- which is
/// the same one-frame latency the application has.
pub struct Keyboard {
    presses: Arc<Mutex<VecDeque<char>>>,
    interrupted: Arc<AtomicBool>,
    map: BTreeMap<char, Action>,
    starter: bool,
    throttle: f64,
    _raw: RawMode,
}

impl Keyboard {
    /// Take the terminal and start reading. `options` seeds the latched state, so
    /// `--keys` on top of `--throttle 0.3` starts at 0.3 and a key moves it.
    pub fn start(options: &Options) -> Result<Self, String> {
        let raw = RawMode::enable().map_err(|error| {
            format!(
                "{} -- --keys needs an interactive terminal; without one, set the \
                 same things with --throttle, --starter, --gear and --shift",
                error
            )
        })?;
        let presses = Arc::new(Mutex::new(VecDeque::new()));

        let queue = Arc::clone(&presses);

        let interrupted = Arc::new(AtomicBool::new(false));
        let stop = Arc::clone(&interrupted);

        std::thread::spawn(move || {
            use std::io::Read;

            let mut stdin = std::io::stdin();
            let mut byte = [0u8; 1];

            // A read error means the terminal went away; there is nothing left to
            // do, and the run keeps going without new keys.
            while let Ok(1) = stdin.read(&mut byte) {
                // Signal the frame loop instead of exiting this thread's
                // process: cleanup must run on the owning main thread.
                if byte[0] == 0x03 {
                    stop.store(true, Ordering::Release);
                    break;
                }

                if byte[0].is_ascii() {
                    let character = byte[0] as char;

                    if let Ok(mut queue) = queue.lock() {
                        queue.push_back(character);
                    }
                }
            }
        });

        Ok(Keyboard {
            presses,
            interrupted,
            map: map(),
            starter: options.starter_seconds > 0.0,
            throttle: options.throttle,
            _raw: raw,
        })
    }

    fn apply(&mut self, action: Action, simulator: &mut Simulator) {
        apply_action(action, &mut self.starter, &mut self.throttle, simulator);
    }
}

/// Apply one decoded key action without requiring terminal raw mode.
fn apply_action(action: Action, starter: &mut bool, throttle: &mut f64, simulator: &mut Simulator) {
    match action {
        Action::ToggleIgnition => {
            simulator.engine.ignition.enabled = !simulator.engine.ignition.enabled;
        }
        Action::ToggleStarter => {
            *starter = !*starter;
            simulator.set_starter_enabled(*starter);
        }
        Action::Throttle(value) => {
            *throttle = value;
            simulator.engine.set_speed_control(*throttle);
            simulator.engine.set_throttle(1.0 - *throttle);
        }
    }
}

impl Controller for Keyboard {
    fn stop_requested(&self) -> bool {
        self.interrupted.load(Ordering::Acquire)
    }

    fn frame(&mut self, simulator: &mut Simulator, _engine_time: f64) {
        let queued: Vec<char> = match self.presses.lock() {
            Ok(mut queue) => queue.drain(..).collect(),
            Err(_) => return,
        };

        for character in queued {
            if let Some(action) = self.map.get(&character).copied() {
                self.apply(action, simulator);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_map_matches_application_bindings() {
        let keys = map();
        assert_eq!(keys.len(), 6);
        assert_eq!(keys.get(&'a'), Some(&Action::ToggleIgnition));
        assert_eq!(keys.get(&'s'), Some(&Action::ToggleStarter));
        assert_eq!(keys.get(&'q'), Some(&Action::Throttle(0.01)));
        assert_eq!(keys.get(&'w'), Some(&Action::Throttle(0.1)));
        assert_eq!(keys.get(&'e'), Some(&Action::Throttle(0.2)));
        assert_eq!(keys.get(&'r'), Some(&Action::Throttle(1.0)));
        assert_eq!(keys.get(&'z'), None);
    }

    #[test]
    fn apply_action_toggles_ignition_starter_and_throttle_without_tty() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let mut opts = Options::default();
        opts.script = root.join("assets/main.mr").to_string_lossy().into_owned();
        opts.search = vec![
            root.join("es").to_string_lossy().into_owned(),
            root.join("assets").to_string_lossy().into_owned(),
        ];
        let mut program =
            engine_sim_cli::load(&opts, &engine_sim_cli::search_paths(&opts)).unwrap();
        let mut simulator = engine_sim_cli::build(&mut program, &opts).unwrap();
        let mut starter = false;
        let mut throttle = 0.0;

        let initial_ignition = simulator.engine.ignition.enabled;
        apply_action(
            Action::ToggleIgnition,
            &mut starter,
            &mut throttle,
            &mut simulator,
        );
        assert_eq!(simulator.engine.ignition.enabled, !initial_ignition);
        apply_action(
            Action::ToggleIgnition,
            &mut starter,
            &mut throttle,
            &mut simulator,
        );
        assert_eq!(simulator.engine.ignition.enabled, initial_ignition);

        apply_action(
            Action::ToggleStarter,
            &mut starter,
            &mut throttle,
            &mut simulator,
        );
        assert!(starter);
        apply_action(
            Action::ToggleStarter,
            &mut starter,
            &mut throttle,
            &mut simulator,
        );
        assert!(!starter);

        apply_action(
            Action::Throttle(0.2),
            &mut starter,
            &mut throttle,
            &mut simulator,
        );
        assert_eq!(throttle, 0.2);
        assert_eq!(simulator.engine.get_speed_control(), 0.2);
    }
}

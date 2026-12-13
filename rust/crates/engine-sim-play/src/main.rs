//! Plays an Engine Simulator `.mr` script into a sink instead of a window.
//!
//! The CLI runs the same script into a wave file; this runs it into a sound card,
//! or into nothing at a chosen speed. The runner underneath is literally the same
//! code -- `engine_sim_cli::{load, build, simulate}` -- and that is the point: the
//! `PLAY` gate requires `--null-device --wav out.wav` to be byte-identical to
//! `engine-sim-cli --wav out.wav`, so anything this file does that changes a
//! sample is a bug by definition.
//!
//! What this file adds is the three things the CLI has no use for:
//!
//! * **a sink** -- [`sink::NullSink`] as fast as possible, [`sink::PacedSink`]
//!   against a real-time clock, [`alsa::AlsaSink`] to a speaker (unverified, see
//!   that module);
//! * **a keyboard** -- `--keys`, the application's letters over a terminal, with
//!   the differences a byte stream forces (`keys` module);
//! * **a report** -- `--pacing` says what the machine managed, as a measurement
//!   rather than an assertion, the same rule `measure_performance.sh` follows.
//!
//! It does not print the CLI's usage text: the flags it shares are documented in
//! [`engine_sim_cli::USAGE`], and [`PLAY_USAGE`] adds the four that are its own.

use std::process::ExitCode;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use engine_sim_cli::{
    build, load, print, search_paths, simulate, summary, usage, AudioSink, Controller,
    NoController, Options,
};

#[cfg(feature = "alsa")]
mod alsa;

mod keys;
mod sink;

use sink::{NullSink, PacedSink, Recorder};

/// The player's own flags, printed above the shared ones.
pub const PLAY_USAGE: &str = "\
usage: engine-sim-play <script.mr> [options]

  --null-device      render into a sink that discards, as fast as possible
                     (the CI path: with --wav it is byte-identical to the CLI)
  --pacing           pace the null sink to real time and report how it went
  --device           play to the sound card (needs --features alsa)
  --keys             read a keyboard from stdin; needs a terminal, see below

The player's keys, with the application's letters: `a` toggles the ignition,
`s` toggles the starter, and `q`, `w`, `e`, `r` set the throttle to 0.01, 0.1,
0.2 and 1.0. The application's held keys are latched here because a terminal
gives no key-up; `--throttle`, `--starter`, `--gear` and `--shift` remain exact.

Options shared with engine-sim-cli:

";

/// Where the samples go.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Device {
    Null,
    Paced,
    Alsa,
}

impl Device {
    fn description(self) -> &'static str {
        match self {
            Device::Null => "null, as fast as possible",
            Device::Paced => "null, paced to real time",
            Device::Alsa => "alsa",
        }
    }
}

/// What the player should do after parsing arguments.
enum Action {
    Help,
    AppState(Options),
    Run(Play),
}

/// The command line, split into the player's own flags and the runner's.
struct Play {
    device: Device,
    pacing: bool,
    keys: bool,
    options: Options,
}

fn cli_flag_takes_value(arg: &str) -> bool {
    matches!(
        arg,
        "--seconds"
            | "--fps"
            | "--wav"
            | "--csv"
            | "--throttle"
            | "--dyno"
            | "--gear"
            | "--clutch"
            | "--shift"
            | "--lift"
            | "--starter"
            | "--search"
    )
}

impl Play {
    fn parse_action(arguments: Vec<String>) -> Result<Action, String> {
        let mut rest = Vec::new();
        let mut null = false;
        let mut pacing = false;
        let mut device = false;
        let mut keys = false;
        let mut help = false;
        let mut expect_cli_value = false;

        for argument in arguments {
            if expect_cli_value {
                expect_cli_value = false;
                rest.push(argument);
                continue;
            }
            match argument.as_str() {
                "--null-device" => null = true,
                "--pacing" => pacing = true,
                "--device" => device = true,
                "--keys" => keys = true,
                "--help" | "-h" => help = true,
                _ => {
                    if !argument.contains('=') && cli_flag_takes_value(&argument) {
                        expect_cli_value = true;
                    }
                    rest.push(argument);
                }
            }
        }

        if help {
            return Ok(Action::Help);
        }

        // Pacing is a property of the null sink: a speaker already paces itself,
        // and asking for both is a request for two clocks.
        if pacing && device {
            return Err("--pacing and --device are different clocks; pick one".to_string());
        }

        if null && device {
            return Err("--null-device and --device are different sinks; pick one".to_string());
        }

        let options = Options::parse(rest)?;

        // `--app-state` is a question about the script, not a run: every front end
        // answers it the same way and exits, with or without a sink flag.
        if options.app_state {
            return Ok(Action::AppState(options));
        }

        let device = if pacing {
            Device::Paced
        } else if null {
            Device::Null
        } else if device {
            Device::Alsa
        } else if cfg!(feature = "alsa") {
            Device::Alsa
        } else {
            return Err(
                "choose a sink: --null-device (as fast as possible), --pacing (real time), \
                 or --device (sound card; rebuild with --features alsa)"
                    .to_string(),
            );
        };

        Ok(Action::Run(Play {
            device,
            pacing,
            keys,
            options,
        }))
    }

    #[cfg(test)]
    fn parse(arguments: Vec<String>) -> Result<Self, String> {
        match Self::parse_action(arguments)? {
            Action::Help => {
                print(PLAY_USAGE);
                print(&usage("engine-sim-play"));
                std::process::exit(0);
            }
            Action::AppState(_) => {
                Err("--app-state does not configure a playback run".to_string())
            }
            Action::Run(play) => Ok(play),
        }
    }
}

fn make_sink(device: Device, dropped: &Arc<AtomicUsize>) -> Result<Box<dyn AudioSink>, String> {
    match device {
        Device::Null => Ok(Box::new(NullSink::new())),
        Device::Paced => Ok(Box::new(PacedSink::new(Arc::clone(dropped)))),
        #[cfg(feature = "alsa")]
        Device::Alsa => {
            let name =
                std::env::var("ENGINE_SIM_ALSA_DEVICE").unwrap_or_else(|_| "default".to_string());

            Ok(Box::new(alsa::AlsaSink::open(&name)?))
        }
        #[cfg(not(feature = "alsa"))]
        Device::Alsa => {
            Err("this build has no sound card support: rebuild with --features alsa".to_string())
        }
    }
}

fn main() -> ExitCode {
    match run(std::env::args().skip(1).collect()) {
        Ok(code) => code,
        Err(message) => {
            eprintln!("error: {}", message);
            ExitCode::FAILURE
        }
    }
}

fn run(arguments: Vec<String>) -> Result<ExitCode, String> {
    let play = match Play::parse_action(arguments)? {
        Action::Help => {
            print(PLAY_USAGE);
            print(&usage("engine-sim-play"));
            return Ok(ExitCode::SUCCESS);
        }
        Action::AppState(options) => {
            print(&engine_sim_cli::app_state(&options)?);
            return Ok(ExitCode::SUCCESS);
        }
        Action::Run(play) => play,
    };
    let options = play.options;

    let mut program = load(&options, &search_paths(&options))?;
    let mut simulator = build(&mut program, &options)?;

    let dropped = Arc::new(AtomicUsize::new(0));
    let mut recorder =
        Recorder::with_recording(make_sink(play.device, &dropped)?, options.wav.is_some());

    let mut controller: Box<dyn Controller> = if play.keys {
        Box::new(keys::Keyboard::start(&options)?)
    } else {
        Box::new(NoController)
    };

    let run = simulate(&mut simulator, &options, &mut recorder, &mut *controller);
    let interrupted =
        controller.stop_requested() || run.stop_reason == engine_sim_cli::StopReason::Cancelled;
    // Restore raw terminal settings and release audio sink before diagnostics/file I/O.
    drop(controller);
    if interrupted {
        drop(recorder);
        eprintln!("\nengine-sim-play: interrupted, audio closed and terminal restored");
        return Ok(ExitCode::from(130));
    }

    run.ensure_complete()?;

    if let Some(path) = &options.wav {
        engine_sim_cli::wav::write(path, recorder.samples(), 44100)?;
    }

    if let Some(path) = &options.csv {
        engine_sim_cli::write_csv(path, &run)?;
    }

    if play.pacing {
        report(&run, &dropped, recorder.peak_latency());
    }

    if let Some(line) = engine_sim_cli::timing_line(&options, &run) {
        eprintln!("{}", line);
    }

    if !options.quiet {
        let mut text = summary(&simulator, &options, &run);
        text.push_str(&format!("  sink    {}\n", play.device.description()));

        // The queue the device held, which the pacing line cannot show: that
        // line is printed for the paced null sink, and a null sink holds
        // nothing. Zero is left off rather than printed, because "0 samples"
        // from a null sink says nothing about the run.
        let peak = recorder.peak_latency();

        if peak > 0 {
            text.push_str(&format!(
                "  queue   up to {} samples ({:.3} s) while it played\n",
                peak,
                peak as f64 / sink::SAMPLE_RATE
            ));
        }

        text.push_str(&engine_sim_cli::wrote_lines(
            &options,
            &run,
            recorder.samples().len(),
        ));
        print(&text);
    }

    Ok(ExitCode::SUCCESS)
}

/// `--pacing`: what the machine did, not what it should do.
///
/// The line is CSV like the CLI's `timing` line, and nothing reads it back in CI:
/// a real-time factor on a shared runner is a description of the runner. The
/// fields are frames, wall seconds, engine seconds, the real-time factor, the
/// late blocks, the block count and the sink's peak queue. The peak is always
/// zero here: the paced sink is a null sink on a clock and holds nothing, which
/// is why the device's queue is reported on the summary's `queue` line instead.
///
/// "Late" is the plan's "dropped": a block whose deadline had passed when it
/// arrived, so it was not slept on and the clock resynchronized. No samples are
/// lost -- the wave file from a paced run is byte-identical to an unpaced one,
/// and the gate checks exactly that.
fn report(run: &engine_sim_cli::Run, dropped: &Arc<AtomicUsize>, latency: usize) {
    let wall = run.wall_seconds;
    let rate = if wall > 0.0 {
        run.engine_time / wall
    } else {
        0.0
    };
    let late = dropped.load(Ordering::Relaxed);

    eprintln!(
        "pacing,{},{:.6},{:.6},{:.3},{},{},{}",
        run.rows.len(),
        wall,
        run.engine_time,
        rate,
        late,
        run.rows.len(),
        latency,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn play_parse_covers_sink_selection_and_rejections() {
        let p = Play::parse(vec!["--null-device".into(), "assets/main.mr".into()]).unwrap();
        assert_eq!(p.device, Device::Null);
        assert!(!p.pacing);
        assert!(!p.keys);

        let p = Play::parse(vec![
            "--pacing".into(),
            "--keys".into(),
            "assets/main.mr".into(),
        ])
        .unwrap();
        assert_eq!(p.device, Device::Paced);
        assert!(p.pacing);
        assert!(p.keys);

        let p = Play::parse(vec!["--device".into(), "assets/main.mr".into()]).unwrap();
        assert_eq!(p.device, Device::Alsa);

        let err = match Play::parse(vec![
            "--pacing".into(),
            "--device".into(),
            "assets/main.mr".into(),
        ]) {
            Ok(_) => panic!("expected conflict error"),
            Err(err) => err,
        };
        assert!(err.contains("--pacing and --device"));

        let err = match Play::parse(vec![
            "--null-device".into(),
            "--device".into(),
            "assets/main.mr".into(),
        ]) {
            Ok(_) => panic!("expected null/device conflict error"),
            Err(err) => err,
        };
        assert!(err.contains("--null-device and --device"));

        // Value-taking CLI options preserve values that happen to resemble player flags.
        let p = Play::parse(vec![
            "--null-device".into(),
            "--wav".into(),
            "--device".into(),
            "assets/main.mr".into(),
        ])
        .unwrap();
        assert_eq!(p.device, Device::Null);
        assert_eq!(p.options.wav.as_deref(), Some("--device"));

        let default_res = Play::parse(vec!["assets/main.mr".into()]);
        if cfg!(feature = "alsa") {
            assert_eq!(default_res.unwrap().device, Device::Alsa);
        } else {
            let err = match default_res {
                Ok(_) => panic!("expected sink selection error"),
                Err(err) => err,
            };
            assert!(err.contains("--null-device"));
        }
    }

    #[test]
    fn app_state_with_player_flags_and_help_actions_parse_cleanly() {
        assert!(matches!(
            Play::parse_action(vec!["--app-state".into(), "--help".into()]).unwrap(),
            Action::Help
        ));
        match Play::parse_action(vec![
            "--null-device".into(),
            "--keys".into(),
            "assets/main.mr".into(),
            "--app-state".into(),
        ])
        .unwrap()
        {
            Action::AppState(opts) => {
                assert!(opts.app_state);
                assert_eq!(opts.script, "assets/main.mr");
            }
            _ => panic!("expected Action::AppState"),
        }
    }

    #[test]
    fn device_descriptions_and_make_sink_behave_for_each_variant() {
        assert_eq!(Device::Null.description(), "null, as fast as possible");
        assert_eq!(Device::Paced.description(), "null, paced to real time");
        assert_eq!(Device::Alsa.description(), "alsa");

        let dropped = Arc::new(AtomicUsize::new(0));
        let mut null = make_sink(Device::Null, &dropped).unwrap();
        assert_eq!(null.write(&[100, -100, 0]), 3);
        null.close();

        let mut paced = make_sink(Device::Paced, &dropped).unwrap();
        assert_eq!(paced.write(&[1, 2, 3, 4]), 4);
        assert_eq!(paced.latency_samples(), 0);
        paced.close();

        if !cfg!(feature = "alsa") {
            let err = match make_sink(Device::Alsa, &dropped) {
                Ok(_) => panic!("expected missing alsa feature error"),
                Err(err) => err,
            };
            assert!(err.contains("rebuild with --features alsa"));
        }
    }

    #[test]
    fn run_app_state_exits_cleanly_without_opening_audio_sink() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        let script = root.join("assets/main.mr");
        if !script.is_file() {
            return;
        }
        let code = run(vec![
            script.to_string_lossy().into_owned(),
            "--search".into(),
            root.join("es").to_string_lossy().into_owned(),
            "--search".into(),
            root.join("assets").to_string_lossy().into_owned(),
            "--app-state".into(),
        ])
        .unwrap();
        assert_eq!(code, ExitCode::SUCCESS);
    }

    #[test]
    fn report_formats_without_panicking_for_zero_and_positive_wall() {
        let run = engine_sim_cli::Run {
            stop_reason: engine_sim_cli::StopReason::DurationReached,
            written_samples: 0,
            rows: Vec::new(),
            engine_time: 0.5,
            steps: 0,
            wall_seconds: 0.0,
        };
        let dropped = Arc::new(AtomicUsize::new(2));
        report(&run, &dropped, 128);
        let run2 = engine_sim_cli::Run {
            wall_seconds: 0.25,
            ..run
        };
        report(&run2, &dropped, 0);
    }
}

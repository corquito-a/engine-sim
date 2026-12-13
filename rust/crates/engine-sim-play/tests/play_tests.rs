//! The player's own contract: the same bytes as the CLI, a report when it was
//! asked for one, and refusals that say what to do.
//!
//! The `PLAY` gate (`rust/tools/parity/run_play_parity.sh`) makes the same
//! comparison in CI's gates job -- three scripts, two seconds each, three ways.
//! This is the same claim in `cargo test`, which is the half that also runs on
//! **Windows**, where the gate does not run at all: the sinks are portable and
//! the gate job is Linux-only, so without these the device-free path would be
//! unproven on the platform the original application is from.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Test runs stand in the repository root, which is where the default import
/// search paths (`../../es/`, `../es/`, `es/`) and `assets/main.mr` make sense.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .expect("the repository root")
}

/// The sibling front end, found beside the test binary.
///
/// `CARGO_BIN_EXE_*` is only set for binaries of *this* package, and the CLI
/// belongs to another one, so the path is derived instead. A `-p engine-sim-play`
/// run does not build the CLI, and there is nothing to compare against then;
/// `cargo test --all-targets` from the workspace root -- what CI runs -- builds
/// every binary and this finds it.
fn cli_binary() -> Option<PathBuf> {
    let name = if cfg!(windows) {
        "engine-sim-cli.exe"
    } else {
        "engine-sim-cli"
    };

    let path = std::env::current_exe().ok()?.parent()?.parent()?.join(name);

    if path.is_file() {
        Some(path)
    } else {
        eprintln!(
            "skipping: {} is not built; run `cargo test --all-targets` from `rust/`",
            path.display()
        );
        None
    }
}

fn run(binary: &Path, arguments: &[&str]) -> Output {
    Command::new(binary)
        .args(arguments)
        .current_dir(repo_root())
        .output()
        .expect("the binary runs")
}

fn play(arguments: &[&str]) -> Output {
    run(Path::new(env!("CARGO_BIN_EXE_engine-sim-play")), arguments)
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A scratch path under the system temporary directory, unique per test.
fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("engine-sim-play-{}-{}", std::process::id(), name))
}

const SCRIPT: &str = "assets/main.mr";
const SECONDS: &str = "0.2";

/// The whole point of the crate: a different front end, the same sample stream.
#[test]
fn the_null_device_writes_the_cli_s_bytes() {
    let Some(cli) = cli_binary() else {
        return;
    };

    let reference = scratch("null-cli.wav");
    let rendered = scratch("null-play.wav");

    let reference_run = run(
        &cli,
        &[
            SCRIPT,
            "--quiet",
            "--seconds",
            SECONDS,
            "--wav",
            reference.to_str().unwrap(),
        ],
    );
    let rendered_run = play(&[
        "--null-device",
        SCRIPT,
        "--quiet",
        "--seconds",
        SECONDS,
        "--wav",
        rendered.to_str().unwrap(),
    ]);

    assert!(reference_run.status.success(), "{}", stderr(&reference_run));
    assert!(rendered_run.status.success(), "{}", stderr(&rendered_run));

    let expected = std::fs::read(&reference).expect("the CLI's wave file");
    let actual = std::fs::read(&rendered).expect("the player's wave file");

    assert_eq!(
        expected.len(),
        actual.len(),
        "{} bytes from the CLI against {} from the player",
        expected.len(),
        actual.len()
    );
    assert!(
        expected == actual,
        "the two front ends wrote different bytes"
    );

    let _ = std::fs::remove_file(&reference);
    let _ = std::fs::remove_file(&rendered);
}

/// `--pacing` decides *when* a block is handed on, never what is in it -- and a
/// block that arrives late is counted rather than lost, which is why a paced run
/// still has to match to the byte.
#[test]
fn pacing_changes_the_clock_not_the_samples() {
    let Some(cli) = cli_binary() else {
        return;
    };

    let reference = scratch("paced-cli.wav");
    let rendered = scratch("paced-play.wav");

    let reference_run = run(
        &cli,
        &[
            SCRIPT,
            "--quiet",
            "--seconds",
            SECONDS,
            "--wav",
            reference.to_str().unwrap(),
        ],
    );
    let rendered_run = play(&[
        "--pacing",
        SCRIPT,
        "--quiet",
        "--seconds",
        SECONDS,
        "--wav",
        rendered.to_str().unwrap(),
    ]);

    assert!(reference_run.status.success(), "{}", stderr(&reference_run));
    assert!(rendered_run.status.success(), "{}", stderr(&rendered_run));

    let expected = std::fs::read(&reference).expect("the CLI's wave file");
    let actual = std::fs::read(&rendered).expect("the paced wave file");

    assert!(expected == actual, "pacing changed the samples");

    // Reported, never asserted: the numbers describe the machine. The line's
    // existence is the contract.
    let report = stderr(&rendered_run);
    let line = report
        .lines()
        .find(|line| line.starts_with("pacing,"))
        .expect("--pacing prints its report");

    assert!(
        line.split(',').count() == 8,
        "the report is frames, wall, engine seconds, rate, late blocks, blocks and \
         latency: {}",
        line
    );

    let _ = std::fs::remove_file(&reference);
    let _ = std::fs::remove_file(&rendered);
}

/// A build without the sound card has to say so rather than pick a default that
/// silently throws the audio away.
#[test]
fn no_sink_is_refused_with_a_list_of_them() {
    let output = play(&[SCRIPT, "--seconds", SECONDS]);

    assert!(!output.status.success(), "a run with no sink does not pass");
    assert!(
        stderr(&output).contains("--null-device"),
        "{}",
        stderr(&output)
    );
    assert!(stderr(&output).contains("--pacing"), "{}", stderr(&output));
}

/// `--keys` needs a terminal; without one it must fail with something a person
/// can act on, not a bare ioctl error.
#[test]
fn keys_without_a_terminal_says_so() {
    let output = Command::new(env!("CARGO_BIN_EXE_engine-sim-play"))
        .args(["--null-device", "--keys", SCRIPT, "--seconds", SECONDS])
        .current_dir(repo_root())
        .stdin(std::process::Stdio::null())
        .output()
        .expect("the binary runs");

    // A CI runner has no terminal either, which is the case being pinned; on a
    // developer's machine with one, the run would succeed and there is nothing
    // to assert, so only the failing case is checked.
    if output.status.success() {
        return;
    }

    assert!(stderr(&output).contains("terminal"), "{}", stderr(&output));
}

#[test]
fn help_prints_player_and_shared_options() {
    let output = play(&["--help"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(out.contains("--null-device"), "{out}");
    assert!(out.contains("--pacing"), "{out}");
    assert!(out.contains("--throttle"), "{out}");
}

#[test]
fn pacing_and_device_are_mutually_exclusive() {
    let output = play(&["--pacing", "--device", SCRIPT, "--seconds", SECONDS]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("--pacing and --device"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn null_device_csv_matches_cli_csv() {
    let Some(cli) = cli_binary() else {
        return;
    };
    let cli_csv = scratch("cli.csv");
    let play_csv = scratch("play.csv");

    let a = run(
        &cli,
        &[
            SCRIPT,
            "--quiet",
            "--seconds",
            SECONDS,
            "--csv",
            cli_csv.to_str().unwrap(),
        ],
    );
    let b = play(&[
        "--null-device",
        SCRIPT,
        "--quiet",
        "--seconds",
        SECONDS,
        "--csv",
        play_csv.to_str().unwrap(),
    ]);
    assert!(a.status.success(), "{}", stderr(&a));
    assert!(b.status.success(), "{}", stderr(&b));

    assert_eq!(
        std::fs::read_to_string(&cli_csv).unwrap(),
        std::fs::read_to_string(&play_csv).unwrap()
    );
    let _ = std::fs::remove_file(&cli_csv);
    let _ = std::fs::remove_file(&play_csv);
}

#[test]
fn export_failure_returns_failure_after_a_null_device_run_without_partial_files() {
    let dir = std::env::temp_dir().join(format!(
        "engine-sim-play-export-error-{}",
        std::process::id()
    ));
    std::fs::create_dir(&dir).unwrap();
    let target = dir.join("directory.wav");
    std::fs::create_dir(&target).unwrap();
    let output = play(&[
        "assets/main.mr",
        "--null-device",
        "--seconds",
        "0.01",
        "--wav",
        target.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("could not write"));
    assert!(target.is_dir());
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn frame_guard_exhaustion_is_not_a_successful_run() {
    let output = play(&[
        "--null-device",
        "rust/crates/engine-sim-script/tests/fixtures/publication/before.mr",
        "--search",
        "es",
        "--seconds",
        "0.001",
    ]);
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("frame limit"));
}

#[test]
fn keys_flag_rejects_non_terminal_stdin() {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_engine-sim-play"));
    cmd.current_dir(repo_root());
    cmd.args([
        "--null-device",
        "--keys",
        SCRIPT,
        "--search",
        "es",
        "--search",
        "assets",
        "--seconds",
        "0.05",
    ]);
    cmd.stdin(std::process::Stdio::piped());
    let output = cmd.output().unwrap();
    assert!(!output.status.success());
    let err = stderr(&output);
    assert!(
        err.contains("--keys needs an interactive terminal"),
        "unexpected stderr: {err}"
    );
}

#[test]
fn device_flag_without_alsa_feature_explains_rebuild() {
    let output = play(&[
        "--device",
        SCRIPT,
        "--search",
        "es",
        "--search",
        "assets",
        "--seconds",
        "0.05",
    ]);
    if cfg!(not(feature = "alsa")) {
        assert!(!output.status.success());
        assert!(
            stderr(&output).contains("rebuild with --features alsa"),
            "{}",
            stderr(&output)
        );
    }
}

#[test]
fn app_state_succeeds_without_sink_flag() {
    let output = play(&[
        SCRIPT,
        "--search",
        "es",
        "--search",
        "assets",
        "--app-state",
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(out.contains("start_fullscreen"), "{out}");
    assert!(out.contains("power_units"), "{out}");
}

#[test]
fn null_device_and_device_are_mutually_exclusive() {
    let output = play(&["--null-device", "--device", SCRIPT, "--seconds", SECONDS]);
    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("--null-device and --device"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn app_state_accepts_player_flags_and_help_prefers_player_usage() {
    let output = play(&[
        "--null-device",
        SCRIPT,
        "--search",
        "es",
        "--search",
        "assets",
        "--app-state",
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    let out = String::from_utf8_lossy(&output.stdout);
    assert!(out.contains("start_fullscreen"), "{out}");

    let help = play(&["--app-state", "--help"]);
    assert!(help.status.success(), "{}", stderr(&help));
    let help_out = String::from_utf8_lossy(&help.stdout);
    assert!(help_out.contains("--null-device"), "{help_out}");
    assert!(help_out.contains("usage: engine-sim-play"), "{help_out}");
}

//! The shell's contract with the command line's options.
//!
//! The shell parses the same `Options` the command line does and then runs its
//! own loop, so an option can be accepted, listed in `--help`, and quietly do
//! nothing -- which is what happened to `--wav`, `--csv`, `--quiet`, `--timing`
//! and `--app-state` before this file existed. These tests run the binary: what
//! a user gets is the subject, not what a function returns.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Test runs stand in the repository root, where `assets/main.mr` and the `es/`
/// import tree resolve from the default search paths.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .expect("the repository root")
}

fn run(arguments: &[&str]) -> Output {
    let mut full = vec![
        "assets/main.mr",
        "--search",
        "es",
        "--search",
        "assets",
        // Twelve frames: 0.2 s at 60 fps, so `--frames` and `--seconds` agree
        // and the run ends on the twelfth frame rather than the seventh.
        "--headless",
        "--seconds",
        "0.2",
        "--frames",
        "12",
    ];
    full.extend_from_slice(arguments);

    Command::new(env!("CARGO_BIN_EXE_engine-sim-shell"))
        .args(&full)
        .current_dir(repo_root())
        .output()
        .expect("the binary runs")
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

/// A scratch path under the system temporary directory, unique per test.
fn scratch(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "engine-sim-shell-options-{}-{}",
        std::process::id(),
        name
    ))
}

/// The report is on stdout, and it says what the run did.
#[test]
fn a_headless_run_reports() {
    let frame = scratch("report.ppm");
    let output = run(&["--out", frame.to_str().unwrap()]);

    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("engine    "), "{}", text);
    assert!(text.contains("rpm       "), "{}", text);
    // The count is the loop's, not the command line's -- a run ends when its
    // engine time is spent -- so this pins the line, not the number.
    let rendered = text
        .lines()
        .find(|line| line.starts_with("rendered "))
        .expect("the report says how many frames it drew");
    assert!(rendered.contains("frame(s) of 960x540"), "{}", rendered);
    assert!(!rendered.starts_with("rendered 0 "), "{}", rendered);
    assert!(frame.exists(), "the frame was written");
}

/// `--quiet` is "nothing on stdout", and the frame is still written.
#[test]
fn quiet_says_nothing() {
    let frame = scratch("quiet.ppm");
    let output = run(&["--out", frame.to_str().unwrap(), "--quiet"]);

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stdout(&output), "", "quiet printed a report");
    assert!(frame.exists(), "the frame was written anyway");
}

/// `--timing` is one line on stderr, and it does not disturb the report.
#[test]
fn timing_goes_to_stderr() {
    let frame = scratch("timing.ppm");
    let output = run(&["--out", frame.to_str().unwrap(), "--timing"]);

    assert!(output.status.success(), "{}", stderr(&output));

    let line = stderr(&output)
        .lines()
        .find(|line| line.starts_with("timing,"))
        .expect("a timing line on stderr")
        .to_string();
    assert_eq!(line.split(',').count(), 4, "{line}");
    assert!(
        stdout(&output).contains("engine    "),
        "{}",
        stdout(&output)
    );
}

/// `--csv` and `--wav` write the files they name, and the report says so.
#[test]
fn the_files_it_names_exist() {
    let frame = scratch("files.ppm");
    let wave = scratch("files.wav");
    let csv = scratch("files.csv");
    let output = run(&[
        "--out",
        frame.to_str().unwrap(),
        "--wav",
        wave.to_str().unwrap(),
        "--csv",
        csv.to_str().unwrap(),
    ]);

    assert!(output.status.success(), "{}", stderr(&output));

    let bytes = std::fs::read(&wave).expect("the wave file was written");
    assert_eq!(&bytes[0..4], b"RIFF");

    let rows = std::fs::read_to_string(&csv).expect("the csv was written");
    assert!(rows.starts_with("frame,time_s,rpm,"), "{}", rows);
    assert!(rows.lines().count() > 1, "{}", rows);

    let text = stdout(&output);
    assert!(text.contains("wrote"), "{}", text);
}

/// `--app-state` is answered without a window and without an engine: the same
/// lines the command line prints, from the same code.
#[test]
fn app_state_is_answered_without_a_window() {
    let output = Command::new(env!("CARGO_BIN_EXE_engine-sim-shell"))
        .args([
            "assets/main.mr",
            "--search",
            "es",
            "--search",
            "assets",
            "--app-state",
        ])
        .current_dir(repo_root())
        .output()
        .expect("the binary runs");

    assert!(output.status.success(), "{}", stderr(&output));
    let text = stdout(&output);
    assert_eq!(text.lines().count(), 17, "{}", text);
    assert!(text.contains("power_units\thp"), "{}", text);
}

#[test]
fn still_and_text_render_without_engine() {
    let still = scratch("still.ppm");
    let output = Command::new(env!("CARGO_BIN_EXE_engine-sim-shell"))
        .args(["--still", still.to_str().unwrap(), "--text", "80"])
        .current_dir(repo_root())
        .output()
        .expect("the binary runs");

    assert!(output.status.success(), "{}", stderr(&output));
    assert!(still.exists(), "still PPM written");
    let bytes = std::fs::read(&still).unwrap();
    assert!(bytes.starts_with(b"P6\n960 540\n255\n"));
    let ascii = stdout(&output);
    assert!(!ascii.is_empty() && ascii.lines().count() > 5);
    let _ = std::fs::remove_file(&still);
}

#[test]
fn every_flag_writes_numbered_frames_and_selftest_reports() {
    let stem = scratch("every.ppm");
    let output = run(&["--every", "--out", stem.to_str().unwrap()]);
    assert!(output.status.success(), "{}", stderr(&output));

    let base = stem.to_str().unwrap().strip_suffix(".ppm").unwrap();
    let frame0 = PathBuf::from(format!("{base}-0000.ppm"));
    let frame10 = PathBuf::from(format!("{base}-0010.ppm"));
    assert!(
        frame0.exists() && frame10.exists(),
        "numbered frames missing"
    );
    for i in 0..12 {
        let _ = std::fs::remove_file(format!("{base}-{i:04}.ppm"));
    }

    let selftest = Command::new(env!("CARGO_BIN_EXE_engine-sim-shell"))
        .args(["--selftest"])
        .current_dir(repo_root())
        .output()
        .expect("selftest runs");
    assert!(
        stdout(&selftest).contains("renderer  ok"),
        "{}",
        stdout(&selftest)
    );
    #[cfg(not(windows))]
    {
        assert!(selftest.status.success(), "{}", stderr(&selftest));
        assert!(stdout(&selftest).contains("sound     n/a"));
        assert!(stdout(&selftest).contains("window    n/a"));
    }
}

#[test]
fn invalid_shell_option_combinations_fail_with_context() {
    let no_frames = Command::new(env!("CARGO_BIN_EXE_engine-sim-shell"))
        .args(["assets/main.mr", "--headless"])
        .current_dir(repo_root())
        .output()
        .unwrap();
    assert!(!no_frames.status.success());
    assert!(stderr(&no_frames).contains("--headless needs --frames"));

    let hold_windowed = Command::new(env!("CARGO_BIN_EXE_engine-sim-shell"))
        .args(["assets/main.mr", "--hold", "S"])
        .current_dir(repo_root())
        .output()
        .unwrap();
    assert!(!hold_windowed.status.success());
    assert!(stderr(&hold_windowed).contains("--hold is for a --headless run"));

    let tiny = Command::new(env!("CARGO_BIN_EXE_engine-sim-shell"))
        .args(["--still", "x.ppm", "--width", "32"])
        .current_dir(repo_root())
        .output()
        .unwrap();
    assert!(!tiny.status.success());
    assert!(stderr(&tiny).contains("64x64"));
}

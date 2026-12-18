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
    #[cfg(windows)]
    {
        assert!(selftest.status.success(), "{}", stderr(&selftest));
        assert!(stdout(&selftest).contains("window    ok"));
        let out = stdout(&selftest);
        assert!(
            out.contains("sound     ok") || out.contains("sound     FAILED"),
            "{out}"
        );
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

#[test]
fn image_limit_does_not_freeze_the_held_key_schedule_for_the_rest_of_the_run() {
    let frame = scratch("control-cap.ppm");
    let csv = scratch("control-cap.csv");
    let output = run(&[
        "--frames",
        "1",
        "--hold",
        "S@0:0.02,R@0:0.02",
        "--out",
        frame.to_str().unwrap(),
        "--csv",
        csv.to_str().unwrap(),
    ]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(stdout(&output).contains("rendered 1 frame(s)"));
    let text = std::fs::read_to_string(&csv).unwrap();
    let throttle: Vec<f64> = text
        .lines()
        .skip(1)
        .map(|line| line.split(',').nth(5).unwrap().parse().unwrap())
        .collect();
    assert!(throttle.len() > 3);
    assert!(throttle[0] < 1.0);
    // CSV reports the plate, where 1 is closed, not the speed-control target.
    assert!(
        *throttle.last().unwrap() > 0.99,
        "schedule release must outlive image budget: {throttle:?}"
    );
    std::fs::remove_file(frame).unwrap();
    std::fs::remove_file(csv).unwrap();
}

/// Invalid dimensions must fail before a script is loaded or an output is opened.
#[test]
fn invalid_dimensions_report_an_error_without_creating_output() {
    let path = scratch("invalid-dimensions.ppm");
    for mode in ["--still", "--headless", "--selftest"] {
        let mut command = Command::new(env!("CARGO_BIN_EXE_engine-sim-shell"));
        command.args(["--width", &usize::MAX.to_string(), "--height", "64", mode]);
        match mode {
            "--still" => {
                command.arg(&path);
            }
            "--headless" => {
                command.args(["--frames", "1", "--out"]).arg(&path);
            }
            _ => {}
        }
        let output = command.output().expect("binary runs");
        assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
        assert!(stderr(&output).contains("frame dimensions are not representable"));
        assert!(!path.exists());
    }
}

#[test]
fn failed_headless_images_fail_the_run_once_without_success_report() {
    // A regular file cannot be used as an output directory, on any host.
    let parent = scratch("not-a-directory");
    std::fs::write(&parent, b"sentinel").unwrap();
    let path = parent.join("frame.ppm");
    let wav = scratch("image-failure.wav");
    let csv = scratch("image-failure.csv");
    std::fs::write(&wav, b"existing wav").unwrap();
    std::fs::write(&csv, b"existing csv").unwrap();
    for every in [false, true] {
        let mut arguments = vec![
            "--out",
            path.to_str().unwrap(),
            "--wav",
            wav.to_str().unwrap(),
            "--csv",
            csv.to_str().unwrap(),
        ];
        if every {
            arguments.push("--every");
        }
        let output = run(&arguments);
        assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
        assert_eq!(stderr(&output).matches("engine-sim-shell:").count(), 1);
        assert!(stderr(&output).contains(parent.to_str().unwrap()));
        assert!(!stdout(&output).contains("rendered 12 frame(s)"));
    }
    assert_eq!(std::fs::read(&parent).unwrap(), b"sentinel");
    assert_eq!(std::fs::read(&wav).unwrap(), b"existing wav");
    assert_eq!(std::fs::read(&csv).unwrap(), b"existing csv");
    std::fs::remove_file(parent).unwrap();
    std::fs::remove_file(wav).unwrap();
    std::fs::remove_file(csv).unwrap();
}

#[test]
fn headless_frame_guard_exhaustion_fails_before_audio_export() {
    let image = scratch("guard.ppm");
    let wav = scratch("guard.wav");
    std::fs::write(&wav, b"existing output").unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_engine-sim-shell"))
        .args([
            "rust/crates/engine-sim-script/tests/fixtures/publication/before.mr",
            "--search",
            "es",
            "--seconds",
            "0.001",
            "--headless",
            "--frames",
            "1",
            "--out",
            image.to_str().unwrap(),
            "--wav",
            wav.to_str().unwrap(),
        ])
        .current_dir(repo_root())
        .output()
        .unwrap();
    let bytes = std::fs::read(&wav).unwrap();
    std::fs::remove_file(wav).unwrap();
    std::fs::remove_file(image).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("frame limit"));
    assert_eq!(bytes, b"existing output");
}

#[test]
fn headless_every_renders_distinct_topologies_and_advances_pixels() {
    let trx_wrapper = scratch("topo-trx-entry.mr");
    std::fs::write(
        &trx_wrapper,
        "import \"engine_sim.mr\"\nimport \"engines/atg-video-1/01_honda_trx520.mr\"\nmain()\n",
    )
    .unwrap();
    let rad_wrapper = scratch("topo-rad5-entry.mr");
    std::fs::write(
        &rad_wrapper,
        "import \"engine_sim.mr\"\nimport \"engines/atg-video-1/08_radial_5.mr\"\nmain()\n",
    )
    .unwrap();

    let scripts = [
        ("main", PathBuf::from("assets/main.mr")),
        ("trx", trx_wrapper.clone()),
        ("rad5", rad_wrapper.clone()),
    ];
    let mut first_frames = Vec::new();
    for (tag, script) in scripts {
        let stem = scratch(&format!("topo-{tag}.ppm"));
        let base = stem.to_str().unwrap().strip_suffix(".ppm").unwrap();
        let f0 = PathBuf::from(format!("{base}-0000.ppm"));
        let f5 = PathBuf::from(format!("{base}-0005.ppm"));
        let _ = std::fs::remove_file(&f0);
        let _ = std::fs::remove_file(&f5);

        let output = Command::new(env!("CARGO_BIN_EXE_engine-sim-shell"))
            .args([
                script.to_str().unwrap(),
                "--search",
                "es",
                "--search",
                "assets",
                "--headless",
                "--seconds",
                "0.12",
                "--frames",
                "6",
                "--every",
                "--hold",
                "S@0:0.15",
                "--out",
                stem.to_str().unwrap(),
            ])
            .current_dir(repo_root())
            .output()
            .unwrap();
        assert!(output.status.success(), "{tag}: {}", stderr(&output));
        let b0 = std::fs::read(&f0).unwrap();
        let b5 = std::fs::read(&f5).unwrap();
        assert_ne!(
            b0, b5,
            "{tag} frame 0 and frame 5 must differ under starter"
        );
        first_frames.push((tag, b0));

        for idx in 0..6 {
            let _ = std::fs::remove_file(format!("{base}-{idx:04}.ppm"));
        }
    }
    let _ = std::fs::remove_file(&trx_wrapper);
    let _ = std::fs::remove_file(&rad_wrapper);
    assert_ne!(first_frames[0].1, first_frames[1].1);
    assert_ne!(first_frames[1].1, first_frames[2].1);
    assert_ne!(first_frames[0].1, first_frames[2].1);
}

#[test]
fn standalone_i4_scripts_run_directly_and_completed_sweep_reports_peaks() {
    for script in [
        "assets/engines/atg-video-1/04_hayabusa.mr",
        "assets/engines/atg-video-1/05_honda_vtec.mr",
    ] {
        let out_ppm = scratch("direct-i4.ppm");
        let output = Command::new(env!("CARGO_BIN_EXE_engine-sim-shell"))
            .args([
                script,
                "--search",
                "es",
                "--search",
                "assets",
                "--headless",
                "--seconds",
                "0.5",
                "--frames",
                "10",
                "--hold",
                "S@0:0.4,R@0.3:",
                "--out",
                out_ppm.to_str().unwrap(),
            ])
            .current_dir(repo_root())
            .output()
            .unwrap();
        let _ = std::fs::remove_file(&out_ppm);
        assert!(output.status.success(), "{script}: {}", stderr(&output));
        let summary = stdout(&output);
        assert!(
            summary.contains("layout    1 banks, 4 cylinders, 2 exhaust system(s)"),
            "{summary}"
        );
    }

    // 02_kohler_ch750 has a 3600 rpm redline: an 8 s sweep crosses redline,
    // auto-disengages the dyno, and still prints the captured peaks.
    let sweep_ppm = scratch("sweep-complete.ppm");
    let output = Command::new(env!("CARGO_BIN_EXE_engine-sim-shell"))
        .args([
            "assets/engines/atg-video-1/02_kohler_ch750.mr",
            "--search",
            "es",
            "--search",
            "assets",
            "--headless",
            "--seconds",
            "8",
            "--frames",
            "600",
            "--hold",
            "S@0:0.8,D@1.0:,R@1.0:",
            "--out",
            sweep_ppm.to_str().unwrap(),
        ])
        .current_dir(repo_root())
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&sweep_ppm);
    assert!(output.status.success(), "{}", stderr(&output));
    let summary = stdout(&output);
    assert!(
        summary.contains("dyno      sweep complete: peak "),
        "completed sweep should preserve peaks after redline release: {summary}"
    );
}

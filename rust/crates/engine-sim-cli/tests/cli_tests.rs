//! The command line's own contract: what it accepts, what it refuses, and that a
//! run writes the audio it says it wrote.
//!
//! The physics underneath has its own gates -- `run_script_parity.sh` compares it
//! with the C++ original line for line -- so nothing here re-tests the simulation.
//! These tests pin the executable: the options, the errors, the wave file's shape,
//! and the one behaviour that is easy to lose silently, that a script's engine
//! actually runs once the starter is released.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

/// Test runs stand in the repository root, which is where the default import
/// search paths (`../../es/`, `../es/`, `es/`) and `assets/main.mr` make sense.
fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .expect("the repository root")
}

fn run(arguments: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_engine-sim-cli"))
        .args(arguments)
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

/// A scratch path under the system temporary directory, unique per call.
fn scratch(name: &str) -> PathBuf {
    static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let pid = std::process::id();
    std::env::temp_dir().join(format!("engine-sim-cli-{pid}-{id}-{name}"))
}

/// The summary's `rpm <min> to <max> (final <final>)` line, as a number.
fn final_rpm(summary: &str) -> f64 {
    let line = summary
        .lines()
        .find(|line| line.starts_with("rpm "))
        .expect("the summary reports the rpm");

    line.rsplit_once("(final ")
        .and_then(|(_, rest)| rest.trim_end_matches(')').parse().ok())
        .expect("the rpm line ends with the final speed")
}

#[test]
fn help_says_what_the_options_are() {
    let output = run(&["--help"]);

    assert!(output.status.success(), "--help exits cleanly");
    assert!(stdout(&output).contains("usage: engine-sim-cli"));
    assert!(stdout(&output).contains("--throttle"));
    assert!(stdout(&output).contains("--seconds"));
}

#[test]
fn a_run_without_a_script_is_refused() {
    let output = run(&[]);

    assert!(!output.status.success());
    assert!(stderr(&output).contains("no script given"));
}

#[test]
fn an_unknown_option_is_refused() {
    let output = run(&["--nonsense"]);

    assert!(!output.status.success());
    assert!(stderr(&output).contains("unknown option `--nonsense`"));
}

#[test]
fn a_throttle_outside_the_range_is_refused() {
    let output = run(&["assets/main.mr", "--throttle", "1.5"]);

    assert!(!output.status.success());
    assert!(stderr(&output).contains("--throttle is a position from 0 to 1"));
}

#[test]
fn a_gear_the_transmission_does_not_have_is_refused() {
    // The default transmission has six gears, so 99 is out of range; the check
    // happens after the script builds an engine, which is the only way to know.
    let output = run(&["assets/main.mr", "--gear", "99", "--seconds", "0.01"]);

    assert!(!output.status.success());
    assert!(stderr(&output).contains("--gear is 0 to 6"));
}

/// `--quiet` means "nothing on stdout", not "nothing happens": the files are
/// still written and the timing line still reaches stderr, which is what
/// `measure_performance.sh` reads while it renders to `/dev/null`.
#[test]
fn quiet_prints_nothing_and_still_writes() {
    let wave = scratch("quiet.wav");
    let output = run(&[
        "assets/main.mr",
        "--seconds",
        "0.1",
        "--wav",
        wave.to_str().unwrap(),
        "--quiet",
    ]);

    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stdout(&output), "", "quiet printed a report");
    let bytes = std::fs::read(&wave).expect("the wave file was written anyway");
    assert_eq!(&bytes[0..4], b"RIFF");
}

/// `--timing` is one comma-separated line on *stderr* -- four fields, the third
/// the number of samples -- so a reader can take it without the prose around it.
#[test]
fn timing_is_one_line_on_stderr() {
    let output = run(&["assets/main.mr", "--seconds", "0.1", "--timing"]);

    assert!(output.status.success(), "{}", stderr(&output));

    let line = stderr(&output)
        .lines()
        .find(|line| line.starts_with("timing,"))
        .expect("a timing line on stderr")
        .to_string();
    let fields: Vec<&str> = line.split(',').collect();
    assert_eq!(fields.len(), 4, "{line}");
    let samples: usize = fields[2].parse().expect("the sample count is a number");
    assert!(samples > 0, "{line}");
    assert!(fields[3].parse::<f64>().is_ok(), "{line}");

    // And the report is still on stdout, because the line went to stderr.
    assert!(
        stdout(&output).contains("engine    "),
        "{}",
        stdout(&output)
    );
}

/// `--app-state` is a question about the script, not a run: it prints the
/// configured units and colours and exits, without an engine or a wave file.
#[test]
fn app_state_answers_and_exits() {
    let output = run(&["assets/main.mr", "--app-state"]);

    assert!(output.status.success(), "{}", stderr(&output));

    let text = stdout(&output);
    assert_eq!(text.lines().count(), 17, "{}", text);
    assert!(text.contains("power_units\thp"), "{}", text);
    assert!(text.contains("color_background\t"), "{}", text);
    assert!(!text.contains("engine    "), "it ran the engine: {}", text);
}

/// The dyno line says what the dynamometer was doing, in words rather than a
/// number that would read as zero when nobody engaged it. The command line can
/// only hold a speed, so that is what this pins; the shell can also sweep it and
/// passes its own state to `summary_of`.
#[test]
fn the_dyno_line_says_what_the_dyno_was_doing() {
    let held = run(&["assets/main.mr", "--dyno", "3000", "--seconds", "0.2"]);
    assert!(held.status.success(), "{}", stderr(&held));

    let text = stdout(&held);
    let line = text
        .lines()
        .find(|line| line.starts_with("dyno "))
        .expect("the summary has a dyno line");
    assert!(line.contains("holding 3000 rpm"), "{line}");
    assert!(line.contains("peak") && line.contains("final"), "{line}");

    let off = run(&["assets/main.mr", "--seconds", "0.2"]);
    assert!(off.status.success(), "{}", stderr(&off));
    assert!(
        stdout(&off).contains("dyno      not engaged"),
        "{}",
        stdout(&off)
    );
}

#[test]
fn a_run_writes_a_wave_file_of_the_length_it_simulated() {
    let wave = scratch("run.wav");
    let csv = scratch("run.csv");

    let output = run(&[
        "assets/main.mr",
        "--seconds",
        "0.2",
        "--wav",
        wave.to_str().unwrap(),
        "--csv",
        csv.to_str().unwrap(),
    ]);

    assert!(output.status.success(), "{}", stderr(&output));

    let text = stdout(&output);
    let samples: usize = text
        .lines()
        .find(|line| line.starts_with("audio "))
        .and_then(|line| line.split_whitespace().nth(1))
        .and_then(|count| count.parse().ok())
        .expect("the summary counts the samples");

    assert!(
        samples >= 8820 && samples <= 8820 + 441,
        "0.2 s of audio, not {} samples",
        samples
    );

    let bytes = std::fs::read(&wave).expect("the wave file was written");

    assert_eq!(&bytes[0..4], b"RIFF");
    assert_eq!(&bytes[8..12], b"WAVE");
    assert_eq!(&bytes[12..16], b"fmt ");
    assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 1, "mono");
    assert_eq!(
        u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]),
        44100
    );
    assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 16, "16-bit");
    assert_eq!(
        u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize,
        samples * 2,
        "the data block is one 16-bit sample per sample"
    );
    assert_eq!(bytes.len(), 44 + samples * 2);

    let rows = std::fs::read_to_string(&csv).expect("the csv was written");
    let lines: Vec<&str> = rows.lines().collect();

    assert_eq!(
        lines[0],
        "frame,time_s,rpm,vehicle_kmh,crank_rad_s,throttle,dyno_torque_nm,dyno_power_w,\
exhaust_pa,chamber0_pa,audio_samples"
    );
    assert!(lines.len() > 2, "one row per frame");

    let _ = std::fs::remove_file(wave);
    let _ = std::fs::remove_file(csv);
}

#[test]
fn the_engine_runs_once_the_starter_is_released() {
    // The ignition module is built disabled -- the application's `A` key is what
    // turns it on -- so a run without it compresses and never fires. This is the
    // difference between a wave file of an engine and a wave file of a starter
    // motor, and it is invisible in any single frame.
    let running = run(&[
        "assets/main.mr",
        "--seconds",
        "1.5",
        "--starter",
        "0.3",
        "--throttle",
        "1",
    ]);

    assert!(running.status.success(), "{}", stderr(&running));

    // Wide open at 1.5 s, with the starter gone after 0.3 s, the engine is far
    // past the speed the starter could have given it: this is combustion.
    assert!(
        final_rpm(&stdout(&running)) > 1500.0,
        "the engine revs after the starter lets go: {}",
        stdout(&running)
    );

    let dead = run(&[
        "assets/main.mr",
        "--seconds",
        "1.5",
        "--starter",
        "0.3",
        "--throttle",
        "1",
        "--no-ignition",
    ]);

    assert!(dead.status.success(), "{}", stderr(&dead));

    // Without a spark the engine can only spin down from the starter's own speed
    // (`starter_speed`, 500 rpm on this engine), so anything near idle is ignition
    // rather than compression -- 162 rpm and falling here.
    assert!(
        final_rpm(&stdout(&dead)) < 500.0,
        "an engine with no spark never reaches idle: {}",
        stdout(&dead)
    );
}

#[test]
fn async_and_inline_audio_produce_identical_wav_and_csv_matches_frame_count() {
    let wav_async = scratch("async.wav");
    let wav_inline = scratch("inline.wav");
    let csv = scratch("async-inline.csv");

    let a = run(&[
        "assets/main.mr",
        "--seconds",
        "0.2",
        "--throttle",
        "1.0",
        "--lift",
        "0.1",
        "--wav",
        wav_async.to_str().unwrap(),
        "--csv",
        csv.to_str().unwrap(),
    ]);
    let b = run(&[
        "assets/main.mr",
        "--seconds",
        "0.2",
        "--throttle",
        "1.0",
        "--lift",
        "0.1",
        "--no-async-audio",
        "--wav",
        wav_inline.to_str().unwrap(),
    ]);

    assert!(a.status.success(), "{}", stderr(&a));
    assert!(b.status.success(), "{}", stderr(&b));
    assert_eq!(
        std::fs::read(&wav_async).unwrap(),
        std::fs::read(&wav_inline).unwrap(),
        "--no-async-audio changed rendered WAV bytes"
    );

    let csv_text = std::fs::read_to_string(&csv).unwrap();
    let lines: Vec<&str> = csv_text.lines().collect();
    assert!(lines[0].starts_with("frame,time_s,rpm,vehicle_kmh,crank_rad_s,throttle,"));
    assert_eq!(
        lines.len(),
        12,
        "header + 11 frames covering 0.2s at 60 fps"
    );
    // `--throttle 1.0` opens the linkage (`throttle = 0.0`), then `--lift 0.1` closes it (`1.0`).
    let early_throttle: f64 = lines[2].split(',').nth(5).unwrap().parse().unwrap();
    let late_throttle: f64 = lines
        .last()
        .unwrap()
        .split(',')
        .nth(5)
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        early_throttle < 0.1 && late_throttle > 0.9,
        "{early_throttle} -> {late_throttle}"
    );

    let _ = std::fs::remove_file(&wav_async);
    let _ = std::fs::remove_file(&wav_inline);
    let _ = std::fs::remove_file(&csv);
}

#[test]
fn export_destination_errors_return_failure_without_destroying_other_outputs() {
    let dir = scratch("export-errors");
    std::fs::create_dir(&dir).unwrap();
    let wav = dir.join("valid.wav");
    let csv = dir.join("csv-directory");
    std::fs::create_dir(&csv).unwrap();
    let output = run(&[
        "assets/main.mr",
        "--seconds",
        "0.01",
        "--wav",
        wav.to_str().unwrap(),
        "--csv",
        csv.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("could not write"));
    assert_eq!(&std::fs::read(&wav).unwrap()[..4], b"RIFF");
    assert!(csv.is_dir());
    // The successful WAV remains published even when the independent CSV fails.
    assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 2);
    let absent = dir.join("missing").join("output.wav");
    let output = run(&[
        "assets/main.mr",
        "--seconds",
        "0.01",
        "--wav",
        absent.to_str().unwrap(),
    ]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("could not write"));
    assert!(!absent.exists());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn nonrepresentable_timing_fails_before_loading_the_script() {
    for (flag, value) in [
        ("--seconds", "inf"),
        ("--fps", "inf"),
        ("--seconds", "1e300"),
        ("--fps", "1e300"),
    ] {
        let output = run(&["missing-timing-probe.mr", flag, value]);
        assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
        assert!(stderr(&output).contains("representable sample and frame counts"));
    }
}

#[test]
fn nonfinite_control_options_fail_before_loading_the_script() {
    for flag in ["--shift", "--starter", "--lift", "--dyno"] {
        for value in ["NaN", "inf", "-inf"] {
            let output = run(&["missing-control-probe.mr", flag, value]);
            assert_eq!(output.status.code(), Some(1), "{}", stderr(&output));
            assert!(stderr(&output).contains(&format!("{flag} must be finite")));
        }
    }
}

#[test]
fn exhausting_the_frame_guard_is_an_error_not_a_successful_empty_export() {
    let wav = scratch("frame-limit.wav");
    std::fs::write(&wav, b"existing output").unwrap();
    let output = run(&[
        "rust/crates/engine-sim-script/tests/fixtures/publication/before.mr",
        "--search",
        "es",
        "--seconds",
        "0.001",
        "--wav",
        wav.to_str().unwrap(),
    ]);
    let bytes = std::fs::read(&wav).unwrap();
    std::fs::remove_file(wav).unwrap();
    assert_eq!(output.status.code(), Some(1), "{}", stdout(&output));
    assert!(stderr(&output).contains("frame limit"));
    assert_eq!(bytes, b"existing output");
}

#[test]
fn low_rate_resampling_fails_without_replacing_existing_exports() {
    let script = scratch("low-rate.mr");
    let wav = scratch("low-rate.wav");
    let source = std::fs::read_to_string(repo_root().join("assets/engines/kohler/kohler_ch750.mr"))
        .unwrap()
        .replace(
            "name: \"Kohler CH750\",",
            "name: \"Kohler CH750\", simulation_frequency: 0.5,",
        )
        + "\nset_engine(kohler_ch750())\n";
    std::fs::write(&script, source).unwrap();
    std::fs::write(&wav, b"existing output").unwrap();
    for inline in [false, true] {
        let mut args = vec![
            script.to_str().unwrap(),
            "--search",
            "es",
            "--search",
            "assets",
            "--seconds",
            "0.001",
            "--wav",
            wav.to_str().unwrap(),
        ];
        if inline {
            args.push("--no-async-audio");
        }
        let output = run(&args);
        assert_eq!(output.status.code(), Some(1));
        assert!(stderr(&output).contains("unsupported resampling span"));
        assert_eq!(std::fs::read(&wav).unwrap(), b"existing output");
    }
    std::fs::remove_file(script).unwrap();
    std::fs::remove_file(wav).unwrap();
}

#[test]
fn oversized_frame_count_fails_without_overwriting_audio() {
    let script = scratch("oversized-frame.mr");
    let wav = scratch("oversized-frame.wav");
    let source = std::fs::read_to_string(
        repo_root().join("rust/crates/engine-sim-script/tests/fixtures/publication/before.mr"),
    )
    .unwrap()
    .replace(
        "engine e(name: \"first\")",
        "engine e(name: \"first\", simulation_frequency: 1000000000000000000000000000000.0)",
    );
    std::fs::write(&script, source).unwrap();
    std::fs::write(&wav, b"existing output").unwrap();
    let output = run(&[
        script.to_str().unwrap(),
        "--search",
        "es",
        "--seconds",
        "0.001",
        "--wav",
        wav.to_str().unwrap(),
    ]);
    let bytes = std::fs::read(&wav).unwrap();
    std::fs::remove_file(script).unwrap();
    std::fs::remove_file(wav).unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("step count"));
    assert_eq!(bytes, b"existing output");
}

#[test]
fn gear_shift_drives_vehicle_speed_when_clutch_is_engaged() {
    let csv_gear = scratch("gear1.csv");
    let csv_neutral = scratch("gear0.csv");

    let in_gear = run(&[
        "assets/main.mr",
        "--seconds",
        "0.25",
        "--starter",
        "0.05",
        "--throttle",
        "1.0",
        "--gear",
        "1",
        "--shift",
        "0.05",
        "--clutch",
        "1.0",
        "--csv",
        csv_gear.to_str().unwrap(),
        "--quiet",
    ]);
    let in_neutral = run(&[
        "assets/main.mr",
        "--seconds",
        "0.25",
        "--starter",
        "0.05",
        "--throttle",
        "1.0",
        "--gear",
        "0",
        "--shift",
        "0.05",
        "--clutch",
        "1.0",
        "--csv",
        csv_neutral.to_str().unwrap(),
        "--quiet",
    ]);

    assert!(in_gear.status.success(), "{}", stderr(&in_gear));
    assert!(in_neutral.status.success(), "{}", stderr(&in_neutral));

    let gear_speed: f64 = std::fs::read_to_string(&csv_gear)
        .unwrap()
        .lines()
        .last()
        .unwrap()
        .split(',')
        .nth(3)
        .unwrap()
        .parse()
        .unwrap();
    let neutral_speed: f64 = std::fs::read_to_string(&csv_neutral)
        .unwrap()
        .lines()
        .last()
        .unwrap()
        .split(',')
        .nth(3)
        .unwrap()
        .parse()
        .unwrap();

    assert!(
        gear_speed > 0.1,
        "expected vehicle motion in gear 1, got {gear_speed}"
    );
    assert!(
        neutral_speed.abs() < 1e-6,
        "expected stationary vehicle in neutral, got {neutral_speed}"
    );

    let _ = std::fs::remove_file(csv_gear);
    let _ = std::fs::remove_file(csv_neutral);
}

#[test]
fn quiet_timing_and_written_file_reporting_and_missing_script_error() {
    let wav = scratch("quiet-timing.wav");
    let csv = scratch("reported.csv");

    let quiet = run(&[
        "assets/main.mr",
        "--seconds",
        "0.05",
        "--wav",
        wav.to_str().unwrap(),
        "--quiet",
        "--timing",
    ]);
    assert!(quiet.status.success(), "{}", stderr(&quiet));
    assert_eq!(stdout(&quiet), "");
    assert!(stderr(&quiet).contains("timing,"), "{}", stderr(&quiet));
    assert!(wav.exists());

    let verbose = run(&[
        "assets/main.mr",
        "--seconds",
        "0.05",
        "--wav",
        wav.to_str().unwrap(),
        "--csv",
        csv.to_str().unwrap(),
    ]);
    assert!(verbose.status.success(), "{}", stderr(&verbose));
    let out = stdout(&verbose);
    assert!(
        out.contains("wrote   ") && out.contains("samples)"),
        "{out}"
    );
    assert!(out.contains("rows)"), "{out}");

    let missing = run(&["assets/does-not-exist-option6.mr"]);
    assert!(!missing.status.success());
    assert!(
        stderr(&missing).starts_with("error: "),
        "{}",
        stderr(&missing)
    );

    let _ = std::fs::remove_file(wav);
    let _ = std::fs::remove_file(csv);
}

#[test]
fn standalone_atg_engines_auto_invoke_main_and_dyno_reports_positive_forward_output() {
    for (script, expect_cw) in [
        ("assets/engines/atg-video-1/04_hayabusa.mr", true),
        ("assets/engines/atg-video-1/05_honda_vtec.mr", false),
    ] {
        let csv = scratch("dyno-dir.csv");
        let output = run(&[
            script,
            "--seconds",
            "0.5",
            "--throttle",
            "1",
            "--dyno",
            "3000",
            "--csv",
            csv.to_str().unwrap(),
        ]);
        assert!(output.status.success(), "{script}: {}", stderr(&output));
        let summary = stdout(&output);
        let dyno_line = summary
            .lines()
            .find(|line| line.starts_with("dyno "))
            .expect("summary has dyno line");
        assert!(dyno_line.contains("holding 3000 rpm: peak "), "{dyno_line}");
        assert!(
            !dyno_line.contains("-"),
            "{script} WOT held dyno should produce positive output, got: {dyno_line}"
        );

        let rows = std::fs::read_to_string(&csv).unwrap();
        let last = rows.lines().last().unwrap();
        let cols: Vec<&str> = last.split(',').collect();
        let crank_rad_s: f64 = cols[4].parse().unwrap();
        let torque_nm: f64 = cols[6].parse().unwrap();
        let power_w: f64 = cols[7].parse().unwrap();
        assert!(
            crank_rad_s > 100.0,
            "{script} crank speed magnitude should hold near 314 rad/s, got {crank_rad_s}"
        );
        // If a CW engine spun backwards (CCW), its valves/ignition would run out
        // of phase and dyno output at 3000 rpm would be tiny (~25 Nm / <10 kW)
        // instead of real firing torque (>100 Nm / >30 kW).
        let _ = expect_cw;
        assert!(
            torque_nm > 100.0,
            "{script} positive forward-spin torque: {torque_nm}"
        );
        assert!(
            power_w > 30_000.0,
            "{script} positive forward-spin power: {power_w}"
        );
        let _ = std::fs::remove_file(csv);
    }

    let library_only = run(&["assets/engines/kohler/kohler_ch750.mr", "--seconds", "0.05"]);
    assert!(!library_only.status.success());
    assert!(
        stderr(&library_only).contains("builds no engine"),
        "{}",
        stderr(&library_only)
    );
}

//! Deterministic shell/telemetry/dashboard golden fingerprints and UI layout
//! structural invariants for `engine-sim-shell`.
//!
//! Run `cargo test -p engine-sim-shell --test golden_fingerprints --release`
//! to verify against the committed manifest at
//! `tests/fixtures/golden_fingerprints.tsv`.
//!
//! Intentionally refresh the manifest with:
//! `ENGINE_SIM_RECORD_FINGERPRINTS=1 ENGINE_SIM_RECORD_REASON="..." cargo test -p engine-sim-shell --test golden_fingerprints --release`

use std::fmt::Write as _;
use std::fs;
use std::path::{Path, PathBuf};

use engine_sim_cli::{build, load, search_paths, simulate, Collector, Controller, Options, Row};
use engine_sim_core::Simulator;
use engine_sim_shell::dashboard::Colours;
use engine_sim_shell::telemetry::{Experiments, Pointer};
use engine_sim_shell::{engine_loader, Dashboard, Driven, Framebuffer, History, Readout};

const MANIFEST_REL: &str = "tests/fixtures/golden_fingerprints.tsv";
const SAMPLE_RATE: f64 = 44100.0;
const FPS: f64 = 60.0;
const EPOCH_SECONDS: f64 = 0.75;

#[derive(Clone, Copy)]
struct ScenarioSpec {
    name: &'static str,
    delay_b: bool,
}

const SCENARIOS: [ScenarioSpec; 2] = [
    ScenarioSpec {
        name: "ej25_shell_default",
        delay_b: false,
    },
    ScenarioSpec {
        name: "ej25_shell_delay_b",
        delay_b: true,
    },
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct ManifestRow {
    scenario: String,
    epoch: usize,
    frames: usize,
    steps: usize,
    samples: usize,
    config_sha: String,
    telemetry_sha: String,
    cli_rows_sha: String,
    audio_sha: String,
    final_rpm_bits: u64,
    final_exhaust_kpa_bits: u64,
}

struct ShellCapture {
    driven: Driven,
    base_time: f64,
    starter_until: Option<f64>,
    history: History,
    last_readout: Readout,
    telemetry_hasher: Sha256,
}

impl ShellCapture {
    fn new(driven: Driven, history: History, base_time: f64, starter_until: Option<f64>) -> Self {
        Self {
            driven,
            base_time,
            starter_until,
            history,
            last_readout: Readout::default(),
            telemetry_hasher: Sha256::new(),
        }
    }

    fn record_snapshot(&mut self, sim: &Simulator, local_time: f64, push_history: bool) {
        if let Some(limit) = self.starter_until {
            if local_time >= limit {
                self.driven.starter = false;
            }
        }
        let r = Readout::from_simulator(sim, self.base_time + local_time).driven(self.driven);
        self.history.update_cam_pressures(sim);
        if push_history {
            self.history.push(&r);
        }
        hash_readout(&mut self.telemetry_hasher, &r);
        let (cam_in, cam_ex) = sim.cam_pressure_traces();
        self.telemetry_hasher.update_f64(sim.cam_angle_degrees());
        for &v in cam_in {
            self.telemetry_hasher.update_f64(v);
        }
        for &v in cam_ex {
            self.telemetry_hasher.update_f64(v);
        }
        self.last_readout = r;
    }
}

impl Controller for ShellCapture {
    fn frame(&mut self, sim: &mut Simulator, engine_time: f64) {
        // Multi-epoch runs capture the epoch boundary (`t = base_time`) at the
        // end of the prior epoch, so skip the pre-step `t = 0` frame of later epochs.
        if self.base_time > 0.0 && engine_time == 0.0 {
            return;
        }
        self.record_snapshot(sim, engine_time, true);
    }
}

struct EpochResult {
    row: ManifestRow,
    history: History,
    last_readout: Readout,
    final_rpm: f64,
}

fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .expect("canonicalize repo root")
}

fn manifest_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join(MANIFEST_REL)
}

fn base_options(root: &Path) -> Options {
    let main_script = root.join("assets/main.mr");
    Options {
        script: main_script.to_string_lossy().into_owned(),
        fps: FPS,
        search: vec![
            root.join("es").to_string_lossy().into_owned(),
            root.join("assets").to_string_lossy().into_owned(),
        ],
        async_audio: false,
        ignition: false,
        starter_seconds: 0.0,
        throttle: 0.0,
        dyno: None,
        gear: None,
        clutch: 1.0,
        ..Options::default()
    }
}

fn hash_config(sim: &Simulator, spec: ScenarioSpec) -> String {
    let mut h = Sha256::new();
    h.update_str("assets/main.mr");
    h.update_f64(FPS);
    h.update_f64(SAMPLE_RATE);
    h.update_f64(EPOCH_SECONDS);
    h.update_f64(sim.simulation_frequency);
    h.update_f64(sim.engine.redline);
    let gear_count = sim
        .transmission
        .lock()
        .map(|t| t.gear_ratios.len())
        .unwrap_or(0);
    h.update_u64(gear_count as u64);
    // Intentionally exclude `spec.delay_b` so default vs delay-B parity can be asserted.
    let _ = spec;
    h.finish_hex()
}

fn hash_readout(h: &mut Sha256, r: &Readout) {
    h.update_f64(r.engine_time);
    h.update_u64(u64::from(r.limiter_active));
    h.update_f64(r.rpm);
    h.update_f64(r.redline);
    h.update_f64(r.throttle);
    h.update_f64(r.speed);
    h.update_u64(r.gear_count as u64);
    h.update_f64(r.manifold_pressure);
    h.update_f64(r.intake_afr);
    h.update_f64(r.clutch);
    h.update_f64(r.fuel_used);
    h.update_u64(r.gear as i64 as u64);
    h.update_f64(r.torque);
    h.update_f64(r.power);
    h.update_f64(r.wheel_power);
    h.update_f64(r.absorber_power);
    h.update_f64(r.clutch_heat);
    h.update_f64(r.roller_storage);
    h.update_f64(r.power_balance_error);
    h.update_u64(u64::from(r.rolling_road));
    h.update_f64(r.exhaust_flow);
    h.update_f64(r.exhaust_pressure);
    h.update_f64(r.audio_queue_ms);
    h.update_f64(r.volumetric_efficiency);
    h.update_f64(r.exhaust_temperature);
    h.update_f64(r.intake_flow);
    h.update_f64(r.simulation_frequency);
    h.update_f64(r.fps);
    h.update_u64(u64::from(r.ignition));
    h.update_u64(u64::from(r.starter));
    h.update_u64(u64::from(r.dyno));
    h.update_u64(u64::from(r.dyno_hold));
    h.update_f64(r.dyno_rpm);
}

fn hash_cli_rows(steps: usize, written_samples: usize, engine_time: f64, rows: &[Row]) -> String {
    let mut h = Sha256::new();
    h.update_u64(steps as u64);
    h.update_u64(written_samples as u64);
    h.update_f64(engine_time);
    h.update_u64(rows.len() as u64);
    for row in rows {
        h.update_u64(row.frame as u64);
        h.update_f64(row.time);
        h.update_f64(row.rpm);
        h.update_f64(row.vehicle_speed);
        h.update_f64(row.crank_speed);
        h.update_f64(row.throttle);
        h.update_f64(row.torque);
        h.update_f64(row.power);
        h.update_f64(row.exhaust_pressure);
        h.update_f64(row.chamber_pressure);
        h.update_u64(row.audio_samples as u64);
    }
    h.finish_hex()
}

fn run_scenario(root: &Path, spec: ScenarioSpec) -> (Vec<EpochResult>, Simulator) {
    let base = base_options(root);
    let prepared = engine_loader::prepare_experiment(&base.script, &base, spec.delay_b)
        .unwrap_or_else(|e| panic!("prepare_experiment {} failed: {e}", spec.name));
    let mut sim = prepared.simulator;
    let config_sha = hash_config(&sim, spec);

    // Apply driver startup controls after prepare_experiment (which initializes safely off/neutral).
    sim.engine.ignition.enabled = true;
    sim.set_starter_enabled(true);
    sim.engine.set_speed_control(1.0);
    sim.engine.set_throttle(0.0);

    let mut history = History::for_dashboard(FPS);
    let mut base_time = 0.0f64;
    let mut results = Vec::with_capacity(2);

    for epoch in 0..2 {
        let opts = Options {
            script: prepared.options.script.clone(),
            fps: prepared.options.fps,
            search: prepared.options.search.clone(),
            async_audio: prepared.options.async_audio,
            seconds: EPOCH_SECONDS,
            ignition: true,
            throttle: 1.0,
            starter_seconds: if epoch == 0 { EPOCH_SECONDS } else { 0.0 },
            dyno: None,
            gear: None,
            clutch: 1.0,
            ..Options::default()
        };
        if epoch == 1 {
            sim.set_starter_enabled(false);
        }

        let driven = Driven {
            starter: epoch == 0,
            dyno: false,
            dyno_hold: false,
            dyno_rpm: 0.0,
        };
        let mut capture = ShellCapture::new(
            driven,
            history,
            base_time,
            (epoch == 0).then_some(EPOCH_SECONDS),
        );
        let mut sink = Collector::default();
        let run = simulate(&mut sim, &opts, &mut sink, &mut capture);
        assert!(
            run.rows.len() > 10,
            "scenario {} epoch {} stopped early ({:?}) with {} rows",
            spec.name,
            epoch,
            run.stop_reason,
            run.rows.len()
        );
        capture.record_snapshot(&sim, run.engine_time, true);

        let mut audio_h = Sha256::new();
        for &sample in &sink.samples {
            audio_h.update(&sample.to_le_bytes());
        }

        let final_readout = capture.last_readout;
        let final_rpm = final_readout.rpm;
        history = capture.history;
        base_time += run.engine_time;

        results.push(EpochResult {
            row: ManifestRow {
                scenario: spec.name.to_string(),
                epoch,
                frames: run.rows.len(),
                steps: run.steps,
                samples: sink.samples.len(),
                config_sha: config_sha.clone(),
                telemetry_sha: capture.telemetry_hasher.finish_hex(),
                cli_rows_sha: hash_cli_rows(
                    run.steps,
                    run.written_samples,
                    run.engine_time,
                    &run.rows,
                ),
                audio_sha: audio_h.finish_hex(),
                final_rpm_bits: canonical_f64_bits(final_rpm),
                final_exhaust_kpa_bits: canonical_f64_bits(final_readout.exhaust_pressure),
            },
            history: history.clone(),
            last_readout: final_readout,
            final_rpm,
        });
    }

    (results, sim)
}

fn format_manifest(rows: &[ManifestRow], reason: Option<&str>) -> String {
    let mut out = String::new();
    writeln!(out, "# engine-sim-shell golden fingerprints").unwrap();
    if let Some(r) = reason {
        writeln!(out, "# reason: {r}").unwrap();
    }
    writeln!(
        out,
        "scenario\tepoch\tframes\tsteps\tsamples\tconfig_sha\ttelemetry_sha\tcli_rows_sha\taudio_sha\tfinal_rpm_bits\tfinal_exhaust_kpa_bits"
    )
    .unwrap();
    for r in rows {
        writeln!(
            out,
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:016x}\t{:016x}",
            r.scenario,
            r.epoch,
            r.frames,
            r.steps,
            r.samples,
            r.config_sha,
            r.telemetry_sha,
            r.cli_rows_sha,
            r.audio_sha,
            r.final_rpm_bits,
            r.final_exhaust_kpa_bits
        )
        .unwrap();
    }
    out
}

fn parse_manifest(text: &str) -> Vec<ManifestRow> {
    let mut rows = Vec::new();
    let mut header_seen = false;
    for (idx, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        if !header_seen {
            header_seen = true;
            assert_eq!(
                trimmed,
                "scenario\tepoch\tframes\tsteps\tsamples\tconfig_sha\ttelemetry_sha\tcli_rows_sha\taudio_sha\tfinal_rpm_bits\tfinal_exhaust_kpa_bits"
            );
            continue;
        }
        let cols: Vec<&str> = trimmed.split('\t').collect();
        assert_eq!(
            cols.len(),
            11,
            "manifest line {} has wrong column count",
            idx + 1
        );
        rows.push(ManifestRow {
            scenario: cols[0].to_string(),
            epoch: cols[1].parse().expect("epoch"),
            frames: cols[2].parse().expect("frames"),
            steps: cols[3].parse().expect("steps"),
            samples: cols[4].parse().expect("samples"),
            config_sha: cols[5].to_string(),
            telemetry_sha: cols[6].to_string(),
            cli_rows_sha: cols[7].to_string(),
            audio_sha: cols[8].to_string(),
            final_rpm_bits: u64::from_str_radix(cols[9], 16).expect("final_rpm_bits"),
            final_exhaust_kpa_bits: u64::from_str_radix(cols[10], 16)
                .expect("final_exhaust_kpa_bits"),
        });
    }
    rows
}

fn click(x: i32, y: i32) -> Pointer {
    Pointer {
        x,
        y,
        down: true,
        pressed: true,
        wheel: 0,
    }
}

fn changed_pixel_bounds(
    a: &[u8],
    b: &[u8],
    width: usize,
    height: usize,
) -> Option<(i32, i32, i32, i32)> {
    assert_eq!(a.len(), width * height * 4);
    assert_eq!(b.len(), width * height * 4);
    let mut min_x = i32::MAX;
    let mut min_y = i32::MAX;
    let mut max_x = i32::MIN;
    let mut max_y = i32::MIN;
    for y in 0..height {
        for x in 0..width {
            let idx = (y * width + x) * 4;
            if a[idx..idx + 4] != b[idx..idx + 4] {
                let xi = x as i32;
                let yi = y as i32;
                min_x = min_x.min(xi);
                min_y = min_y.min(yi);
                max_x = max_x.max(xi);
                max_y = max_y.max(yi);
            }
        }
    }
    if min_x <= max_x {
        Some((min_x, min_y, max_x + 1, max_y + 1))
    } else {
        None
    }
}

#[test]
fn golden_fingerprints_match_manifest() {
    let root = repo_root();
    let mut actual = Vec::new();
    let mut rows_by_scenario = Vec::new();

    for spec in SCENARIOS {
        let (epochs, _sim) = run_scenario(&root, spec);
        assert_eq!(epochs.len(), 2);
        let final_rpm = epochs[1].final_rpm;
        assert!(
            final_rpm.is_finite() && final_rpm > 400.0,
            "scenario {} did not remain running after epoch 1: final_rpm={}",
            spec.name,
            final_rpm
        );
        let spec_rows: Vec<ManifestRow> = epochs.into_iter().map(|e| e.row).collect();
        actual.extend(spec_rows.iter().cloned());
        rows_by_scenario.push(spec_rows);
    }

    // Default vs delay-B must have bit-identical config, telemetry, cam traces,
    // and CLI simulation rows while diverging cleanly in PCM audio output.
    for epoch in 0..2 {
        let a = &rows_by_scenario[0][epoch];
        let b = &rows_by_scenario[1][epoch];
        assert_eq!(
            a.config_sha, b.config_sha,
            "config_sha mismatch at epoch {epoch}"
        );
        assert_eq!(a.frames, b.frames, "frames mismatch at epoch {epoch}");
        assert_eq!(a.steps, b.steps, "steps mismatch at epoch {epoch}");
        assert_eq!(a.samples, b.samples, "samples mismatch at epoch {epoch}");
        assert_eq!(
            a.telemetry_sha, b.telemetry_sha,
            "telemetry_sha differed across delay-B at epoch {epoch}"
        );
        assert_eq!(
            a.cli_rows_sha, b.cli_rows_sha,
            "cli_rows_sha differed across delay-B at epoch {epoch}"
        );
        assert_ne!(
            a.audio_sha, b.audio_sha,
            "delay-B did not change audio_sha at epoch {epoch}"
        );
    }

    let path = manifest_path();
    let record = std::env::var("ENGINE_SIM_RECORD_FINGERPRINTS")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);

    if record {
        let reason = std::env::var("ENGINE_SIM_RECORD_REASON")
            .expect("ENGINE_SIM_RECORD_REASON must be set when ENGINE_SIM_RECORD_FINGERPRINTS=1");
        assert!(
            !reason.trim().is_empty(),
            "ENGINE_SIM_RECORD_REASON must be non-empty"
        );
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create manifest parent dir");
        }
        fs::write(&path, format_manifest(&actual, Some(reason.trim())))
            .expect("write shell golden fingerprint manifest");
        return;
    }

    let content = fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "failed to read manifest {}: {e}. Re-record with ENGINE_SIM_RECORD_FINGERPRINTS=1",
            path.display()
        )
    });
    let expected = parse_manifest(&content);
    assert_eq!(
        actual.len(),
        expected.len(),
        "manifest row count mismatch: actual {}, expected {}",
        actual.len(),
        expected.len()
    );
    for (act, exp) in actual.iter().zip(expected.iter()) {
        assert_eq!(
            act, exp,
            "shell golden fingerprint mismatch for scenario {} epoch {}",
            act.scenario, act.epoch
        );
    }
}

#[test]
fn dashboard_and_experiment_rebuilds_keep_invariants() {
    let root = repo_root();
    let (epochs, sim) = run_scenario(&root, SCENARIOS[0]);
    let epoch1 = &epochs[1];
    assert!(epoch1.history.len() > 20);
    let times: Vec<f64> = epoch1.history.samples().map(|s| s.engine_time).collect();
    assert!(
        times.windows(2).all(|w| w[1] > w[0]),
        "history timestamps must be strictly increasing (no duplicate epoch boundary): {times:?}"
    );
    let (cam_in, cam_ex, cam_deg) = epoch1.history.cam_pressures();
    assert!(cam_deg.is_finite() && (0.0..=720.0).contains(&cam_deg));
    assert!(cam_in.iter().any(|v| v.is_finite()));
    assert!(cam_ex.iter().any(|v| v.is_finite()));

    let mut dashboard = Dashboard::new(1280, 800, Colours::default_palette())
        .with_engine(&sim)
        .with_engine_name("assets/main.mr");

    let mut frame_a = Framebuffer::new(1280, 800);
    let mut frame_b = Framebuffer::new(1280, 800);
    dashboard.draw(&mut frame_a, &epoch1.last_readout, &epoch1.history);
    dashboard.draw(&mut frame_b, &epoch1.last_readout, &epoch1.history);
    assert_eq!(frame_a.pixels(), frame_b.pixels());
    let bg = Colours::default_palette().background.channels();
    assert!(
        frame_a.pixels().chunks_exact(4).any(|px| px != bg),
        "dashboard rendered blank frame"
    );

    // Opening the Debug dropdown must alter pixels strictly inside the button + overlay box.
    assert!(dashboard.input(click(60, 70)).is_empty());
    assert!(dashboard.telemetry.debug_open);
    let mut frame_open = Framebuffer::new(1280, 800);
    dashboard.draw(&mut frame_open, &epoch1.last_readout, &epoch1.history);
    let (x0, y0, x1, y1) = changed_pixel_bounds(frame_a.pixels(), frame_open.pixels(), 1280, 800)
        .expect("opening debug panel should change pixels");
    assert!(
        x0 >= 22 && x1 <= 622 && y0 >= 58 && y1 <= 254,
        "opening debug leaked pixels outside overlay/button box: ({x0}..{x1}, {y0}..{y1})"
    );

    // Selecting all experiments updates state and alters pixels strictly inside the dropdown rect.
    assert!(dashboard.input(click(80, 200)).is_empty());
    assert!(dashboard.telemetry.corrected_exhaust_delay);
    let mut frame_selected = Framebuffer::new(1280, 800);
    dashboard.draw(&mut frame_selected, &epoch1.last_readout, &epoch1.history);
    let (sx0, sy0, sx1, sy1) =
        changed_pixel_bounds(frame_open.pixels(), frame_selected.pixels(), 1280, 800)
            .expect("selecting experiment should redraw overlay");
    assert!(
        sx0 >= 22 && sx1 <= 622 && sy0 >= 86 && sy1 <= 254,
        "selecting experiment leaked pixels outside dropdown: ({sx0}..{sx1}, {sy0}..{sy1})"
    );

    // Apply & Restart stages an experiment request exactly once and prepares a clean engine.
    assert!(dashboard.input(click(400, 200)).is_empty());
    assert_eq!(
        dashboard.telemetry.take_experiment_request(),
        Some(Experiments {
            corrected_delay: true,
        })
    );
    assert_eq!(dashboard.telemetry.take_experiment_request(), None);

    let base = base_options(&root);
    let mut program = load(&base, &search_paths(&base)).expect("load script");
    let built = build(&mut program, &base).expect("build script");
    assert!(!built.corrected_exhaust_delay());

    let prepared = engine_loader::prepare_experiment(&base.script, &base, true)
        .expect("prepare delay-B restart");
    assert!(prepared.simulator.corrected_exhaust_delay());
    let restarted = Readout::from_simulator(&prepared.simulator, 0.0);
    assert!(!restarted.ignition);
    assert!(!restarted.starter);
    assert_eq!(restarted.gear, -1);
}

fn canonical_f64_bits(v: f64) -> u64 {
    if v.is_nan() {
        0x7ff8_0000_0000_0000
    } else if v == 0.0 {
        0.0f64.to_bits()
    } else {
        v.to_bits()
    }
}

struct Sha256 {
    state: [u32; 8],
    len_bits: u64,
    buf: [u8; 64],
    buf_len: usize,
}

impl Sha256 {
    const H0: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4,
        0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe,
        0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f,
        0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7,
        0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc,
        0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b,
        0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116,
        0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7,
        0xc67178f2,
    ];

    fn new() -> Self {
        Self {
            state: Self::H0,
            len_bits: 0,
            buf: [0; 64],
            buf_len: 0,
        }
    }

    fn update(&mut self, mut data: &[u8]) {
        self.len_bits = self.len_bits.wrapping_add((data.len() as u64) * 8);
        if self.buf_len > 0 {
            let take = (64 - self.buf_len).min(data.len());
            self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
            self.buf_len += take;
            data = &data[take..];
            if self.buf_len == 64 {
                let block = self.buf;
                self.compress(&block);
                self.buf_len = 0;
            }
        }
        while data.len() >= 64 {
            let block: [u8; 64] = data[..64].try_into().unwrap();
            self.compress(&block);
            data = &data[64..];
        }
        if !data.is_empty() {
            self.buf[..data.len()].copy_from_slice(data);
            self.buf_len = data.len();
        }
    }

    fn update_u64(&mut self, v: u64) {
        self.update(&v.to_le_bytes());
    }

    fn update_f64(&mut self, v: f64) {
        self.update_u64(canonical_f64_bits(v));
    }

    fn update_str(&mut self, s: &str) {
        self.update_u64(s.len() as u64);
        self.update(s.as_bytes());
    }

    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes(block[i * 4..(i + 1) * 4].try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(Self::K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        let add = [a, b, c, d, e, f, g, h];
        for (s, x) in self.state.iter_mut().zip(add) {
            *s = s.wrapping_add(x);
        }
    }

    fn finish_hex(mut self) -> String {
        self.buf[self.buf_len] = 0x80;
        self.buf_len += 1;
        if self.buf_len > 56 {
            self.buf[self.buf_len..].fill(0);
            let block = self.buf;
            self.compress(&block);
            self.buf.fill(0);
        } else {
            self.buf[self.buf_len..].fill(0);
        }
        self.buf[56..64].copy_from_slice(&self.len_bits.to_be_bytes());
        let block = self.buf;
        self.compress(&block);

        let mut hex = String::with_capacity(64);
        for word in self.state {
            write!(hex, "{word:08x}").unwrap();
        }
        hex
    }
}

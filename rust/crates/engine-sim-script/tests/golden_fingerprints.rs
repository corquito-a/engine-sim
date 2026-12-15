//! C++-free golden fingerprint regression suite for `engine-sim-script`.
//!
//! Compiles and executes six representative `.mr` topologies (single-cylinder,
//! uneven flat-4, inline-5, 60-degree V6 overrun, odd-fire V6 held dyno, and
//! even-fire V6 engaged drivetrain) using the application's 60 Hz frame loop,
//! pinning `config`, `mechanics`, `gas`, `drivetrain`, and PCM `audio` SHA-256
//! digests plus `async_audio` and Experiment B invariants.
//!
//! Normal runs compare live hashes against
//! `tests/fixtures/golden_fingerprints.tsv`. To regenerate the manifest after an
//! intentional numerical change, run with both:
//! `ENGINE_SIM_RECORD_FINGERPRINTS=1` and
//! `ENGINE_SIM_RECORD_REASON="<short explanation>"`.

mod support;

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use engine_sim_core::constants;
use engine_sim_core::simulator::Simulator;
use engine_sim_core::units;
use engine_sim_script::{build, engine_dump};

mod sha256 {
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

    const INIT: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab,
        0x5be0cd19,
    ];

    #[derive(Clone)]
    pub struct Sha256 {
        state: [u32; 8],
        buf: [u8; 64],
        buf_len: usize,
        total_bytes: u64,
    }

    impl Sha256 {
        pub fn new() -> Self {
            Self {
                state: INIT,
                buf: [0; 64],
                buf_len: 0,
                total_bytes: 0,
            }
        }

        pub fn update(&mut self, mut data: &[u8]) {
            self.total_bytes = self
                .total_bytes
                .checked_add(data.len() as u64)
                .expect("SHA-256 input length overflow");
            if self.buf_len > 0 {
                let take = (64 - self.buf_len).min(data.len());
                self.buf[self.buf_len..self.buf_len + take].copy_from_slice(&data[..take]);
                self.buf_len += take;
                data = &data[take..];
                if self.buf_len == 64 {
                    let block = self.buf;
                    compress(&mut self.state, &block);
                    self.buf_len = 0;
                }
            }
            while data.len() >= 64 {
                let (block, rest) = data.split_at(64);
                compress(&mut self.state, block.try_into().unwrap());
                data = rest;
            }
            if !data.is_empty() {
                self.buf[..data.len()].copy_from_slice(data);
                self.buf_len = data.len();
            }
        }

        pub fn update_u64(&mut self, v: u64) {
            self.update(&v.to_le_bytes());
        }

        pub fn update_usize(&mut self, v: usize) {
            self.update_u64(v as u64);
        }

        pub fn update_bool(&mut self, b: bool) {
            self.update(&[u8::from(b)]);
        }

        pub fn update_f64(&mut self, v: f64) {
            let bits = if v.is_nan() {
                0x7ff8_0000_0000_0000_u64
            } else {
                v.to_bits()
            };
            self.update_u64(bits);
        }

        pub fn update_i16_slice(&mut self, samples: &[i16]) {
            self.update_usize(samples.len());
            for &s in samples {
                self.update(&s.to_le_bytes());
            }
        }

        pub fn update_str(&mut self, s: &str) {
            self.update_usize(s.len());
            self.update(s.as_bytes());
        }

        pub fn finish_hex(mut self) -> String {
            let bit_len = self
                .total_bytes
                .checked_mul(8)
                .expect("SHA-256 bit length overflow");
            self.update(&[0x80]);
            while self.buf_len != 56 {
                self.update(&[0]);
            }
            self.update(&bit_len.to_be_bytes());
            let mut out = String::with_capacity(64);
            for word in self.state {
                out.push_str(&format!("{word:08x}"));
            }
            out
        }
    }

    fn compress(state: &mut [u32; 8], block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, chunk) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes(chunk.try_into().unwrap());
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = *state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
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
        state[0] = state[0].wrapping_add(a);
        state[1] = state[1].wrapping_add(b);
        state[2] = state[2].wrapping_add(c);
        state[3] = state[3].wrapping_add(d);
        state[4] = state[4].wrapping_add(e);
        state[5] = state[5].wrapping_add(f);
        state[6] = state[6].wrapping_add(g);
        state[7] = state[7].wrapping_add(h);
    }
}

use sha256::Sha256;

#[derive(Clone, Debug, PartialEq, Eq)]
struct EpochFingerprint {
    scenario: String,
    epoch: usize,
    frames: usize,
    steps: usize,
    samples: usize,
    config_sha: String,
    mechanics_sha: String,
    gas_sha: String,
    drivetrain_sha: String,
    audio_sha: String,
    final_rpm_bits: u64,
    max_pressure_bits: u64,
}

impl EpochFingerprint {
    fn key(&self) -> (String, usize) {
        (self.scenario.clone(), self.epoch)
    }
}

const TSV_HEADER: &str = "scenario\tepoch\tframes\tsteps\tsamples\tconfig_sha\tmechanics_sha\tgas_sha\tdrivetrain_sha\taudio_sha\tfinal_rpm_bits\tmax_pressure_bits";

fn manifest_path() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/golden_fingerprints.tsv")
}

fn canonical_bits(v: f64) -> u64 {
    if v.is_nan() {
        0x7ff8_0000_0000_0000_u64
    } else {
        v.to_bits()
    }
}

fn normalise_repo_paths(line: &str, roots: &[String]) -> String {
    let mut s = support::normalise(line);
    if let Some(stripped) = s.strip_prefix("//?/") {
        s = stripped.to_string();
    }
    for root in roots {
        if !root.is_empty() {
            s = s.replace(root, "<REPO>");
        }
    }
    s
}

fn repo_root_variants() -> Vec<String> {
    let raw = support::repo_root();
    let mut roots = Vec::new();
    for candidate in [Some(raw.clone()), std::fs::canonicalize(&raw).ok()] {
        if let Some(p) = candidate {
            let mut s = support::normalise(&p.to_string_lossy());
            if let Some(stripped) = s.strip_prefix("//?/") {
                s = stripped.to_string();
            }
            let s = s.trim_end_matches('/').to_string();
            if !roots.contains(&s) {
                roots.push(s);
            }
        }
    }
    roots.sort_by_key(|r| std::cmp::Reverse(r.len()));
    roots
}

fn hash_config(dump_lines: &[String], sim: &Simulator, include_delay_flag: bool) -> String {
    let roots = repo_root_variants();
    let mut h = Sha256::new();
    h.update_f64(constants::PI);
    h.update_f64(constants::RPM_COEFF);
    h.update_f64(units::DEG);
    h.update_f64(sim.engine.displacement);
    h.update_f64(sim.simulation_frequency);
    h.update_f64(sim.fluid_simulation_steps as f64);
    if include_delay_flag {
        h.update_bool(sim.corrected_exhaust_delay());
    }
    h.update_usize(dump_lines.len());
    for line in dump_lines {
        h.update_str(&normalise_repo_paths(line, &roots));
    }
    h.finish_hex()
}

fn hash_frame_state(
    sim: &Simulator,
    mech: &mut Sha256,
    gas: &mut Sha256,
    drive: &mut Sha256,
    max_pressure: &mut f64,
) {
    mech.update_usize(sim.solver.bodies.len());
    for b in &sim.solver.bodies {
        for v in [b.p_x, b.p_y, b.v_x, b.v_y, b.theta, b.v_theta] {
            assert!(v.is_finite(), "non-finite body state: {v:?}");
            mech.update_f64(v);
        }
    }
    for crank in &sim.engine.crankshafts {
        mech.update_f64(crank.get_angle(&sim.solver.bodies));
        mech.update_f64(crank.get_cycle_angle(0.0, &sim.solver.bodies));
    }
    mech.update_f64(sim.dyno_torque());
    mech.update_f64(sim.get_filtered_dyno_torque());
    mech.update_f64(sim.get_dyno_power());
    mech.update_f64(sim.engine.get_speed(&sim.solver.bodies));

    gas.update_usize(sim.engine.chambers.len());
    for ch in &sim.engine.chambers {
        let p = ch.system.pressure();
        let t = ch.system.temperature();
        let n = ch.system.n();
        let mix = ch.system.mix();
        let vol = ch.get_volume(&sim.solver.bodies);
        let ex_flow = ch.last_timestep_exhaust_flow();
        for v in [p, t, n, mix.p_fuel, mix.p_o2, mix.p_inert, vol, ex_flow] {
            assert!(v.is_finite(), "non-finite chamber gas state: {v:?}");
            gas.update_f64(v);
        }
        gas.update_bool(ch.lit);
        if p > *max_pressure {
            *max_pressure = p;
        }
    }
    for intake in &sim.engine.intakes {
        for v in [
            intake.system.pressure(),
            intake.system.n(),
            intake.flow,
            intake.throttle,
        ] {
            assert!(v.is_finite(), "non-finite intake state: {v:?}");
            gas.update_f64(v);
        }
    }
    for ex in &sim.engine.exhausts {
        for v in [ex.system.pressure(), ex.system.n(), ex.flow] {
            assert!(v.is_finite(), "non-finite exhaust state: {v:?}");
            gas.update_f64(v);
        }
    }

    let tx = sim.transmission.lock().unwrap();
    drive.update_usize((tx.gear + 1) as usize);
    drive.update_f64(tx.clutch_pressure);
    drop(tx);
    drive.update_f64(sim.vehicle.get_speed(&sim.solver.bodies));
    drive.update_f64(sim.engine.throttle_value);
    drive.update_f64(sim.engine.get_speed_control());
}

#[derive(Clone, Copy)]
struct ScenarioSpec {
    name: &'static str,
    script: ScriptSource,
    delay_b: bool,
    include_delay_in_config: bool,
    throttle: f64,
    starter_seconds: f64,
    lift_seconds: Option<f64>,
    dyno_rpm: Option<f64>,
    epoch1_gear: Option<i32>,
    epoch1_clutch: Option<f64>,
}

#[derive(Clone, Copy)]
enum ScriptSource {
    Asset(&'static str),
    ParityEngine(&'static str),
}

impl ScriptSource {
    fn resolve(self) -> PathBuf {
        match self {
            ScriptSource::Asset(rel) => support::repo_root().join(rel),
            ScriptSource::ParityEngine(name) => support::parity_dir().join("engines").join(name),
        }
    }
}

fn drain_audio(sim: &mut Simulator, audio: &mut Sha256, total_samples: &mut usize) {
    let mut buf = [0i16; 8192];
    loop {
        let n = sim.read_audio_output(&mut buf);
        if n == 0 {
            break;
        }
        audio.update_i16_slice(&buf[..n]);
        *total_samples += n;
    }
}

fn run_scenario(spec: &ScenarioSpec, async_audio: bool) -> [EpochFingerprint; 2] {
    let path = spec.script.resolve();
    let mut program = support::build_program(&path);
    program.execute().unwrap();
    let dump_lines = engine_dump::dump(&mut program);
    let mut sim = build::simulator(&mut program).unwrap();

    sim.set_corrected_exhaust_delay(spec.delay_b);
    sim.set_async_audio(async_audio);
    sim.engine.ignition.enabled = true;
    sim.engine.set_speed_control(spec.throttle);
    sim.engine.set_throttle(1.0 - spec.throttle);
    sim.set_starter_enabled(spec.starter_seconds > 0.0);

    if let Some(rpm) = spec.dyno_rpm {
        sim.set_starter_enabled(false);
        sim.set_dyno_enabled(true);
        sim.set_dyno_hold(true);
        sim.set_dyno_rotation_speed(units::rpm(rpm));
    }

    let config_sha = hash_config(&dump_lines, &sim, spec.include_delay_in_config);

    let frame_time = 1.0 / 60.0;
    let frames_per_epoch = 60usize;
    let mut engine_time = 0.0f64;
    let mut epochs: Vec<EpochFingerprint> = Vec::with_capacity(2);

    for epoch in 0..2usize {
        if epoch == 1 {
            if let Some(gear) = spec.epoch1_gear {
                sim.change_gear(gear - 1);
            }
            if let Some(clutch) = spec.epoch1_clutch {
                sim.set_clutch_pressure(clutch);
            }
        }

        let mut mech = Sha256::new();
        let mut gas = Sha256::new();
        let mut drive = Sha256::new();
        let mut audio = Sha256::new();
        let mut steps = 0usize;
        let mut samples = 0usize;
        let mut max_pressure = 0.0f64;

        for _ in 0..frames_per_epoch {
            if let Some(lift) = spec.lift_seconds {
                if engine_time >= lift {
                    sim.engine.set_speed_control(0.0);
                    sim.engine.set_throttle(1.0);
                }
            }
            if spec.starter_seconds > 0.0 && engine_time >= spec.starter_seconds {
                sim.set_starter_enabled(false);
            }

            assert!(sim.start_frame(frame_time), "frame setup rejected");
            let frame_steps = sim.simulation_steps();
            while sim.simulate_step() {}
            sim.collect_audio_block();
            drain_audio(&mut sim, &mut audio, &mut samples);
            sim.end_frame();
            assert!(!sim.audio_input_failed(), "audio input resampling failed");

            sim.render_audio_block();
            if !async_audio {
                drain_audio(&mut sim, &mut audio, &mut samples);
            }

            steps += frame_steps;
            engine_time += frame_steps as f64 * sim.get_timestep();
            hash_frame_state(&sim, &mut mech, &mut gas, &mut drive, &mut max_pressure);
        }

        if async_audio {
            // Flush the overlapping block rendered during the epoch's final frame
            // so epoch boundaries match inline audio block-for-block.
            sim.collect_audio_block();
            drain_audio(&mut sim, &mut audio, &mut samples);
        }

        let final_rpm = sim.engine.get_rpm(&sim.solver.bodies);
        assert!(final_rpm.is_finite(), "non-finite final_rpm");

        epochs.push(EpochFingerprint {
            scenario: spec.name.to_string(),
            epoch,
            frames: frames_per_epoch,
            steps,
            samples,
            config_sha: config_sha.clone(),
            mechanics_sha: mech.finish_hex(),
            gas_sha: gas.finish_hex(),
            drivetrain_sha: drive.finish_hex(),
            audio_sha: audio.finish_hex(),
            final_rpm_bits: canonical_bits(final_rpm),
            max_pressure_bits: canonical_bits(max_pressure),
        });
    }

    let end_rpm = f64::from_bits(epochs[1].final_rpm_bits);
    assert!(
        end_rpm > 400.0,
        "scenario {} did not remain running after epoch 1: final_rpm={end_rpm}",
        spec.name
    );

    epochs.try_into().unwrap()
}

fn scenarios() -> Vec<ScenarioSpec> {
    vec![
        ScenarioSpec {
            name: "main_ej25_default",
            script: ScriptSource::Asset("assets/main.mr"),
            delay_b: false,
            include_delay_in_config: true,
            throttle: 1.0,
            starter_seconds: 1.0,
            lift_seconds: None,
            dyno_rpm: None,
            epoch1_gear: None,
            epoch1_clutch: None,
        },
        ScenarioSpec {
            name: "honda_trx520_default",
            script: ScriptSource::ParityEngine("engines_atg-video-1_01_honda_trx520.mr"),
            delay_b: false,
            include_delay_in_config: false,
            throttle: 1.0,
            starter_seconds: 1.0,
            lift_seconds: None,
            dyno_rpm: None,
            epoch1_gear: None,
            epoch1_clutch: None,
        },
        ScenarioSpec {
            name: "honda_trx520_delay_b",
            script: ScriptSource::ParityEngine("engines_atg-video-1_01_honda_trx520.mr"),
            delay_b: true,
            include_delay_in_config: false,
            throttle: 1.0,
            starter_seconds: 1.0,
            lift_seconds: None,
            dyno_rpm: None,
            epoch1_gear: None,
            epoch1_clutch: None,
        },
        ScenarioSpec {
            name: "audi_i5_default",
            script: ScriptSource::ParityEngine("engines_atg-video-1_07_audi_i5.mr"),
            delay_b: false,
            include_delay_in_config: true,
            throttle: 1.0,
            starter_seconds: 1.0,
            lift_seconds: None,
            dyno_rpm: None,
            epoch1_gear: None,
            epoch1_clutch: None,
        },
        ScenarioSpec {
            name: "v6_60deg_overrun",
            script: ScriptSource::ParityEngine("engines_atg-video-2_04_60_degree_v6.mr"),
            delay_b: false,
            include_delay_in_config: true,
            throttle: 1.0,
            starter_seconds: 0.75,
            lift_seconds: Some(1.35),
            dyno_rpm: None,
            epoch1_gear: None,
            epoch1_clutch: None,
        },
        ScenarioSpec {
            name: "v6_oddfire_dyno_2500",
            script: ScriptSource::ParityEngine("engines_atg-video-2_05_odd_fire_v6.mr"),
            delay_b: false,
            include_delay_in_config: true,
            throttle: 1.0,
            starter_seconds: 0.0,
            lift_seconds: None,
            dyno_rpm: Some(2500.0),
            epoch1_gear: None,
            epoch1_clutch: None,
        },
        ScenarioSpec {
            name: "v6_evenfire_gear1",
            script: ScriptSource::ParityEngine("engines_atg-video-2_06_even_fire_v6.mr"),
            delay_b: false,
            include_delay_in_config: true,
            throttle: 1.0,
            starter_seconds: 1.0,
            lift_seconds: None,
            dyno_rpm: None,
            epoch1_gear: Some(1),
            epoch1_clutch: Some(0.7),
        },
    ]
}

fn collect_fingerprints() -> Vec<EpochFingerprint> {
    let mut all = Vec::new();
    let mut trx_pair: Option<([EpochFingerprint; 2], [EpochFingerprint; 2])> = None;
    let mut trx_default = None;

    for spec in scenarios() {
        let pair = run_scenario(&spec, false);
        if spec.name == "honda_trx520_default" {
            trx_default = Some(pair.clone());
        } else if spec.name == "honda_trx520_delay_b" {
            trx_pair = Some((trx_default.take().unwrap(), pair.clone()));
        }
        all.extend(pair);
    }

    let (def, del_b) = trx_pair.expect("delay pair");
    for ep in 0..2 {
        assert_eq!(def[ep].config_sha, del_b[ep].config_sha);
        assert_eq!(
            def[ep].mechanics_sha, del_b[ep].mechanics_sha,
            "delay B altered mechanics in epoch {ep}"
        );
        assert_eq!(
            def[ep].gas_sha, del_b[ep].gas_sha,
            "delay B altered gas thermodynamics in epoch {ep}"
        );
        assert_eq!(
            def[ep].drivetrain_sha, del_b[ep].drivetrain_sha,
            "delay B altered drivetrain state in epoch {ep}"
        );
        assert_ne!(
            def[ep].audio_sha, del_b[ep].audio_sha,
            "delay B must change synthesized audio at 20 kHz in epoch {ep}"
        );
    }

    all
}

fn format_tsv(rows: &[EpochFingerprint], reason: &str) -> String {
    let mut s =
        format!("# engine-sim-script golden fingerprints\n# reason: {reason}\n{TSV_HEADER}\n");
    for r in rows {
        s.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:016x}\t{:016x}\n",
            r.scenario,
            r.epoch,
            r.frames,
            r.steps,
            r.samples,
            r.config_sha,
            r.mechanics_sha,
            r.gas_sha,
            r.drivetrain_sha,
            r.audio_sha,
            r.final_rpm_bits,
            r.max_pressure_bits
        ));
    }
    s
}

fn parse_tsv(text: &str) -> BTreeMap<(String, usize), EpochFingerprint> {
    let mut map = BTreeMap::new();
    let mut header_seen = false;
    for (idx, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if !header_seen {
            assert_eq!(
                line,
                TSV_HEADER,
                "unexpected TSV header at line {}",
                idx + 1
            );
            header_seen = true;
            continue;
        }
        let cols: Vec<&str> = line.split('\t').collect();
        assert_eq!(
            cols.len(),
            12,
            "expected 12 columns at line {}, got {}",
            idx + 1,
            cols.len()
        );
        let row = EpochFingerprint {
            scenario: cols[0].to_string(),
            epoch: cols[1].parse().expect("epoch"),
            frames: cols[2].parse().expect("frames"),
            steps: cols[3].parse().expect("steps"),
            samples: cols[4].parse().expect("samples"),
            config_sha: cols[5].to_string(),
            mechanics_sha: cols[6].to_string(),
            gas_sha: cols[7].to_string(),
            drivetrain_sha: cols[8].to_string(),
            audio_sha: cols[9].to_string(),
            final_rpm_bits: u64::from_str_radix(cols[10], 16).expect("final_rpm_bits"),
            max_pressure_bits: u64::from_str_radix(cols[11], 16).expect("max_pressure_bits"),
        };
        assert!(
            map.insert(row.key(), row).is_none(),
            "duplicate fingerprint row at line {}",
            idx + 1
        );
    }
    assert!(header_seen, "manifest missing TSV header");
    map
}

#[test]
fn golden_fingerprints_match_manifest() {
    let actual = collect_fingerprints();
    let path = manifest_path();

    if std::env::var("ENGINE_SIM_RECORD_FINGERPRINTS").as_deref() == Ok("1") {
        let reason = std::env::var("ENGINE_SIM_RECORD_REASON")
            .unwrap_or_default()
            .trim()
            .to_string();
        assert!(
            !reason.is_empty(),
            "ENGINE_SIM_RECORD_FINGERPRINTS=1 requires non-empty ENGINE_SIM_RECORD_REASON"
        );
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).unwrap();
        }
        std::fs::write(&path, format_tsv(&actual, &reason)).unwrap();
        return;
    }

    let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
        panic!(
            "missing script golden fingerprint manifest {}: {e}",
            path.display()
        )
    });
    let mut expected = parse_tsv(&text);

    for row in &actual {
        let exp = expected.remove(&row.key()).unwrap_or_else(|| {
            panic!("missing manifest row for ({}, {})", row.scenario, row.epoch)
        });
        assert_eq!(
            row,
            &exp,
            "script fingerprint drift for ({}, {}): actual_rpm={} expected_rpm={}",
            row.scenario,
            row.epoch,
            f64::from_bits(row.final_rpm_bits),
            f64::from_bits(exp.final_rpm_bits)
        );
    }
    assert!(
        expected.is_empty(),
        "stale manifest rows left unchecked: {:?}",
        expected.keys().collect::<Vec<_>>()
    );
}

#[test]
fn async_audio_matches_inline_fingerprints_bit_for_bit() {
    let spec = &scenarios()[0];
    assert_eq!(spec.name, "main_ej25_default");
    let inline = run_scenario(spec, false);
    let overlapping = run_scenario(spec, true);
    assert_eq!(inline, overlapping);
}

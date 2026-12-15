//! C++-free golden fingerprint regression suite for `engine-sim-core`.
//!
//! Pins deterministic IEEE-754 bit patterns across config, rigid-body mechanics,
//! gas thermodynamics, drivetrain / rolling-road measurements, and PCM audio
//! across representative operating regimes of the shared `trx520` fixture
//! without invoking any external C++ oracle or third-party dependencies.
//!
//! Normal runs compare live hashes against
//! `tests/fixtures/golden_fingerprints.tsv`. To regenerate the manifest after an
//! intentional numerical change, run with both:
//! `ENGINE_SIM_RECORD_FINGERPRINTS=1` and
//! `ENGINE_SIM_RECORD_REASON="<short explanation>"`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use engine_sim_core::constants;
use engine_sim_core::drivetrain::{Governor, GovernorParameters};
use engine_sim_core::function::Function;
use engine_sim_core::rolling_road::RollingRoadConfig;
use engine_sim_core::simulator::Simulator;
use engine_sim_core::units;
use engine_sim_maths::Maths;

#[allow(dead_code)]
mod fixture {
    include!("../fixtures/trx520.rs");

    pub fn build() -> super::Simulator {
        build_simulator()
    }

    pub fn cam_lobe(
        duration_at_50_thou: f64,
        gamma: f64,
        lift: f64,
        steps: usize,
    ) -> super::Function {
        harmonic_cam_lobe(duration_at_50_thou, gamma, lift, steps)
    }
}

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

const TSV_HEADER: &str = "scenario\tepoch\tsteps\tsamples\tconfig_sha\tmechanics_sha\tgas_sha\tdrivetrain_sha\taudio_sha\tfinal_rpm_bits\tmax_pressure_bits";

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

fn hash_function(h: &mut Sha256, f: &Function) {
    h.update_usize(f.len());
    h.update_f64(f.filter_radius());
    let (d0, d1) = f.domain();
    let (r0, r1) = f.range();
    h.update_f64(d0);
    h.update_f64(d1);
    h.update_f64(r0);
    h.update_f64(r1);
    for i in 0..=16 {
        let x = d0 + (d1 - d0) * (i as f64 / 16.0);
        h.update_f64(f.sample_triangle(x));
    }
}

fn hash_config(sim: &Simulator, include_delay_flag: bool) -> String {
    let mut h = Sha256::new();
    h.update_f64(constants::PI);
    h.update_f64(constants::RPM_COEFF);
    h.update_f64(units::DEG);
    h.update_str(&sim.engine.name);
    h.update_f64(sim.engine.displacement);
    h.update_f64(sim.engine.redline);
    h.update_f64(sim.engine.starter_speed);
    h.update_f64(sim.engine.starter_torque);
    h.update_f64(sim.simulation_frequency);
    h.update_f64(sim.fluid_simulation_steps as f64);
    h.update_bool(sim.rolling_road_active());
    if include_delay_flag {
        h.update_bool(sim.corrected_exhaust_delay());
    }

    h.update_usize(sim.engine.crankshafts.len());
    for crank in &sim.engine.crankshafts {
        h.update_f64(crank.mass);
        h.update_f64(crank.moment_of_inertia);
        h.update_f64(crank.flywheel_mass);
        h.update_f64(crank.crank_throw);
        h.update_f64(crank.tdc);
        h.update_f64(crank.friction_torque);
        h.update_usize(crank.rod_journal_angles.len());
        for &theta in &crank.rod_journal_angles {
            h.update_f64(theta);
        }
    }

    h.update_usize(sim.engine.banks.len());
    for bank in &sim.engine.banks {
        h.update_f64(bank.angle());
        h.update_f64(bank.bore());
        h.update_f64(bank.deck_height());
        h.update_usize(bank.cylinder_count() as usize);
    }

    h.update_usize(sim.engine.heads.len());
    for head in &sim.engine.heads {
        h.update_f64(head.combustion_chamber_volume);
        h.update_f64(head.intake_runner_volume);
        h.update_f64(head.exhaust_runner_volume);
        h.update_f64(head.intake_runner_cross_section_area);
        h.update_f64(head.exhaust_runner_cross_section_area);
        for i in 0..=32 {
            let theta = 4.0 * constants::PI * (i as f64 / 32.0);
            h.update_f64(head.intake_valve_lift(0, theta, false));
            h.update_f64(head.exhaust_valve_lift(0, theta, false));
        }
        hash_function(&mut h, &head.intake_port_flow);
        hash_function(&mut h, &head.exhaust_port_flow);
    }

    h.update_usize(sim.engine.chambers.len());
    h.update_usize(sim.engine.intakes.len());
    h.update_usize(sim.engine.exhausts.len());
    for ex in &sim.engine.exhausts {
        h.update_f64(ex.length);
        h.update_f64(ex.primary_tube_length);
        h.update_f64(ex.audio_volume);
    }
    hash_function(&mut h, &sim.engine.ignition.timing_curve);
    h.finish_hex()
}

fn hash_step_state(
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
    drive.update_f64(sim.engine.throttle_value);
    drive.update_f64(sim.engine.get_speed_control());
    if let Some(road) = sim.rolling_road_measurement() {
        for v in [
            road.seconds,
            road.crank_torque_nm,
            road.crank_power_w,
            road.wheel_power_w,
            road.absorber_power_w,
            road.clutch_heat_w,
            road.wheel_storage_w,
            road.roller_storage_w,
            road.balance_error_w,
            road.surface_speed_m_s,
            road.target_surface_speed_m_s,
        ] {
            assert!(v.is_finite(), "non-finite rolling-road measurement: {v:?}");
            drive.update_f64(v);
        }
    }
}

fn run_epoch(
    scenario: &str,
    epoch: usize,
    sim: &mut Simulator,
    steps: usize,
    audio_render_interval: usize,
    config_sha: &str,
) -> EpochFingerprint {
    let mut mech = Sha256::new();
    let mut gas = Sha256::new();
    let mut drive = Sha256::new();
    let mut audio = Sha256::new();
    let mut max_pressure = 0.0f64;
    let mut total_samples = 0usize;
    let mut buf = [0i16; 8192];

    for step_idx in 0..steps {
        sim.step(1);
        hash_step_state(sim, &mut mech, &mut gas, &mut drive, &mut max_pressure);

        if audio_render_interval > 0 && (step_idx + 1) % audio_render_interval == 0 {
            sim.render_audio_block();
            loop {
                let n = sim.read_audio_output(&mut buf);
                if n == 0 {
                    break;
                }
                audio.update_i16_slice(&buf[..n]);
                total_samples += n;
            }
        }
    }

    if audio_render_interval > 0 {
        sim.render_audio_block();
        loop {
            let n = sim.read_audio_output(&mut buf);
            if n == 0 {
                break;
            }
            audio.update_i16_slice(&buf[..n]);
            total_samples += n;
        }
    }
    audio.update_f64(sim.synthesizer.input_write_offset);
    audio.update_f64(sim.synthesizer_latency());

    let final_rpm = sim.engine.get_rpm(&sim.solver.bodies);
    assert!(final_rpm.is_finite(), "non-finite final_rpm");

    EpochFingerprint {
        scenario: scenario.to_string(),
        epoch,
        steps,
        samples: total_samples,
        config_sha: config_sha.to_string(),
        mechanics_sha: mech.finish_hex(),
        gas_sha: gas.finish_hex(),
        drivetrain_sha: drive.finish_hex(),
        audio_sha: audio.finish_hex(),
        final_rpm_bits: canonical_bits(final_rpm),
        max_pressure_bits: canonical_bits(max_pressure),
    }
}

fn build_with_unit_ir() -> Simulator {
    let mut sim = fixture::build();
    let mut ir = vec![0i16; 64];
    ir[0] = i16::MAX;
    sim.synthesizer.initialize_impulse_response(&ir, 1.0, 0);
    sim
}

fn collect_fingerprints() -> Vec<EpochFingerprint> {
    let mut out = Vec::new();

    // 1. Starter cranking -> combustion light-off -> free-running after starter release.
    {
        let mut sim = build_with_unit_ir();
        sim.engine.ignition.enabled = true;
        sim.engine.set_speed_control(1.0);
        sim.engine.set_throttle(0.0);
        sim.set_starter_enabled(true);
        let cfg = hash_config(&sim, true);

        let e0 = run_epoch(
            "trx520_starter_to_combustion",
            0,
            &mut sim,
            5_000,
            167,
            &cfg,
        );
        let e1 = run_epoch(
            "trx520_starter_to_combustion",
            1,
            &mut sim,
            5_000,
            167,
            &cfg,
        );
        sim.set_starter_enabled(false);
        let e2 = run_epoch(
            "trx520_starter_to_combustion",
            2,
            &mut sim,
            5_000,
            167,
            &cfg,
        );

        assert!(
            f64::from_bits(e2.final_rpm_bits) > 500.0,
            "free-running trx520 should sustain >500 RPM, got {}",
            f64::from_bits(e2.final_rpm_bits)
        );
        assert!(
            f64::from_bits(e2.max_pressure_bits) > 500_000.0,
            "free-running trx520 should fire (>500 kPa), got {}",
            f64::from_bits(e2.max_pressure_bits)
        );
        out.extend([e0, e1, e2]);
    }

    // 2. Held dynamometer at 3000 RPM (WOT steady combustion under load).
    {
        let mut sim = build_with_unit_ir();
        sim.engine.ignition.enabled = true;
        sim.engine.set_speed_control(1.0);
        sim.engine.set_throttle(0.0);
        sim.set_starter_enabled(false);
        sim.set_dyno_enabled(true);
        sim.set_dyno_hold(true);
        sim.set_dyno_rotation_speed(units::rpm(3000.0));
        let cfg = hash_config(&sim, true);

        let e0 = run_epoch("trx520_dyno_hold_3000", 0, &mut sim, 5_000, 167, &cfg);
        let e1 = run_epoch("trx520_dyno_hold_3000", 1, &mut sim, 5_000, 167, &cfg);
        out.extend([e0, e1]);
    }

    // 3. 20 kHz simulation frequency comparing exhaust delay B=false vs B=true.
    let mut delay_pair = Vec::new();
    for (name, delay_b) in [
        ("trx520_delay_b_20khz_default", false),
        ("trx520_delay_b_20khz_enabled", true),
    ] {
        let mut sim = build_with_unit_ir();
        sim.simulation_frequency = 20_000.0;
        sim.set_corrected_exhaust_delay(delay_b);
        sim.engine.ignition.enabled = true;
        sim.engine.set_speed_control(1.0);
        sim.engine.set_throttle(0.0);
        sim.set_starter_enabled(true);
        let cfg = hash_config(&sim, false);

        let e0 = run_epoch(name, 0, &mut sim, 3_000, 333, &cfg);
        sim.set_starter_enabled(false);
        let e1 = run_epoch(name, 1, &mut sim, 3_000, 333, &cfg);
        delay_pair.push((e0, e1));
    }
    assert_eq!(delay_pair[0].0.config_sha, delay_pair[1].0.config_sha);
    assert_eq!(
        delay_pair[0].0.mechanics_sha, delay_pair[1].0.mechanics_sha,
        "delay B must not alter mechanics in epoch 0"
    );
    assert_eq!(
        delay_pair[0].0.gas_sha, delay_pair[1].0.gas_sha,
        "delay B must not alter gas thermodynamics in epoch 0"
    );
    assert_eq!(
        delay_pair[0].1.mechanics_sha, delay_pair[1].1.mechanics_sha,
        "delay B must not alter mechanics in epoch 1"
    );
    assert_eq!(
        delay_pair[0].1.gas_sha, delay_pair[1].1.gas_sha,
        "delay B must not alter gas thermodynamics in epoch 1"
    );
    assert_ne!(
        delay_pair[0].1.audio_sha, delay_pair[1].1.audio_sha,
        "delay B must change 20 kHz synthesized PCM"
    );
    for (e0, e1) in delay_pair {
        out.extend([e0, e1]);
    }

    // 4. Rolling-road dyno load: crank to light-off -> spin up in neutral -> launch in gears 1 -> 2.
    {
        let mut sim = build_with_unit_ir();
        sim.configure_rolling_road(RollingRoadConfig::default())
            .unwrap();
        sim.set_rolling_road_enabled(true).unwrap();
        sim.set_clutch_pressure(0.0);
        sim.set_starter_enabled(true);
        sim.engine.ignition.enabled = true;
        sim.engine.set_speed_control(1.0);
        sim.engine.set_throttle(0.0);
        let cfg = hash_config(&sim, true);

        let e0 = run_epoch("trx520_rolling_road_gears", 0, &mut sim, 10_000, 167, &cfg);
        sim.set_starter_enabled(false);
        let e1 = run_epoch("trx520_rolling_road_gears", 1, &mut sim, 4_000, 167, &cfg);
        sim.change_gear(0);
        sim.set_clutch_pressure(0.25);
        let e2 = run_epoch("trx520_rolling_road_gears", 2, &mut sim, 3_000, 167, &cfg);
        sim.change_gear(1);
        sim.set_clutch_pressure(0.5);
        let e3 = run_epoch("trx520_rolling_road_gears", 3, &mut sim, 3_000, 167, &cfg);
        let road = sim.rolling_road_measurement().unwrap();
        assert!(
            road.balance_error_w.abs() < 1e-4,
            "rolling-road power balance residual {}",
            road.balance_error_w
        );
        assert!(
            road.surface_speed_m_s > 0.0 && road.absorber_power_w >= -1e-9,
            "rolling-road should drive roller without absorber motoring: {:?}",
            road
        );
        assert!(
            f64::from_bits(e3.final_rpm_bits) > 500.0,
            "rolling-road engine should stay spinning, got {}",
            f64::from_bits(e3.final_rpm_bits)
        );
        out.extend([e0, e1, e2, e3]);
    }

    // 5. Governor throttle regulation: crank to light-off -> free-running regulation.
    {
        let mut sim = build_with_unit_ir();
        sim.engine.throttle = Box::new(Governor::new(GovernorParameters {
            min_speed: units::rpm(800.0),
            max_speed: units::rpm(3200.0),
            min_velocity: -5.0,
            max_velocity: 5.0,
            k_s: 0.01,
            k_d: 20.0,
            gamma: 2.0,
        }));
        sim.engine.ignition.enabled = true;
        sim.engine.set_speed_control(0.5);
        sim.set_starter_enabled(true);
        let cfg = hash_config(&sim, true);

        let e0 = run_epoch("trx520_governor_load", 0, &mut sim, 10_000, 167, &cfg);
        sim.set_starter_enabled(false);
        let e1 = run_epoch("trx520_governor_load", 1, &mut sim, 5_000, 167, &cfg);
        assert!(
            f64::from_bits(e1.final_rpm_bits) > 1000.0,
            "governor-regulated engine should sustain >1000 RPM, got {}",
            f64::from_bits(e1.final_rpm_bits)
        );
        out.extend([e0, e1]);
    }

    out
}

fn format_tsv(rows: &[EpochFingerprint], reason: &str) -> String {
    let mut s =
        format!("# engine-sim-core golden fingerprints\n# reason: {reason}\n{TSV_HEADER}\n");
    for r in rows {
        s.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:016x}\t{:016x}\n",
            r.scenario,
            r.epoch,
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
            11,
            "expected 11 columns at line {}, got {}",
            idx + 1,
            cols.len()
        );
        let row = EpochFingerprint {
            scenario: cols[0].to_string(),
            epoch: cols[1].parse().expect("epoch"),
            steps: cols[2].parse().expect("steps"),
            samples: cols[3].parse().expect("samples"),
            config_sha: cols[4].to_string(),
            mechanics_sha: cols[5].to_string(),
            gas_sha: cols[6].to_string(),
            drivetrain_sha: cols[7].to_string(),
            audio_sha: cols[8].to_string(),
            final_rpm_bits: u64::from_str_radix(cols[9], 16).expect("final_rpm_bits"),
            max_pressure_bits: u64::from_str_radix(cols[10], 16).expect("max_pressure_bits"),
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
fn sha256_matches_fips_180_4_vectors() {
    let cases = [
        (
            "",
            "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855",
        ),
        (
            "abc",
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad",
        ),
        (
            "abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
            "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1",
        ),
    ];
    for (input, expected) in cases {
        let mut h = Sha256::new();
        h.update(input.as_bytes());
        assert_eq!(h.finish_hex(), expected, "vector {input:?}");
    }
}

#[test]
fn trx520_cam_lobe_matches_portable_maths_bit_for_bit() {
    let duration = units::angle(180.0, units::DEG);
    let gamma = 1.0;
    let lift = units::distance(200.0, units::THOU);
    let steps = 100usize;

    let std_lobe = fixture::cam_lobe(duration, gamma, lift, steps);

    let angle = duration / 4.0;
    let s = Maths::powf(2.0 * units::distance(50.0, units::THOU) / lift, 1.0 / gamma) - 1.0;
    let k = Maths::acos(s) / angle;
    let extents = constants::PI / k;
    let step = extents / (steps as f64 - 5.0);
    let mut maths_lobe = Function::new(steps * 2 + 1, 0.0);
    for i in 0..steps {
        if i == 0 {
            maths_lobe.add_sample(0.0, lift);
        } else {
            let x = i as f64 * step;
            let y = if x >= extents {
                0.0
            } else {
                lift * Maths::powf(0.5 + 0.5 * Maths::cos(k * x), gamma)
            };
            maths_lobe.add_sample(x, y);
            maths_lobe.add_sample(-x, y);
        }
    }
    maths_lobe.set_filter_radius(step);

    assert_eq!(std_lobe.len(), maths_lobe.len());
    assert_eq!(
        std_lobe.filter_radius().to_bits(),
        maths_lobe.filter_radius().to_bits()
    );
    let (d0, d1) = std_lobe.domain();
    for i in 0..=200 {
        let x = d0 + (d1 - d0) * (i as f64 / 200.0);
        assert_eq!(
            std_lobe.sample_triangle(x).to_bits(),
            maths_lobe.sample_triangle(x).to_bits(),
            "sample mismatch at i={i}, x={x}"
        );
    }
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
            "missing core golden fingerprint manifest {}: {e}",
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
            "core fingerprint drift for ({}, {}): actual_rpm={} expected_rpm={}",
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

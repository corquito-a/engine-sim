//! Bounded diagnostic of existing behavior; no production correction or retuning.
//! Run with `cargo run --release -p engine-sim-core --example numerical_audit`.
#![forbid(unsafe_code)]
#[allow(dead_code)]
mod fixture {
    include!("../fixtures/trx520.rs");
    pub fn simulator() -> Simulator {
        build_simulator()
    }
}
use engine_sim_core::{
    constants,
    gas::{GasSystem, Mix},
    units,
};

fn main() {
    println!("delay: configured_hz,length_m,nominal_s,impulse_index,observed_s,ratio");
    for hz in [5000.0, 10000.0, 20000.0, 40000.0] {
        let mut sim = fixture::simulator();
        // The simulator exposes this rate for stepping; no filter reinitialization
        // occurs on assignment. Initialization separately hardcodes 10000 Hz.
        sim.simulation_frequency = hz;
        let piston = &sim.engine.pistons[0];
        let head = &sim.engine.heads[piston.bank.index() as usize];
        let ci = piston.cylinder_index as usize;
        let exhaust = head.exhaust_system(ci).unwrap();
        let length = head.header_primary_length(ci) + sim.engine.exhausts[exhaust].length;
        let nominal = length / engine_sim_core::synth::SPEED_OF_SOUND;
        let mut found = None;
        for i in 0..10000 {
            let out = sim.delay_filters[0].fast_f(if i == 0 { 1.0 } else { 0.0 });
            if out != 0.0 {
                assert_eq!(out, 1.0);
                found = Some(i);
                break;
            }
        }
        let index = found.expect("impulse exceeded bounded sample budget");
        let observed = index as f64 / hz;
        println!(
            "delay,{hz},{length:.12},{nominal:.12},{index},{observed:.12},{:.9}",
            observed / nominal
        );
    }
    let mut sim = fixture::simulator();
    let mix = Mix::new(1.0 / 60.5, 47.0 / 60.5, 12.5 / 60.5);
    sim.engine.chambers[0].flame_event.global_mix = mix;
    sim.engine.chambers[0].flame_event.total_n = 1.0;
    let actual = sim.engine.chambers[0].last_event_afr();
    let configured_mass = sim.engine.fuel.molecular_mass();
    let independent = (12.5 * 0.0319988 + 47.0 * 0.028014) / configured_mass;
    println!("afr: configured_fuel_kg_per_mol,reported,configured_mass_basis,ratio");
    println!(
        "afr,{configured_mass:.12},{actual:.12},{independent:.12},{:.12}",
        actual / independent
    );
    sim.engine.intakes[0].system.change_mix(mix);
    let intake_report = sim.engine.get_intake_afr();
    let intake_legacy_expected = (12.5 * 0.0319988 / 0.21) / 0.11423;
    println!("intake_afr,reported,{intake_report:.12},legacy_21pct_octane_formula,{intake_legacy_expected:.12}");
    println!("flow: convention,target_mol_per_s,recovered_mol_per_s,relative_error");
    let gamma = GasSystem::heat_capacity_ratio_of(5);
    let limit = (2.0 / (gamma + 1.0)).powf(gamma / (gamma - 1.0));
    // Dimensionless cached factor: the production flow function applies R*T.
    let choked = GasSystem::choked_flow_rate(5);
    for (name, k, drop) in [
        ("carb", GasSystem::k_carb(100.0), 1.5 * units::IN_HG),
        (
            "28inH2O",
            GasSystem::k_28in_h2o(100.0),
            28.0 * units::IN_H2O,
        ),
    ] {
        let expected = 100.0 * units::SCFM;
        let recovered = GasSystem::flow_rate(
            k,
            units::ATM,
            units::ATM - drop,
            298.15,
            298.15,
            gamma,
            limit,
            choked,
        );
        println!(
            "flow,{name},{expected:.16e},{recovered:.16e},{:.9e}",
            (recovered - expected) / expected
        );
        assert!(((recovered - expected) / expected).abs() < 1e-12);
    }
    let mut checked = 0;
    let mut max_relative: f64 = 0.0;
    for dof in [3, 5, 6] {
        let g = GasSystem::heat_capacity_ratio_of(dof);
        let critical = (2.0 / (g + 1.0)).powf(g / (g - 1.0));
        for ratio in [
            0.01,
            0.2,
            critical * (1.0 - 1e-8),
            critical,
            critical * (1.0 + 1e-8),
            0.8,
            0.99,
        ] {
            for t in [250.0_f64, 298.15, 900.0] {
                let p = 101325.0;
                let r = ratio.max(critical);
                let reference = p
                    * (2.0 * g / (g - 1.0) / (constants::R * t)
                        * (r.powf(2.0 / g) - r.powf((g + 1.0) / g)))
                    .sqrt();
                let actual = GasSystem::flow_rate(
                    1.0,
                    p,
                    p * ratio,
                    t,
                    t,
                    g,
                    GasSystem::choked_flow_limit(dof),
                    GasSystem::choked_flow_rate(dof),
                );
                let reverse = GasSystem::flow_rate(
                    1.0,
                    p * ratio,
                    p,
                    t,
                    t,
                    g,
                    GasSystem::choked_flow_limit(dof),
                    GasSystem::choked_flow_rate(dof),
                );
                let error = ((actual - reference) / reference).abs();
                assert!(error < 1e-12, "flow reference discrepancy");
                assert_eq!(actual.to_bits(), (-reverse).to_bits());
                max_relative = max_relative.max(error);
                checked += 1;
            }
        }
    }
    println!("flow_sweep,{checked},max_relative_error,{max_relative:.12e}");
}

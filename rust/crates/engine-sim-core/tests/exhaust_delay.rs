//! Isolated opt-in timing checks, not golden replacements.
#![forbid(unsafe_code)]
#[allow(dead_code)]
mod fixture {
    include!("../fixtures/trx520.rs");
    pub fn simulator() -> Simulator {
        build_simulator()
    }
}

fn impulse_index(sim: &mut engine_sim_core::simulator::Simulator) -> usize {
    for i in 0..10000 {
        let y = sim.delay_filters[0].fast_f(if i == 0 { 1.0 } else { 0.0 });
        if y != 0.0 {
            assert_eq!(y, 1.0);
            return i;
        }
    }
    panic!("impulse exceeded sample budget");
}

#[test]
fn corrected_delay_tracks_sample_rate_legacy_does_not() {
    for hz in [5000.0, 10000.0, 20000.0, 40000.0] {
        let mut sim = fixture::simulator();
        assert!(!sim.corrected_exhaust_delay());
        sim.simulation_frequency = hz;
        assert_eq!(impulse_index(&mut sim), 18);
        sim.set_corrected_exhaust_delay(true);
        // At 10 kHz switching need not reset an already correctly timed filter.
        if hz == 10000.0 {
            continue;
        }
        assert_eq!(
            impulse_index(&mut sim),
            (0.616726637934 / 343.0 * hz).round() as usize
        );
        sim.set_corrected_exhaust_delay(false);
        assert_eq!(impulse_index(&mut sim), 18);
    }
}

#[test]
fn correction_retimes_after_rate_change_and_repeated_enable_keeps_history() {
    let mut sim = fixture::simulator();
    sim.simulation_frequency = 20000.0;
    sim.set_corrected_exhaust_delay(true);
    assert_eq!(sim.delay_filters[0].fast_f(1.0), 0.0);
    sim.set_corrected_exhaust_delay(true);
    for _ in 1..36 {
        assert_eq!(sim.delay_filters[0].fast_f(0.0), 0.0);
    }
    assert_eq!(sim.delay_filters[0].fast_f(0.0), 1.0);
    sim.simulation_frequency = 40000.0;
    sim.write_to_synthesizer(); // production rate synchronization, adds one zero
    assert_eq!(impulse_index(&mut sim), 72);
}

#[test]
fn audio_toggle_does_not_change_physics_state() {
    let mut a = fixture::simulator();
    let mut b = fixture::simulator();
    a.simulation_frequency = 20000.0;
    b.simulation_frequency = 20000.0;
    b.set_corrected_exhaust_delay(true);
    a.set_starter_enabled(true);
    b.set_starter_enabled(true);
    for step in 0..1000 {
        if step == 500 {
            b.set_corrected_exhaust_delay(false);
        }
        for sim in [&mut a, &mut b] {
            assert!(sim.start_frame(sim.get_timestep() * 0.1));
            while sim.simulate_step() {}
            sim.end_frame();
        }
        for (left, right) in a.solver.bodies.iter().zip(&b.solver.bodies) {
            for (x, y) in [
                (left.p_x, right.p_x),
                (left.p_y, right.p_y),
                (left.v_x, right.v_x),
                (left.v_y, right.v_y),
                (left.theta, right.theta),
                (left.v_theta, right.v_theta),
            ] {
                assert_eq!(x.to_bits(), y.to_bits());
            }
        }
        assert_eq!(
            a.engine.get_rpm(&a.solver.bodies).to_bits(),
            b.engine.get_rpm(&b.solver.bodies).to_bits()
        );
        assert_eq!(
            a.engine.chambers[0].system.pressure().to_bits(),
            b.engine.chambers[0].system.pressure().to_bits()
        );
    }
}

#[test]
fn interleaved_simulators_restore_the_calling_threads_pi_convention() {
    use engine_sim_core::constants::{self, PiScope};
    let mut legacy = fixture::simulator();
    let mut corrected = {
        let _scope = PiScope::enter(true);
        fixture::simulator()
    };
    assert!(!legacy.corrected_pi());
    assert!(corrected.corrected_pi());
    for _ in 0..8 {
        corrected.step(1);
        assert_eq!(constants::pi().to_bits(), constants::PI.to_bits());
        legacy.step(1);
        assert_eq!(constants::pi().to_bits(), constants::PI.to_bits());
    }
    let _scope = PiScope::enter(true);
    legacy.step(1);
    assert_eq!(constants::pi().to_bits(), std::f64::consts::PI.to_bits());
}

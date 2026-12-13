//! Boundary and edge-case invariants for `engine-sim-core`.

include!("../fixtures/trx520.rs");

use engine_sim_core::pacing::checked_steps_for_frame;

#[test]
fn ignition_module_respects_rev_limiter_and_bidirectional_crank_crossing() {
    let mut timing = Function::new(2, 10.0);
    timing.add_sample(0.0, 0.0);
    timing.add_sample(500.0, 0.2);

    let mut ig = IgnitionModule::new(2, Arc::new(timing), 100.0, 0.05);
    ig.set_firing_order(0, 1.0);
    ig.set_firing_order(1, 3.0);
    ig.enabled = true;
    ig.reset(0.5);

    // Normal CW crank crossing angle 1.0 triggers cylinder 0.
    ig.update(0.001, 1.2, -50.0);
    assert!(ig.plugs[0].ignition_event);
    assert!(!ig.plugs[1].ignition_event);

    ig.reset_ignition_events();
    // Crossing rev limit arms limiter timer; subsequent step suppresses spark.
    ig.update(0.001, 2.8, -150.0);
    assert!(ig.rev_limit_timer > 0.0);
    ig.reset_ignition_events();
    ig.update(0.001, 3.2, -50.0);
    assert!(!ig.plugs[1].ignition_event);

    // Waiting past limiter_duration restores normal spark firing (CCW branch too).
    ig.update(0.1, 3.5, 50.0);
    assert_eq!(ig.rev_limit_timer, 0.0);
    ig.reset_ignition_events();
    ig.update(0.001, 2.9, 50.0);
    assert!(ig.plugs[1].ignition_event);
}

#[test]
fn pacing_and_simulator_handle_extreme_and_zero_durations() {
    assert_eq!(checked_steps_for_frame(0, 0.1, 0.1), Some(0));
    assert_eq!(checked_steps_for_frame(1, 0.2, 0.1), Some(0));
    assert_eq!(checked_steps_for_frame(usize::MAX, 0.0, 0.1), None);

    let mut sim = build_simulator();
    // Zero-duration frame with empty audio queue steers up by 1 step `(0 + 1) * 1.1 -> 1`
    // and completes cleanly with all body/chamber states finite.
    assert!(sim.start_frame(0.0));
    assert_eq!(sim.simulation_steps(), 1);
    while sim.simulate_step() {}
    sim.end_frame();

    // Non-finite and negative frame durations fail without mutating steps.
    for bad_dt in [f64::NAN, -0.01, f64::INFINITY] {
        assert!(!sim.start_frame(bad_dt));
        assert_eq!(sim.simulation_steps(), 0);
    }

    // Shifting beyond gear count or negative gear stays finite.
    sim.change_gear(-1);
    sim.change_gear(0);
    sim.change_gear(999);
    assert!(sim.start_frame(1.0 / 60.0));
    while sim.simulate_step() {}
    sim.end_frame();
    assert!(sim.engine.get_rpm(&sim.solver.bodies).is_finite());
}

#[test]
fn units_roundtrip_core_automotive_quantities() {
    let torque = units::torque(100.0, units::FT_LB);
    assert!((torque - 100.0 * units::FOOT * units::LBF).abs() < 1e-12);
    assert!((units::convert(torque, units::FT_LB) - 100.0).abs() < 1e-12);

    let rpm_val = 6000.0;
    let rad_s = units::rpm(rpm_val);
    assert!((units::to_rpm(rad_s) - rpm_val).abs() < 1e-9);

    let p = units::pressure(14.696, units::PSI);
    assert!((p / units::ATM - 1.0).abs() < 1e-3);
    assert!((units::to_psia(units::psia(5.0)) - 5.0).abs() < 1e-12);
}

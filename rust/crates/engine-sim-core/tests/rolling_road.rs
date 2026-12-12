//! Opt-in extension tests; no golden re-recording or default-path tolerance.
#[allow(dead_code)]
mod fixture {
    include!("../fixtures/trx520.rs");
    pub fn make() -> Simulator {
        build_simulator()
    }
}
use engine_sim_core::{rolling_road::RollingRoadConfig, Simulator};
fn bodies(sim: &Simulator) -> Vec<[u64; 8]> {
    sim.solver
        .bodies
        .iter()
        .map(|b| {
            [
                b.p_x.to_bits(),
                b.p_y.to_bits(),
                b.v_x.to_bits(),
                b.v_y.to_bits(),
                b.theta.to_bits(),
                b.v_theta.to_bits(),
                b.m.to_bits(),
                b.i.to_bits(),
            ]
        })
        .collect()
}
#[test]
fn configured_but_disabled_path_is_bit_identical_to_reference_including_pcm() {
    let mut reference = fixture::make();
    let mut configured = fixture::make();
    configured
        .configure_rolling_road(RollingRoadConfig::default())
        .unwrap();
    for sim in [&mut reference, &mut configured] {
        sim.set_starter_enabled(true);
        sim.engine.ignition.enabled = true;
        sim.engine.set_speed_control(0.4);
        sim.change_gear(0);
        sim.set_clutch_pressure(0.6);
    }
    for _ in 0..8 {
        for sim in [&mut reference, &mut configured] {
            sim.step(200);
            sim.render_audio_block();
        }
        assert_eq!(bodies(&reference), bodies(&configured));
        assert_eq!(
            reference.dyno_torque_samples.map(f64::to_bits),
            configured.dyno_torque_samples.map(f64::to_bits)
        );
        let mut a = [0i16; 4096];
        let mut b = a;
        let na = reference.read_audio_output(&mut a);
        let nb = configured.read_audio_output(&mut b);
        assert_eq!(na, nb);
        assert_eq!(a, b);
    }
}
#[test]
fn activation_replaces_drag_without_extra_solver_rows_and_restore_preserves_speed() {
    let mut sim = fixture::make();
    sim.configure_rolling_road(RollingRoadConfig::default())
        .unwrap();
    sim.change_gear(0);
    let body = sim.vehicle_mass_body;
    sim.solver.bodies[body].v_theta = -30.;
    let speed = sim.measured_surface_speed();
    let rows = sim.solver.constraints.len();
    let count = sim.solver.bodies.len();
    sim.set_rolling_road_enabled(true).unwrap();
    assert!(sim.rolling_road_active());
    assert_eq!(sim.solver.constraints.len(), rows);
    assert_eq!(sim.solver.bodies.len(), count);
    assert!((sim.measured_surface_speed() - speed).abs() < 1e-12);
    assert!(sim
        .configure_rolling_road(RollingRoadConfig::default())
        .is_err());
    sim.set_rolling_road_enabled(false).unwrap();
    assert!(!sim.rolling_road_active());
    assert_eq!(sim.solver.constraints.len(), rows);
    assert!((sim.measured_surface_speed() - speed).abs() < 1e-12);
}
#[test]
fn shifts_preserve_surface_speed_and_real_solver_power_balance_in_every_gear() {
    let mut sim = fixture::make();
    sim.configure_rolling_road(RollingRoadConfig::default())
        .unwrap();
    sim.change_gear(0);
    sim.set_starter_enabled(true);
    sim.set_clutch_pressure(1.);
    sim.engine.ignition.enabled = true;
    sim.engine.set_speed_control(0.5);
    sim.set_rolling_road_enabled(true).unwrap();
    let count = sim.transmission.lock().unwrap().gear_ratios.len();
    for gear in 0..count {
        let speed = sim.measured_surface_speed();
        sim.change_gear(gear as i32);
        // The model's physical speed must survive a change of virtual coordinate.
        assert!((sim.measured_surface_speed() - speed).abs() < 1e-10);
        sim.step(1);
        let after = sim.measured_surface_speed();
        assert!((after - speed).abs() < 0.1);
        sim.step(300);
        let r = sim.rolling_road_measurement().unwrap();
        assert!(r.seconds > 0.);
        assert!(r.crank_power_w.is_finite() && r.wheel_power_w.is_finite());
        assert!(r.balance_error_w.abs() < 1e-4, "gear {}: {r:?}", gear + 1);
        assert!(r.absorber_power_w >= -1e-6, "brake must not motor: {r:?}");
        assert!((r.wheel_power_w - r.absorber_power_w - r.roller_storage_w).abs() < 1e-8);
    }
}
#[test]
fn hold_does_not_motor_a_stationary_roller_and_neutral_does_not_advance_target() {
    let mut sim = fixture::make();
    sim.configure_rolling_road(RollingRoadConfig::default())
        .unwrap();
    sim.set_rolling_road_enabled(true).unwrap();
    sim.set_rolling_road_hold(true);
    sim.step(200);
    let r = sim.rolling_road_measurement().unwrap();
    assert!(r.surface_speed_m_s.abs() < 1e-10);
    assert!(r.absorber_power_w.abs() < 1e-10);
    let target = r.target_surface_speed_m_s;
    sim.set_rolling_road_hold(false);
    sim.step(200);
    assert_eq!(
        sim.rolling_road_measurement()
            .unwrap()
            .target_surface_speed_m_s,
        target
    );
}

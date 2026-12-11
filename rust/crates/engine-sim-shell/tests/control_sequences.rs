//! Bounded controller integration with a real simulator and no window/device.
include!("../../engine-sim-core/fixtures/trx520.rs");
use engine_sim_app::input::Key;
use engine_sim_shell::{apply, Controls};

#[test]
fn held_controls_release_and_edge_actions_toggle_only_on_new_presses() {
    let mut sim = build_simulator();
    let mut controls = Controls::default();
    let original_ignition = sim.engine.ignition.enabled;
    let held = [Key::S, Key::R, Key::N3, Key::Shift, Key::A, Key::D];
    apply(&mut controls, &held, &mut sim, 1.0 / 60.0);
    assert!(controls.starter_enabled);
    assert_eq!(controls.control, 0.5);
    assert_eq!(sim.simulation_speed, 0.005);
    assert_eq!(controls.target_clutch, 0.0);
    assert_eq!(sim.engine.ignition.enabled, !original_ignition);
    assert!(controls.dyno_enabled);
    apply(&mut controls, &held, &mut sim, 1.0 / 60.0);
    assert_eq!(controls.control, 0.75);
    assert_eq!(sim.engine.ignition.enabled, !original_ignition);
    assert!(controls.dyno_enabled);
    // Window.keys supplies [] when focus is lost. Held controls must release,
    // while explicit toggles retain their state across the release frame.
    apply(&mut controls, &[], &mut sim, 1.0 / 60.0);
    assert!(!controls.starter_enabled);
    assert_eq!(controls.target_control, 0.0);
    assert_eq!(controls.control, 0.375);
    assert_eq!(sim.simulation_speed, 1.0);
    assert_eq!(controls.target_clutch, 1.0);
    assert_eq!(sim.engine.ignition.enabled, !original_ignition);
    assert!(controls.dyno_enabled);
    apply(&mut controls, &[Key::A, Key::D], &mut sim, 1.0 / 60.0);
    assert_eq!(sim.engine.ignition.enabled, original_ignition);
    assert!(!controls.dyno_enabled);
}

#[test]
fn losing_fine_control_modifier_does_not_latch_the_throttle_target() {
    let mut sim = build_simulator();
    let mut controls = Controls::default();
    apply(&mut controls, &[Key::Space, Key::R], &mut sim, 1.0 / 60.0);
    apply(&mut controls, &[Key::Space], &mut sim, 1.0 / 60.0);
    assert_eq!(controls.target_control, 1.0);
    assert_eq!(controls.control, 0.75);
    apply(&mut controls, &[], &mut sim, 1.0 / 60.0);
    assert_eq!(controls.target_control, 0.0);
    assert_eq!(controls.control, 0.375);
}

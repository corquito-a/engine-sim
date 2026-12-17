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

#[test]
fn approved_dashboard_renders_loaded_engine_without_advancing_it() {
    use engine_sim_shell::dashboard::Colours;
    use engine_sim_shell::{Dashboard, Framebuffer, History, Readout};
    let sim = build_simulator();
    let before = sim.engine.get_rpm(&sim.solver.bodies);
    let dashboard = Dashboard::new(1280, 800, Colours::default_palette()).with_engine(&sim);
    let mut frame = Framebuffer::new(1280, 800);
    let readout = Readout::from_simulator(&sim, 0.0);
    let mut history = History::new(240);
    history.push(&readout);
    dashboard.draw(&mut frame, &readout, &history);
    let first = frame.xorshift();
    dashboard.draw(&mut frame, &readout, &history);
    assert_eq!(first, frame.xorshift());
    assert_eq!(before, sim.engine.get_rpm(&sim.solver.bodies));
}

#[test]
fn time_history_and_measured_dyno_have_independent_bounded_domains() {
    use engine_sim_shell::{History, Readout};
    let mut h = History::new(3);
    for i in 0..8 {
        h.push(&Readout {
            engine_time: i as f64,
            rpm: 1000. + i as f64 * 100.,
            torque: 40.,
            power: 8.,
            dyno: i < 4,
            ..Readout::default()
        });
    }
    assert_eq!(h.samples().count(), 3);
    assert_eq!(h.samples().next().unwrap().engine_time, 5.);
    let points: Vec<_> = h.dyno_points().collect();
    assert_eq!(points.len(), 3);
    assert_eq!(points[0].0, 1100.);
    assert_eq!(points[2].0, 1300.);
}

#[test]
fn engine_reload_is_prepared_safely_and_failure_leaves_running_state_alone() {
    use engine_sim_cli::Options;
    use engine_sim_shell::engine_loader::prepare;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap();
    let script = root.join("assets/main.mr");
    let options = Options {
        search: vec![
            root.join("es").to_str().unwrap().into(),
            root.join("assets").to_str().unwrap().into(),
        ],
        fps: 75.,
        async_audio: false,
        throttle: 1.,
        dyno: Some(5000.),
        gear: Some(6),
        ..Options::default()
    };
    let mut prepared = prepare(script.to_str().unwrap(), &options).unwrap();
    assert!(!prepared.simulator.engine.ignition.enabled);
    assert!(!prepared.options.ignition);
    assert_eq!(prepared.options.starter_seconds, 0.);
    assert_eq!(prepared.options.throttle, 0.);
    assert_eq!(prepared.options.dyno, None);
    assert_eq!(prepared.options.gear, None);
    assert_eq!(prepared.options.fps, 75.);
    assert_eq!(prepared.options.search, options.search);
    assert!(!prepared.options.async_audio);
    assert_eq!(prepared.simulator.transmission.lock().unwrap().gear, -1);
    let bank_count = prepared.simulator.engine.banks.len();
    let before = prepared
        .simulator
        .engine
        .get_rpm(&prepared.simulator.solver.bodies);
    assert!(prepare(
        root.join("assets/missing-engine.mr").to_str().unwrap(),
        &options
    )
    .is_err());
    assert_eq!(prepared.simulator.engine.banks.len(), bank_count);
    assert_eq!(
        prepared
            .simulator
            .engine
            .get_rpm(&prepared.simulator.solver.bodies),
        before
    );
    // The candidate remains runnable after a different load has failed.
    assert!(prepared.simulator.start_frame(1. / 75.));
    while prepared.simulator.simulate_step() {}
    prepared.simulator.end_frame();
}

#[test]
fn reload_reports_parse_and_build_failures_before_replacing_anything() {
    use engine_sim_cli::Options;
    use engine_sim_shell::engine_loader::prepare;
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../..")
        .canonicalize()
        .unwrap();
    let dir = std::env::temp_dir().join(format!("engine-sim-reload-errors-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let options = Options {
        search: vec![root.join("es").to_str().unwrap().into()],
        async_audio: false,
        ..Options::default()
    };
    for (file, contents) in [
        ("parse.mr", "public node broken {"),
        ("build.mr", "import \"engine_sim.mr\"\n"),
    ] {
        let path = dir.join(file);
        std::fs::write(&path, contents).unwrap();
        assert!(
            prepare(path.to_str().unwrap(), &options).is_err(),
            "{file} unexpectedly built"
        );
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn schematic_uses_loaded_dimensions_port_wiring_and_real_solver_endpoints() {
    use engine_sim_shell::schematic::Schematic;
    use engine_sim_shell::{Framebuffer, Rgba8};
    let mut sim = build_simulator();
    let before: Vec<_> = sim
        .solver
        .bodies
        .iter()
        .map(|b| (b.p_x, b.p_y, b.theta, b.v_x, b.v_y, b.v_theta))
        .collect();
    let mut drawing = Schematic::from_simulator(&sim);
    assert_eq!(drawing.banks.len(), sim.engine.banks.len());
    assert_eq!(drawing.cylinders.len(), sim.engine.pistons.len());
    assert_eq!(drawing.intake_count, sim.engine.intakes.len());
    assert_eq!(drawing.exhaust_count, sim.engine.exhausts.len());
    for (b, loaded) in drawing.banks.iter().zip(&sim.engine.banks) {
        assert_eq!(b.bore, loaded.bore());
        assert_eq!(b.deck, loaded.deck_height());
        assert_eq!(b.axis, (loaded.dx(), loaded.dy()));
    }
    for (c, p) in drawing.cylinders.iter().zip(&sim.engine.pistons) {
        let body = &sim.solver.bodies[p.body];
        assert_eq!(c.piston, Some((body.p_x, body.p_y)));
        assert_eq!(c.wrist, Some(body.local_to_world(0., p.wrist_pin_location)));
        let rod = &sim.solver.bodies[p.rod.body.get()];
        assert_eq!(
            c.rod_end,
            Some(rod.local_to_world(0., p.rod.big_end_local()))
        );
        let head = sim
            .engine
            .heads
            .iter()
            .find(|h| std::sync::Arc::ptr_eq(&h.bank, &p.bank))
            .unwrap();
        assert_eq!(c.intake, head.intake(p.cylinder_index as usize));
        assert_eq!(c.exhaust, head.exhaust_system(p.cylinder_index as usize));
    }
    let mut frame = Framebuffer::new(1280, 800);
    frame.clear(Rgba8::WHITE);
    drawing.draw(&mut frame);
    assert_eq!(
        before,
        sim.solver
            .bodies
            .iter()
            .map(|b| (b.p_x, b.p_y, b.theta, b.v_x, b.v_y, b.v_theta))
            .collect::<Vec<_>>(),
        "reading/drawing must not step the solver"
    );
    let old = drawing
        .cylinders
        .iter()
        .map(|c| c.piston)
        .collect::<Vec<_>>();
    sim.set_starter_enabled(true);
    for _ in 0..3 {
        assert!(sim.start_frame(1. / 60.));
        while sim.simulate_step() {}
        sim.end_frame();
    }
    drawing.update_pose(&sim);
    assert_ne!(
        old,
        drawing
            .cylinders
            .iter()
            .map(|c| c.piston)
            .collect::<Vec<_>>()
    );
    // Even extreme finite poses must do bounded work and never bleed into the
    // instruments/telemetry/footer. Canvas coordinates are clipped before lines.
    for c in &mut drawing.cylinders {
        c.piston = Some((1e300, -1e300));
        c.wrist = Some((f64::MAX, f64::MAX));
        c.rod_end = Some((-f64::MAX, -f64::MAX));
    }
    frame.clear(Rgba8::rgb(11, 22, 33));
    drawing.draw(&mut frame);
    for y in 0..800 {
        for x in 0..1280 {
            if !(480..938).contains(&x) || !(112..456).contains(&y) {
                let at = (y * 1280 + x) * 4;
                assert_eq!(&frame.pixels()[at..at + 4], &[11, 22, 33, 255]);
            }
        }
    }
}

#[test]
fn selected_dyno_run_does_not_mix_live_history_values_or_power_scales() {
    use engine_sim_shell::telemetry::{Channel, DynoAction, Telemetry};
    use engine_sim_shell::{History, Readout};
    let ui = Telemetry::default();
    let mut h = History::new(16);
    h.push(&Readout {
        engine_time: 1.,
        rpm: 3000.,
        torque: -100.,
        power: -20.,
        dyno: true,
        ..Default::default()
    });
    h.push(&Readout {
        engine_time: 2.,
        dyno: false,
        ..Default::default()
    });
    let live = Readout {
        engine_time: 3.,
        rpm: 6000.,
        torque: -6000.,
        power: -5000.,
        dyno: true,
        ..Default::default()
    };
    h.push(&live);
    assert_eq!(h.dyno_run_count(), 2);
    h.apply_dyno_action(DynoAction::Previous);
    assert_eq!(h.dyno_latest_point(), Some(&(3000., -100., -20.)));
    assert_eq!(ui.readout(Channel::Dyno, &live, &h), Some(-100.));
    assert_eq!(ui.bounds(Channel::Power, &live, &h, true), (-150., 150.));
    assert_eq!(ui.bounds(Channel::Dyno, &live, &h, false), (-300., 300.));
    let time_samples = h.samples().count();
    h.apply_dyno_action(DynoAction::Clear);
    assert_eq!(h.dyno_run_count(), 0);
    assert_eq!(h.samples().count(), time_samples);
    assert_eq!(ui.readout(Channel::Dyno, &live, &h), None);
}

#[test]
fn displayed_channels_use_live_sources_and_correct_engine_conventions() {
    use engine_sim_shell::{telemetry::Channel, Readout};
    let mut sim = build_simulator();
    for (raw, wanted) in [(1., 0.), (0., 1.), (0.25, 0.75)] {
        sim.engine.set_throttle(raw);
        let r = Readout::from_simulator(&sim, 0.);
        assert_eq!(r.throttle, wanted);
        assert_eq!(Channel::Throttle.value(&r), wanted * 100.);
    }
    let r = Readout::from_simulator(&sim, 0.);
    let t = sim.transmission.lock().unwrap();
    assert_eq!(r.gear, t.gear);
    assert_eq!(r.gear_count, t.gear_ratios.len());
    assert_eq!(r.clutch, t.clutch_pressure);
    assert_eq!(r.speed, sim.vehicle.get_speed(&sim.solver.bodies) * 3.6);
    assert_eq!(
        r.manifold_pressure,
        sim.engine.get_manifold_pressure() / 1000.
    );
    assert_eq!(
        r.fuel_used,
        sim.engine.get_total_volume_fuel_consumed() * 1000.
    );
    // Before any completed physics steps, collector-to-atmosphere outlet flow is unavailable.
    assert!(r.exhaust_flow.is_nan());
    drop(t);

    // After completed steps with pressurized exhaust collector, exhaust_flow matches
    // the simulator's completed-interval collector_to_atmosphere rate (not chamber instantaneous flow).
    let vol = sim.engine.exhausts[0].system.volume();
    sim.engine.exhausts[0].system.initialize(
        engine_sim_core::units::pressure(1.5, engine_sim_core::units::ATM),
        vol,
        600.0,
        engine_sim_core::Mix::DEFAULT,
        5,
    );
    sim.step(16);
    let r_after = Readout::from_simulator(&sim, 16.0 * sim.get_timestep());
    let expected = sim
        .collector_to_atmosphere_outlet_flow()
        .net_actual_litres_per_s()
        .expect("completed steps should produce valid collector outlet flow");
    assert_eq!(r_after.exhaust_flow, expected);
    assert!(r_after.exhaust_flow > 0.0);

    // Zero-step frame must immediately become unavailable (NaN), not retain stale flow.
    sim.step(0);
    let r_zero = Readout::from_simulator(&sim, 16.0 * sim.get_timestep());
    assert!(r_zero.exhaust_flow.is_nan());
}

#[test]
fn numeric_telemetry_averages_continuous_channels_without_mutating_history() {
    use engine_sim_shell::telemetry::{Channel, UnitSystem};
    use engine_sim_shell::{History, Readout};
    let mut history = History::new(240);
    for (time, value) in [(0., 0.), (0.05, 10.), (0.10, 30.), (0.15, 50.)] {
        history.push(&Readout {
            engine_time: time,
            exhaust_flow: value,
            manifold_pressure: value,
            throttle: 0.257,
            ..Default::default()
        });
    }
    let current = *history.samples().last().unwrap();
    // Available history: 10, 30 and 50 for 0.05s each (right-endpoint samples).
    for channel in [Channel::Flow, Channel::ManifoldPressure] {
        assert!((history.numeric_value(channel, &current) - 30.).abs() < 1e-10);
    }
    assert_eq!(history.numeric_value(Channel::Throttle, &current), 25.7);
    assert_eq!(
        UnitSystem::Metric.format_value(Channel::Throttle, 25.7),
        "26 %"
    );
    assert_eq!(history.samples().last().unwrap().exhaust_flow, 50.);
    let invalid = Readout {
        exhaust_flow: f64::NAN,
        ..current
    };
    assert!(history.numeric_value(Channel::Flow, &invalid).is_nan());
    let restarted = Readout {
        engine_time: 0.,
        exhaust_flow: 7.,
        ..current
    };
    assert_eq!(history.numeric_value(Channel::Flow, &restarted), 7.);
    assert_eq!(
        History::new(240).numeric_value(Channel::Flow, &current),
        50.
    );
}

//! Device-free runner start/stop and sink lifecycle tests.
include!("../../engine-sim-core/fixtures/trx520.rs");
use engine_sim_cli::{simulate, AudioSink, NoController, Options};

#[derive(Default)]
struct Sink {
    samples: usize,
    closes: usize,
    refuse: bool,
}
impl AudioSink for Sink {
    fn write(&mut self, samples: &[i16]) -> usize {
        let accepted = if self.refuse { 0 } else { samples.len() };
        self.samples += accepted;
        accepted
    }
    fn latency_samples(&self) -> usize {
        0
    }
    fn close(&mut self) {
        self.closes += 1;
    }
}

fn simulator(asynchronous: bool) -> Simulator {
    let mut sim = build_simulator();
    sim.synthesizer
        .initialize_impulse_response(&[i16::MAX], 1.0, 0);
    sim.set_starter_enabled(true);
    sim.set_async_audio(asynchronous);
    sim
}

#[test]
fn successive_runs_request_additional_audio_not_an_absolute_lifetime_target() {
    for asynchronous in [false, true] {
        let options = Options {
            seconds: 0.03,
            async_audio: asynchronous,
            ..Options::default()
        };
        let mut sim = simulator(asynchronous);
        let mut controller = NoController;
        for _ in 0..3 {
            let before = sim.rendered_samples();
            let mut sink = Sink::default();
            let run = simulate(&mut sim, &options, &mut sink, &mut controller);
            assert!(!run.rows.is_empty(), "each call must advance a new run");
            assert!(run.written_samples > 0);
            assert!(sim.rendered_samples() - before >= (options.seconds * 44100.0) as usize);
            assert_eq!(run.stop_reason, engine_sim_cli::StopReason::DurationReached);
            assert!(run.ensure_complete().is_ok());
            assert_eq!(run.written_samples, sink.samples);
            assert_eq!(sink.closes, 1);
        }
    }
}

#[test]
fn stopping_before_first_frame_and_a_refusing_sink_close_exactly_once() {
    for asynchronous in [false, true] {
        for seconds in [0.0, 0.03] {
            let mut sim = simulator(asynchronous);
            let options = Options {
                seconds,
                async_audio: asynchronous,
                ..Options::default()
            };
            let mut sink = Sink {
                refuse: true,
                ..Sink::default()
            };
            let run = simulate(&mut sim, &options, &mut sink, &mut NoController);
            assert_eq!(run.written_samples, 0);
            assert_eq!(sink.closes, 1);
            if seconds == 0.0 {
                assert!(run.rows.is_empty());
                assert_eq!(sim.rendered_samples(), 0);
            } else {
                assert!(!run.rows.is_empty());
                assert!(run.rows.len() < 30, "sink refusal must not spin");
            }
            sim.set_async_audio(false);
            let mut tail = [99; 16];
            assert_eq!(sim.read_audio_output(&mut tail), 0);
        }
    }
}

#[test]
fn sink_overclaims_cannot_overflow_sample_accounting() {
    struct Overclaims {
        closed: usize,
    }
    impl AudioSink for Overclaims {
        fn write(&mut self, _: &[i16]) -> usize {
            usize::MAX
        }
        fn latency_samples(&self) -> usize {
            0
        }
        fn close(&mut self) {
            self.closed += 1;
        }
    }
    for asynchronous in [false, true] {
        let mut sim = simulator(asynchronous);
        let options = Options {
            seconds: 0.03,
            async_audio: asynchronous,
            ..Options::default()
        };
        let mut sink = Overclaims { closed: 0 };
        let run = simulate(&mut sim, &options, &mut sink, &mut NoController);
        assert_eq!(run.written_samples, sim.rendered_samples());
        assert_eq!(sink.closed, 1);
    }
}

#[test]
fn stopping_drains_all_queued_output_before_closing_the_sink() {
    for asynchronous in [false, true] {
        let mut sim = simulator(false);
        let queued: Vec<i16> = (0..20_000)
            .map(|index| (index % 1000) as i16 - 500)
            .collect();
        sim.synthesizer.write_audio_output(&queued);
        sim.set_async_audio(asynchronous);
        let options = Options {
            seconds: 0.0,
            async_audio: asynchronous,
            ..Options::default()
        };
        let mut sink = engine_sim_cli::Collector::default();
        let run = simulate(&mut sim, &options, &mut sink, &mut NoController);
        assert!(run.rows.is_empty());
        assert_eq!(run.written_samples, queued.len());
        assert_eq!(sink.samples, queued);
        let mut tail = [0; 1];
        assert_eq!(sim.read_audio_output(&mut tail), 0);
    }
}

#[test]
fn cooperative_stop_drains_and_closes_before_return_in_both_audio_modes() {
    use engine_sim_cli::Controller;
    struct Stop {
        calls: usize,
        at: usize,
    }
    impl Controller for Stop {
        fn frame(&mut self, _: &mut Simulator, _: f64) {
            self.calls += 1;
        }
        fn stop_requested(&self) -> bool {
            self.calls >= self.at
        }
    }
    for asynchronous in [false, true] {
        // at=0 cancels before any callback; at=1 cancels in the first callback;
        // at=4 leaves the preceding frame's worker render in flight.
        for at in [0, 1, 4] {
            let mut sim = simulator(asynchronous);
            let options = Options {
                seconds: 0.5,
                async_audio: asynchronous,
                ..Options::default()
            };
            let mut stop = Stop { calls: 0, at };
            let mut sink = Sink::default();
            let run = simulate(&mut sim, &options, &mut sink, &mut stop);
            assert_eq!(run.stop_reason, engine_sim_cli::StopReason::Cancelled);
            assert!(run.ensure_complete().is_ok());
            assert_eq!(stop.calls, at);
            assert_eq!(run.rows.len(), at.saturating_sub(1));
            assert_eq!(sink.closes, 1);
            assert_eq!(sink.samples, sim.rendered_samples());
            assert_eq!(run.written_samples, sink.samples);
            let mut tail = [99; 16];
            assert_eq!(sim.read_audio_output(&mut tail), 0);
            assert_eq!(tail, [0; 16]);
            // A stopped simulator remains usable, with no poisoned worker.
            let run = simulate(&mut sim, &options, &mut Sink::default(), &mut NoController);
            assert!(!run.rows.is_empty());
        }
    }
}

#[test]
fn cancellation_before_first_frame_drains_existing_backlog_even_if_sink_refuses() {
    struct AlreadyStopped;
    impl engine_sim_cli::Controller for AlreadyStopped {
        fn frame(&mut self, _: &mut Simulator, _: f64) {
            panic!("must not start a frame");
        }
        fn stop_requested(&self) -> bool {
            true
        }
    }
    for asynchronous in [false, true] {
        for refuse in [false, true] {
            let mut sim = simulator(false);
            sim.synthesizer.write_audio_output(&vec![123; 20_000]);
            sim.set_async_audio(asynchronous);
            let options = Options {
                seconds: 1.0,
                async_audio: asynchronous,
                ..Options::default()
            };
            let mut sink = Sink {
                refuse,
                ..Sink::default()
            };
            let run = simulate(&mut sim, &options, &mut sink, &mut AlreadyStopped);
            assert!(run.rows.is_empty());
            assert_eq!(run.written_samples, if refuse { 0 } else { 20_000 });
            assert_eq!(sink.closes, 1);
            let mut tail = [99; 1];
            assert_eq!(sim.read_audio_output(&mut tail), 0);
        }
    }
}

#[test]
fn cancellation_restart_and_mode_switch_matrix_matches_inline_bytes_and_state() {
    struct StopAt {
        calls: usize,
        limit: usize,
    }
    impl engine_sim_cli::Controller for StopAt {
        fn frame(&mut self, _: &mut Simulator, _: f64) {
            self.calls += 1;
        }
        fn stop_requested(&self) -> bool {
            self.calls >= self.limit
        }
    }
    #[derive(Default)]
    struct Capture {
        samples: Vec<i16>,
        closes: usize,
    }
    impl AudioSink for Capture {
        fn write(&mut self, samples: &[i16]) -> usize {
            self.samples.extend_from_slice(samples);
            samples.len()
        }
        fn latency_samples(&self) -> usize {
            0
        }
        fn close(&mut self) {
            self.closes += 1;
        }
    }
    for stop_at in [0, 1, 2, 3, 5, 8] {
        let mut reference = simulator(false);
        let mut switched = simulator(true);
        // A fresh cancelled run, a restart in the opposite mode, and a second
        // restart back on the worker. This spans both pending-input ownership
        // and output finalization without unbounded randomized execution.
        for (phase, asynchronous) in [true, false, true].into_iter().enumerate() {
            switched.set_async_audio(asynchronous);
            let limit = if phase == 0 { stop_at } else { 5 };
            let mut expected = Capture::default();
            let mut actual = Capture::default();
            let options = Options {
                seconds: 0.25,
                async_audio: false,
                ..Options::default()
            };
            let baseline = simulate(
                &mut reference,
                &options,
                &mut expected,
                &mut StopAt { calls: 0, limit },
            );
            let options = Options {
                async_audio: asynchronous,
                ..options
            };
            let run = simulate(
                &mut switched,
                &options,
                &mut actual,
                &mut StopAt { calls: 0, limit },
            );
            assert_eq!(run.rows.len(), limit.saturating_sub(1));
            assert_eq!(run.steps, baseline.steps, "stop {stop_at}, phase {phase}");
            assert_eq!(run.engine_time.to_bits(), baseline.engine_time.to_bits());
            assert_eq!(
                actual.samples, expected.samples,
                "stop {stop_at}, phase {phase}"
            );
            assert_eq!(actual.samples.len(), run.written_samples);
            assert_eq!(actual.closes, 1);
            assert_eq!(expected.closes, 1);
            assert_eq!(switched.rendered_samples(), reference.rendered_samples());
            for (a, b) in switched.solver.bodies.iter().zip(&reference.solver.bodies) {
                assert_eq!(a.theta.to_bits(), b.theta.to_bits());
            }
            // Draw on both paths so divergence is caught at every phase while
            // leaving identical continuation streams for the next phase.
            assert_eq!(switched.rng.next_unit(), reference.rng.next_unit());
            let mut tail = [99; 16];
            assert_eq!(switched.read_audio_output(&mut tail), 0);
            assert_eq!(tail, [0; 16]);
        }
    }
}

#[test]
fn scheduled_gear_selection_runs_once_and_does_not_override_later_input() {
    struct Driver {
        selected_at: Option<f64>,
        changed: bool,
        verified: bool,
    }
    impl engine_sim_cli::Controller for Driver {
        fn frame(&mut self, sim: &mut Simulator, time: f64) {
            let gear = sim.transmission.lock().unwrap().gear;
            if self.changed {
                assert_eq!(
                    gear, -1,
                    "scheduled gear must not overwrite later driver input"
                );
                self.verified = true;
            } else if gear == 0 {
                self.selected_at = Some(time);
                sim.change_gear(-1);
                self.changed = true;
            } else {
                assert_eq!(gear, -1);
            }
        }
    }
    for asynchronous in [false, true] {
        for shift_seconds in [0.0, 0.04] {
            let options = Options {
                seconds: 0.15,
                gear: Some(1),
                shift_seconds,
                async_audio: asynchronous,
                ..Options::default()
            };
            let mut sim = simulator(asynchronous);
            let mut driver = Driver {
                selected_at: None,
                changed: false,
                verified: false,
            };
            simulate(&mut sim, &options, &mut Sink::default(), &mut driver);
            let selected_at = driver.selected_at.expect("scheduled shift must occur");
            assert!(selected_at >= shift_seconds);
            if shift_seconds == 0.0 {
                assert_eq!(selected_at, 0.0);
            }
            assert!(
                driver.verified,
                "a subsequent frame must preserve driver input"
            );
        }
    }
}

#[test]
fn invalid_gear_does_not_consume_the_published_engine_before_retry() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    for script in [
        "rust/crates/engine-sim-script/tests/fixtures/publication/before.mr",
        "assets/main.mr",
    ] {
        let mut options = Options {
            script: root.join(script).to_string_lossy().into_owned(),
            search: vec![
                root.join("es").to_string_lossy().into_owned(),
                root.join("assets").to_string_lossy().into_owned(),
            ],
            gear: Some(usize::MAX),
            ..Options::default()
        };
        let mut program =
            engine_sim_cli::load(&options, &engine_sim_cli::search_paths(&options)).unwrap();
        let gears = program.context.selected_transmission().map_or(
            engine_sim_script::build::DEFAULT_GEAR_RATIOS.len(),
            |transmission| transmission.gear_ratios.len(),
        );
        let header = engine_sim_script::engine_dump::dump(&mut program);
        for invalid in [usize::MAX, gears + 1] {
            options.gear = Some(invalid);
            let error = engine_sim_cli::build(&mut program, &options)
                .err()
                .expect("invalid gear");
            assert!(error.contains("--gear is 0 to"), "{script}: {error}");
        }
        assert_eq!(engine_sim_script::engine_dump::dump(&mut program), header);
        options.gear = Some(gears);
        let sim = engine_sim_cli::build(&mut program, &options).expect("corrected retry");
        assert_eq!(sim.transmission.lock().unwrap().gear_ratios.len(), gears);
        assert!(engine_sim_cli::build(&mut program, &options)
            .err()
            .unwrap()
            .contains("already been consumed"));
    }
}

#[test]
fn frame_limit_is_distinct_from_completion_and_still_closes_the_sink() {
    for asynchronous in [false, true] {
        let mut sim = build_simulator(); // No impulse response: no rendered audio.
        sim.set_async_audio(asynchronous);
        let options = Options {
            seconds: 0.001,
            async_audio: asynchronous,
            ..Options::default()
        };
        let mut sink = Sink::default();
        let run = simulate(&mut sim, &options, &mut sink, &mut NoController);
        assert_eq!(run.stop_reason, engine_sim_cli::StopReason::FrameLimit);
        assert!(run.ensure_complete().is_err());
        assert_eq!(run.rows.len(), 16);
        assert_eq!(sink.closes, 1);
        assert_eq!(run.written_samples, 0);
    }
}

#[test]
fn low_input_rates_stop_and_close_instead_of_hanging_even_after_live_speed_changes() {
    for asynchronous in [false, true] {
        for live_speed in [false, true] {
            let mut sim = simulator(asynchronous);
            if live_speed {
                sim.simulation_speed = 0.5 / sim.simulation_frequency;
            } else {
                sim.simulation_frequency = 0.5;
            }
            let options = Options {
                seconds: 0.01,
                async_audio: asynchronous,
                ..Options::default()
            };
            let mut sink = Sink::default();
            let run = simulate(&mut sim, &options, &mut sink, &mut NoController);
            assert_eq!(
                run.stop_reason,
                engine_sim_cli::StopReason::UnsupportedInputRate
            );
            assert!(run
                .ensure_complete()
                .unwrap_err()
                .contains("resampling span"));
            assert_eq!(run.rows.len(), 1);
            assert_eq!(sink.closes, 1);
            assert!(sim.audio_input_failed());
            // Failure is sticky, not silently repaired by subsequent mode/rate changes.
            sim.simulation_frequency = 10000.0;
            sim.simulation_speed = 1.0;
            let run = simulate(&mut sim, &options, &mut Sink::default(), &mut NoController);
            assert_eq!(
                run.stop_reason,
                engine_sim_cli::StopReason::UnsupportedInputRate
            );
            assert!(run.rows.is_empty());
            let zero = Options {
                seconds: 0.0,
                ..options
            };
            let run = simulate(&mut sim, &zero, &mut Sink::default(), &mut NoController);
            assert_eq!(
                run.stop_reason,
                engine_sim_cli::StopReason::UnsupportedInputRate
            );
        }
    }
}

#[test]
fn unrepresentable_frame_setup_stops_before_stepping_and_closes_the_sink() {
    for asynchronous in [false, true] {
        let mut sim = simulator(asynchronous);
        sim.simulation_frequency = 1.0e30;
        let options = Options {
            seconds: 0.01,
            async_audio: asynchronous,
            ..Options::default()
        };
        let mut sink = Sink::default();
        let run = simulate(&mut sim, &options, &mut sink, &mut NoController);
        assert_eq!(
            run.stop_reason,
            engine_sim_cli::StopReason::InvalidFrameSetup
        );
        assert!(run.ensure_complete().unwrap_err().contains("step count"));
        assert!(run.rows.is_empty());
        assert_eq!(run.steps, 0);
        assert_eq!(sink.closes, 1);
        assert_eq!(sim.simulation_steps(), 0);
    }
}

#[test]
fn summary_of_handles_sweeping_dyno_and_empty_runs() {
    use engine_sim_cli::{summary_of, DynoState, Row, Run, StopReason};
    let sim = simulator(false);
    let options = Options::default();
    let empty = Run {
        stop_reason: StopReason::Cancelled,
        written_samples: 0,
        rows: Vec::new(),
        engine_time: 0.0,
        steps: 0,
        wall_seconds: 0.0,
    };
    let empty_text = summary_of(&sim, &options, &empty, DynoState::Off);
    assert!(
        empty_text.contains("rpm       0 to 0 (final 0)"),
        "{empty_text}"
    );
    assert!(empty_text.contains("dyno      not engaged"), "{empty_text}");

    let sweeping = Run {
        stop_reason: StopReason::DurationReached,
        written_samples: 1470,
        rows: vec![
            Row {
                frame: 0,
                time: 0.01,
                rpm: 1500.0,
                vehicle_speed: 0.0,
                crank_speed: 157.0,
                throttle: 0.0,
                torque: 80.0,
                power: 25_000.0,
                exhaust_pressure: 0.0,
                chamber_pressure: 0.0,
                audio_samples: 735,
            },
            Row {
                frame: 1,
                time: 0.02,
                rpm: 4200.0,
                vehicle_speed: 0.0,
                crank_speed: 440.0,
                throttle: 0.0,
                torque: 120.0,
                power: 52_700.0,
                exhaust_pressure: 0.0,
                chamber_pressure: 0.0,
                audio_samples: 735,
            },
        ],
        engine_time: 0.02,
        steps: 200,
        wall_seconds: 0.01,
    };
    let sweep_text = summary_of(&sim, &options, &sweeping, DynoState::Sweeping(4200.0));
    assert!(
        sweep_text.contains("dyno      sweeping to 4200 rpm: final 120.0 Nm (52.7 kW)"),
        "{sweep_text}"
    );
    let swept_text = summary_of(
        &sim,
        &options,
        &sweeping,
        DynoState::Swept {
            peak_torque_nm: 150.7,
            peak_torque_rpm: 5267.0,
            peak_power_kw: 121.9,
            peak_power_rpm: 9222.0,
        },
    );
    assert!(
        swept_text
            .contains("dyno      sweep complete: peak 150.7 Nm @ 5267 rpm, 121.9 kW @ 9222 rpm"),
        "{swept_text}"
    );
}

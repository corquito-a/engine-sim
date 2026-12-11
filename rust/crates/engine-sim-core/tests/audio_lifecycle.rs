//! Bounded, device-free renderer lifecycle regressions.
include!("../fixtures/trx520.rs");

fn audio_simulator() -> Simulator {
    let mut sim = build_simulator();
    sim.synthesizer
        .initialize_impulse_response(&[i16::MAX], 1.0, 0);
    sim
}

#[test]
fn enabling_worker_preserves_unread_inline_output() {
    let mut sim = audio_simulator();
    sim.synthesizer.write_audio_output(&[123, -456, 789]);
    sim.set_async_audio(true);
    let mut first = [99; 1];
    assert_eq!(sim.read_audio_output(&mut first), 1);
    assert_eq!(first, [123]);
    sim.set_async_audio(false);
    let mut rest = [99; 4];
    assert_eq!(sim.read_audio_output(&mut rest), 2);
    assert_eq!(rest, [-456, 789, 0, 0]);
}

#[test]
fn disabling_worker_preserves_a_backlog_larger_than_the_synth_ring() {
    let mut inline = audio_simulator();
    let mut worker = audio_simulator();
    worker.set_async_audio(true);
    let mut expected = Vec::new();
    let mut scratch = [0; 2048];
    for block in 0..300 {
        for _ in 0..40 {
            let signal = ((block % 9) as f64 - 4.0) * 0.25;
            assert!(inline.synthesizer.write_input(&[signal]));
            assert!(worker.synthesizer.write_input(&[signal]));
        }
        inline.synthesizer.end_input_block();
        worker.synthesizer.end_input_block();
        assert_eq!(inline.render_audio_block(), worker.render_audio_block());
        worker.collect_audio_block();
        let count = inline.read_audio_output(&mut scratch);
        expected.extend_from_slice(&scratch[..count]);
    }
    assert!(expected.len() > 44100);
    worker.set_async_audio(false);
    let mut actual = Vec::new();
    // Bound the drain even if a regression incorrectly repeats samples.
    for _ in 0..100 {
        let count = worker.read_audio_output(&mut scratch);
        actual.extend_from_slice(&scratch[..count]);
        if count == 0 {
            break;
        }
    }
    assert_eq!(actual.len(), expected.len());
    assert_eq!(actual, expected);
}

#[test]
fn repeated_mode_switches_with_inflight_jobs_match_inline_audio_and_rng() {
    let mut inline = audio_simulator();
    let mut switched = audio_simulator();
    let mut expected = Vec::new();
    let mut actual = Vec::new();
    let mut buffer = [0; 2048];
    for block in 0..32 {
        switched.set_async_audio(block % 3 != 0);
        switched.set_async_audio(block % 3 != 0); // idempotent
        for _ in 0..40 {
            let signal = ((block % 7) as f64 - 3.0) * 0.5;
            assert!(inline.synthesizer.write_input(&[signal]));
            assert!(switched.synthesizer.write_input(&[signal]));
        }
        inline.synthesizer.end_input_block();
        switched.synthesizer.end_input_block();
        assert_eq!(inline.render_audio_block(), switched.render_audio_block());
        if block % 4 == 0 {
            switched.set_async_audio(false);
        }
        switched.collect_audio_block();
        switched.collect_audio_block(); // idle collection is harmless
        let count = inline.read_audio_output(&mut buffer);
        expected.extend_from_slice(&buffer[..count]);
        let count = switched.read_audio_output(&mut buffer);
        actual.extend_from_slice(&buffer[..count]);
    }
    assert_eq!(actual, expected);
    assert_eq!(switched.rng.next_unit(), inline.rng.next_unit());
    switched.set_async_audio(false);
    switched.set_async_audio(false);
    assert_eq!(switched.read_audio_output(&mut buffer), 0);
    assert!(buffer.iter().all(|&sample| sample == 0));
}

#[test]
fn idle_mode_switches_and_empty_reads_do_not_render_or_duplicate_samples() {
    let mut sim = audio_simulator();
    for _ in 0..8 {
        sim.set_async_audio(true);
        sim.collect_audio_block();
        assert_eq!(sim.read_audio_output(&mut []), 0);
        sim.set_async_audio(false);
        sim.set_async_audio(true);
        let mut output = [99; 16];
        assert_eq!(sim.read_audio_output(&mut output), 0);
        assert_eq!(output, [0; 16]);
    }
    assert_eq!(sim.rendered_samples(), 0);
}

#[test]
fn frame_boundary_switches_preserve_physics_audio_and_rng() {
    let mut inline = audio_simulator();
    let mut switched = audio_simulator();
    inline.set_starter_enabled(true);
    switched.set_starter_enabled(true);
    let mut expected = Vec::new();
    let mut actual = Vec::new();
    let mut output = [0; 4096];
    for frame in 0..24 {
        switched.set_async_audio(frame % 4 < 2);
        for (sim, samples) in [(&mut inline, &mut expected), (&mut switched, &mut actual)] {
            assert!(sim.start_frame(1.0 / 60.0));
            assert!(sim.simulation_steps() <= 512);
            let mut completed = false;
            for _ in 0..=512 {
                if !sim.simulate_step() {
                    completed = true;
                    break;
                }
            }
            assert!(completed, "bounded frame must complete");
            sim.collect_audio_block();
            let read = sim.read_audio_output(&mut output);
            samples.extend_from_slice(&output[..read]);
            sim.end_frame();
            sim.render_audio_block();
            sim.collect_audio_block();
            let read = sim.read_audio_output(&mut output);
            samples.extend_from_slice(&output[..read]);
        }
        assert_eq!(inline.rendered_samples(), switched.rendered_samples());
        for (a, b) in inline.solver.bodies.iter().zip(&switched.solver.bodies) {
            assert_eq!(a.theta.to_bits(), b.theta.to_bits(), "frame {frame}");
        }
    }
    assert_eq!(actual, expected);
    assert_eq!(inline.rng.next_unit(), switched.rng.next_unit());
}

#[test]
fn rendering_before_input_or_impulse_installation_is_harmless() {
    for install_response in [false, true] {
        let mut sim = build_simulator();
        if install_response {
            sim.synthesizer
                .initialize_impulse_response(&[i16::MAX], 1.0, 0);
        }
        for asynchronous in [false, true, false] {
            sim.set_async_audio(asynchronous);
            assert_eq!(sim.render_audio_block(), 0);
            sim.collect_audio_block();
            let mut output = [9; 16];
            assert_eq!(sim.read_audio_output(&mut output), 0);
            assert_eq!(output, [0; 16]);
        }
    }
}

#[test]
fn successive_transitions_preserve_fifo_with_partial_and_empty_reads() {
    let mut sim = audio_simulator();
    let mut expected = std::collections::VecDeque::new();
    for marker in 1i16..=16 {
        sim.set_async_audio(false);
        sim.synthesizer.write_audio_output(&[marker, -marker]);
        expected.extend([marker, -marker]);
        sim.set_async_audio(true);
        assert_eq!(sim.read_audio_output(&mut []), 0);
        if marker % 3 == 0 {
            let mut sample = [0; 1];
            assert_eq!(sim.read_audio_output(&mut sample), 1);
            assert_eq!(sample[0], expected.pop_front().unwrap());
        }
    }
    sim.set_async_audio(false);
    let mut remaining = vec![99; expected.len() + 3];
    let count = sim.read_audio_output(&mut remaining);
    assert_eq!(count, expected.len());
    assert_eq!(&remaining[..count], expected.make_contiguous());
    assert!(remaining[count..].iter().all(|&sample| sample == 0));
}

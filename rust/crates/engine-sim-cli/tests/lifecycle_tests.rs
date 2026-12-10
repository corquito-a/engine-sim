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

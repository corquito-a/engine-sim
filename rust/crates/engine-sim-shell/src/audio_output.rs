//! Shared, device-free output draining for the window loop.
use engine_sim_cli::AudioSink;
use engine_sim_core::simulator::Simulator;

/// Drain all currently available output, counting actual samples read and the
/// accepted prefix of each sink write. A short write drops its unaccepted tail,
/// matching the runner contract; it is not retried indefinitely.
pub fn drain_audio(
    simulator: &mut Simulator,
    mut sink: Option<&mut dyn AudioSink>,
) -> (usize, usize) {
    let mut buffer = [0i16; 8192];
    let (mut samples, mut queued) = (0, 0);
    loop {
        let read = simulator.read_audio_output(&mut buffer);
        if read == 0 {
            break;
        }
        samples += read;
        if let Some(sink) = sink.as_deref_mut() {
            queued += sink.write(&buffer[..read]).min(read);
        }
    }
    (samples, queued)
}

#[cfg(test)]
mod tests {
    use super::*;
    include!("../../engine-sim-core/fixtures/trx520.rs");
    struct Sink {
        bytes: Vec<i16>,
        overclaim: bool,
        refuse: bool,
    }
    impl AudioSink for Sink {
        fn write(&mut self, samples: &[i16]) -> usize {
            if self.refuse {
                return 0;
            }
            self.bytes.extend_from_slice(samples);
            if self.overclaim {
                usize::MAX
            } else {
                samples.len()
            }
        }
        fn latency_samples(&self) -> usize {
            0
        }
        fn close(&mut self) {}
    }
    #[test]
    fn large_backlog_is_drained_in_order_in_both_audio_modes() {
        for asynchronous in [false, true] {
            let mut sim = build_simulator();
            let expected: Vec<i16> = (0..20_000).map(|n| (n % 1000) as i16 - 500).collect();
            sim.synthesizer.write_audio_output(&expected);
            sim.set_async_audio(asynchronous);
            let mut sink = Sink {
                bytes: Vec::new(),
                overclaim: false,
                refuse: false,
            };
            assert_eq!(drain_audio(&mut sim, Some(&mut sink)), (20_000, 20_000));
            assert_eq!(sink.bytes, expected);
            assert_eq!(drain_audio(&mut sim, Some(&mut sink)), (0, 0));
        }
    }
    #[test]
    fn absent_refusing_and_overclaiming_sinks_do_not_leave_output_or_overflow() {
        for behavior in 0..3 {
            let mut sim = build_simulator();
            sim.synthesizer.write_audio_output(&vec![123; 20_000]);
            let mut sink = Sink {
                bytes: Vec::new(),
                overclaim: behavior == 2,
                refuse: behavior == 1,
            };
            let counts = drain_audio(&mut sim, if behavior == 0 { None } else { Some(&mut sink) });
            assert_eq!(counts, (20_000, if behavior == 2 { 20_000 } else { 0 }));
            assert_eq!(drain_audio(&mut sim, None), (0, 0));
        }
    }
}

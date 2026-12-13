//! The sinks a player can render into.
//!
//! `engine_sim_cli::AudioSink` is the trait the frame loop writes to; the CLI
//! collects, and the player either discards (`NullSink`), discards on a clock
//! (`PacedSink`) or hands the samples to the sound card (`AlsaSink`, behind
//! `--features alsa`).
//!
//! Two of the three need no device, which is the whole reason this crate is
//! testable at all: `--null-device --wav out.wav` is a byte-for-byte comparison
//! against the CLI in CI, and `--pacing` produces the timing report the plan asks
//! for without a speaker in the machine.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use engine_sim_cli::AudioSink;

/// The rate the simulator renders at. `PacedSink` turns sample counts into time
/// with it, which is the only place in the player that needs the number.
pub const SAMPLE_RATE: f64 = 44100.0;

/// Renders as fast as the loop will go and throws the samples away.
///
/// This is the CI path: the `PLAY` gate compares its output -- recorded through
/// [`Recorder`] -- against the CLI's wave file, so the gate tests the runner, not
/// the sound.
#[derive(Default)]
pub struct NullSink;

impl NullSink {
    pub fn new() -> Self {
        Self::default()
    }
}

impl AudioSink for NullSink {
    /// Takes everything immediately. What was taken is the run's
    /// `written_samples`, so there is no need to keep a second count.
    fn write(&mut self, samples: &[i16]) -> usize {
        samples.len()
    }

    fn latency_samples(&self) -> usize {
        0
    }

    fn close(&mut self) {}
}

/// [`NullSink`] on a wall clock: each block is held back until the moment it
/// would have finished playing.
///
/// Without this there is nothing in a device-free environment to pace against,
/// and without pacing there is no real-time factor to report -- which is the
/// number that says whether a machine could play this engine.
///
/// A block whose deadline has already passed is **dropped**: it is counted and
/// not slept on, and the clock resynchronizes to now. That is a report, not a
/// correction: the loop keeps rendering, so a slow machine finishes the seconds
/// it was asked for and the report says how far behind it was.
pub struct PacedSink {
    started: Option<Instant>,
    deadline: Instant,
    dropped: Arc<AtomicUsize>,
}

impl PacedSink {
    /// `dropped` is shared with the caller so the report can read it after the
    /// sink has been boxed as a trait object.
    pub fn new(dropped: Arc<AtomicUsize>) -> Self {
        Self {
            started: None,
            deadline: Instant::now(),
            dropped,
        }
    }
}

impl AudioSink for PacedSink {
    fn write(&mut self, samples: &[i16]) -> usize {
        if samples.is_empty() {
            return 0;
        }
        let accepted = samples.len();
        let block = Duration::from_secs_f64(accepted as f64 / SAMPLE_RATE);

        let now = Instant::now();

        match self.started {
            // The first block defines the origin, so a slow script-to-engine
            // build before the loop does not count as the player being late.
            None => {
                self.started = Some(now);
                self.deadline = now + block;
            }
            Some(_) => self.deadline += block,
        }

        let now = Instant::now();

        if now > self.deadline {
            self.dropped.fetch_add(1, Ordering::Relaxed);
            self.deadline = now + block;
        } else {
            std::thread::sleep(self.deadline - now);
        }

        accepted
    }

    fn latency_samples(&self) -> usize {
        0
    }

    fn close(&mut self) {}
}

/// Forwards to another sink and keeps a copy, which is what `--wav` needs while
/// a device is playing.
///
/// It records what the *inner* sink accepted, not what it was offered, so a wave
/// file written through a device that dropped a block says so in its length
/// rather than quietly disagreeing with what was heard.
///
/// It also samples the inner sink's queue depth after every block and keeps the
/// largest it saw. That is the only number a run can report after the fact --
/// asking the sink once at the end would describe the tail of the run, and for a
/// paced null sink it would always be zero -- so `--device` reports the peak in
/// its summary line.
pub struct Recorder {
    inner: Box<dyn AudioSink>,
    samples: Vec<i16>,
    record_samples: bool,
    peak_latency: usize,
}

impl Recorder {
    #[cfg(test)]
    pub fn new(inner: Box<dyn AudioSink>) -> Self {
        Self::with_recording(inner, true)
    }

    /// Creates a recorder that optionally retains accepted samples in memory.
    /// When `--wav` is not requested, retaining samples would grow unboundedly on
    /// long interactive sessions for no consumer.
    pub fn with_recording(inner: Box<dyn AudioSink>, record_samples: bool) -> Self {
        Self {
            inner,
            samples: Vec::new(),
            record_samples,
            peak_latency: 0,
        }
    }

    /// Everything the inner sink took.
    pub fn samples(&self) -> &[i16] {
        &self.samples
    }

    /// The deepest the inner sink's queue ever was, in samples.
    pub fn peak_latency(&self) -> usize {
        self.peak_latency
    }
}

impl AudioSink for Recorder {
    fn write(&mut self, samples: &[i16]) -> usize {
        // A sink that answers "more than you gave me" would otherwise index past
        // the block it was handed; the trait says it cannot, and this is the
        // cheap end of not trusting that in a loop that must not panic.
        let accepted = self.inner.write(samples).min(samples.len());

        if self.record_samples {
            self.samples.extend_from_slice(&samples[..accepted]);
        }
        self.peak_latency = self.peak_latency.max(self.inner.latency_samples());

        accepted
    }

    fn latency_samples(&self) -> usize {
        self.inner.latency_samples()
    }

    fn close(&mut self) {
        self.inner.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A sink that takes from the front only, like a device whose queue is full.
    struct HalfSink {
        taken: usize,
    }

    impl AudioSink for HalfSink {
        fn write(&mut self, samples: &[i16]) -> usize {
            let accepted = samples.len() / 2;
            self.taken += accepted;
            accepted
        }

        fn latency_samples(&self) -> usize {
            0
        }

        fn close(&mut self) {}
    }

    /// "As fast as possible" is the claim: a second of audio must not take
    /// anything like a second. The bound is generous because it is a test that
    /// nothing sleeps, not a measurement.
    #[test]
    fn the_null_sink_takes_everything_without_waiting() {
        let mut sink = NullSink::new();
        let second = vec![0i16; SAMPLE_RATE as usize];

        let started = Instant::now();

        assert_eq!(sink.write(&second), second.len());

        assert!(started.elapsed() < Duration::from_millis(50));
    }

    #[test]
    fn the_recorder_records_what_the_inner_sink_took() {
        let mut recorder = Recorder::new(Box::new(HalfSink { taken: 0 }));

        assert_eq!(recorder.write(&[1, 2, 3, 4]), 2);
        assert_eq!(recorder.samples(), &[1, 2]);
    }

    /// A device that reports its queue honestly, block by block: the recorder
    /// must keep the deepest one, not the last one.
    struct RisingLatency {
        queue: usize,
    }

    impl AudioSink for RisingLatency {
        fn write(&mut self, samples: &[i16]) -> usize {
            self.queue += 100;
            samples.len()
        }

        fn latency_samples(&self) -> usize {
            self.queue
        }

        fn close(&mut self) {
            self.queue = 0;
        }
    }

    #[test]
    fn the_recorder_keeps_the_peak_queue_not_the_last_one() {
        let mut recorder = Recorder::new(Box::new(RisingLatency { queue: 0 }));

        recorder.write(&[0; 8]);
        recorder.write(&[0; 8]);
        recorder.write(&[0; 8]);

        // 300 after the third block, then the sink is closed and drops to zero:
        // the peak is what the run reports.
        assert_eq!(recorder.peak_latency(), 300);
        recorder.close();
        assert_eq!(recorder.peak_latency(), 300);
        assert_eq!(recorder.latency_samples(), 0);
    }

    /// The trait says `write` returns at most what it was offered. A sink that
    /// breaks that would index past the block; the recorder clamps instead of
    /// panicking in the audio loop.
    struct Overclaiming;

    impl AudioSink for Overclaiming {
        fn write(&mut self, samples: &[i16]) -> usize {
            samples.len() + 5
        }

        fn latency_samples(&self) -> usize {
            0
        }

        fn close(&mut self) {}
    }

    #[test]
    fn a_sink_that_claims_more_than_it_was_given_cannot_over_read() {
        let mut recorder = Recorder::new(Box::new(Overclaiming));

        assert_eq!(recorder.write(&[1, 2, 3, 4]), 4);
        assert_eq!(recorder.samples(), &[1, 2, 3, 4]);
    }

    /// 100 ms of audio must take about 100 ms, and the report must not call that
    /// a drop. The bounds are deliberately wide: this is a test that the clock is
    /// attached, not a measurement.
    #[test]
    fn the_paced_sink_spends_the_time_the_audio_takes() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let mut sink = PacedSink::new(Arc::clone(&dropped));
        let block = vec![0i16; (SAMPLE_RATE / 10.0) as usize];

        let started = Instant::now();

        assert_eq!(sink.write(&block), block.len());
        assert_eq!(sink.write(&block), block.len());

        let elapsed = started.elapsed();

        assert!(elapsed >= Duration::from_millis(150), "{:?}", elapsed);
        assert!(elapsed < Duration::from_millis(1000), "{:?}", elapsed);
        assert_eq!(dropped.load(Ordering::Relaxed), 0);
    }

    /// A block that arrives after its deadline is counted, not slept on: the
    /// sleeping happens *inside* `write`, so a caller that spent the audio's time
    /// elsewhere leaves the next block late by construction.
    #[test]
    fn a_late_block_is_dropped_and_counted() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let mut sink = PacedSink::new(Arc::clone(&dropped));
        let block = vec![0i16; (SAMPLE_RATE / 10.0) as usize];

        sink.write(&block);
        std::thread::sleep(Duration::from_millis(300));
        sink.write(&block);
        sink.write(&block);

        assert_eq!(dropped.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn paced_sink_empty_write_does_not_count_as_dropped_and_discarding_recorder_keeps_peak() {
        let dropped = Arc::new(AtomicUsize::new(0));
        let mut sink = PacedSink::new(Arc::clone(&dropped));
        assert_eq!(sink.write(&[]), 0);
        assert_eq!(dropped.load(Ordering::Relaxed), 0);

        let mut recorder = Recorder::with_recording(Box::new(RisingLatency { queue: 0 }), false);
        assert_eq!(recorder.write(&[1, 2, 3, 4]), 4);
        assert!(recorder.samples().is_empty());
        assert_eq!(recorder.peak_latency(), 100);
    }
}

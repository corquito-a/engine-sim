//! Block `k` renders on a worker while frame `k + 1` simulates.
//!
//! The reference runs `Synthesizer::renderAudio` on a dedicated audio thread and
//! the simulation hands it buffers through a mutex; the port renders inline,
//! which is what makes its output reproducible. This module restores the
//! reference's shape without giving up that reproducibility, by moving the block
//! *whole* between threads instead of sharing it:
//!
//! * the synthesizer is owned by exactly one thread at a time -- it is swapped
//!   into the job at dispatch and swapped back out at collect, so there is no
//!   aliasing, no lock held while rendering, and no `unsafe`;
//! * the one piece of state the physics and the audio share is the `rand()`
//!   stream. It stays on the frame thread: the block's draws are made up front
//!   (two per sample per channel, in the reference's order) and handed to the
//!   worker, so the stream sees exactly the sequence it saw when the block was
//!   rendered inline;
//! * the input for frame `k + 1` is staged on the frame thread and flushed into
//!   the synthesizer at the next dispatch, which is why the worker never touches
//!   a buffer the physics is writing.
//!
//! What the caller must honour: dispatch once per frame, collect before
//! `end_frame` (which consumes the input block the render read), and never touch
//! the synthesizer in between.

use std::sync::mpsc::{channel, Receiver, Sender};
use std::thread::JoinHandle;

use crate::synth::Synthesizer;

/// One block, on its way to the worker.
pub struct RenderJob {
    pub synthesizer: Synthesizer,
    corrected_pi: bool,
    pub noise: Vec<f32>,
    pub block_length: usize,
    pub width: usize,
    pub threads: usize,
}

/// The same block, rendered: the synthesizer comes back with the samples.
pub struct RenderedBlock {
    pub synthesizer: Synthesizer,
    pub audio: Vec<i16>,
}

/// The worker and the two ends of the handoff.
pub struct AudioPipeline {
    jobs: Option<Sender<RenderJob>>,
    rendered: Receiver<RenderedBlock>,
    worker: Option<JoinHandle<()>>,
    /// Holds the synthesizer while it is being rendered.
    spare: Option<Synthesizer>,
    /// Samples of the last collected block, waiting for `read_audio_output`.
    pending: Vec<i16>,
}

impl AudioPipeline {
    pub fn new() -> Self {
        let (job_tx, job_rx) = channel::<RenderJob>();
        let (done_tx, done_rx) = channel::<RenderedBlock>();

        let worker = std::thread::spawn(move || {
            while let Ok(mut job) = job_rx.recv() {
                let _pi_scope = crate::constants::PiScope::enter(job.corrected_pi);
                job.synthesizer.render_block_prepared(
                    &job.noise,
                    job.block_length,
                    job.width,
                    job.threads,
                );

                // Drain inside the worker: the audio buffer is part of the
                // synthesizer, and the frame thread only gets the synthesizer back
                // when the block is finished. This is also what keeps the block
                // length the same as it was when the render was inline -- the
                // buffer is empty when the next block computes its length.
                let mut audio = vec![0i16; job.block_length];
                let produced = job.synthesizer.read_audio_output(&mut audio);
                audio.truncate(produced);

                if done_tx
                    .send(RenderedBlock {
                        synthesizer: job.synthesizer,
                        audio,
                    })
                    .is_err()
                {
                    break;
                }
            }
        });

        AudioPipeline {
            jobs: Some(job_tx),
            rendered: done_rx,
            worker: Some(worker),
            spare: Some(Synthesizer::new()),
            pending: Vec::new(),
        }
    }

    /// Is a block in the worker's hands right now?
    pub fn is_rendering(&self) -> bool {
        self.spare.is_none()
    }

    /// Hand the block to the worker. `synthesizer` must be idle.
    pub fn dispatch(
        &mut self,
        synthesizer: &mut Synthesizer,
        noise: Vec<f32>,
        block_length: usize,
        width: usize,
        threads: usize,
    ) {
        debug_assert!(!self.is_rendering(), "one block at a time");

        let spare = self.spare.take().expect("idle");
        let job = RenderJob {
            corrected_pi: crate::constants::corrected_pi_active(),
            synthesizer: std::mem::replace(synthesizer, spare),
            noise,
            block_length,
            width,
            threads,
        };

        self.jobs
            .as_ref()
            .expect("audio thread")
            .send(job)
            .expect("audio thread");
    }

    /// Take the block back, if one is in flight, and keep its samples.
    pub fn collect(&mut self, synthesizer: &mut Synthesizer) {
        if !self.is_rendering() {
            return;
        }

        let done = self.rendered.recv().expect("audio thread");
        self.spare = Some(std::mem::replace(synthesizer, done.synthesizer));
        self.pending.extend_from_slice(&done.audio);
    }

    /// Samples that have been collected and not yet read.
    pub fn pending(&self) -> &[i16] {
        &self.pending
    }

    /// Copy out up to `buffer.len()` collected samples.
    pub fn read(&mut self, buffer: &mut [i16]) -> usize {
        let count = buffer.len().min(self.pending.len());
        buffer[..count].copy_from_slice(&self.pending[..count]);
        self.pending.drain(..count);
        count
    }
}

impl Default for AudioPipeline {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for AudioPipeline {
    fn drop(&mut self) {
        // Closing the job channel ends the worker's loop after any in-flight
        // render finishes. Join waits for that work; it is not cancellation.
        self.jobs.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fuel::Rng;
    use crate::synth::{draw_block_noise, AudioParameters, SynthesizerParameters};

    fn make_synth() -> Synthesizer {
        let mut s = Synthesizer::new();
        s.initialize(&SynthesizerParameters {
            input_channel_count: 1,
            input_buffer_size: 4096,
            audio_buffer_size: 44100,
            input_sample_rate: 10000.0,
            audio_sample_rate: 44100.0,
            initial_audio_parameters: AudioParameters::default(),
        });
        let mut ir = vec![0i16; 16];
        ir[0] = i16::MAX;
        ir[4] = i16::MAX / 4;
        s.initialize_impulse_response(&ir, 1.0, 0);
        s
    }

    #[test]
    fn audio_pipeline_matches_synchronous_render_across_multiple_blocks() {
        let mut inline_synth = make_synth();
        let mut pipe_synth = make_synth();
        let mut pipeline = AudioPipeline::new();
        assert!(!pipeline.is_rendering());
        assert!(pipeline.pending().is_empty());

        let mut rng_inline = Rng::new(42);
        let mut rng_pipe = Rng::new(42);
        let mut inline_samples = Vec::new();
        let mut async_samples = Vec::new();

        for block in 0..4 {
            let sig = ((block + 1) as f64) * 0.25;
            for _ in 0..40 {
                assert!(inline_synth.write_input(&[sig]));
                assert!(pipe_synth.write_input(&[sig]));
            }
            inline_synth.end_input_block();
            pipe_synth.end_input_block();

            let n_inline = inline_synth.render_block(&mut rng_inline);
            let mut tmp = vec![0i16; n_inline];
            let read_inline = inline_synth.read_audio_output(&mut tmp);
            inline_samples.extend_from_slice(&tmp[..read_inline]);

            let block_len = pipe_synth.pending_block_length();
            let noise = draw_block_noise(&mut rng_pipe, 1, block_len);
            let threads = pipe_synth.channel_threads();
            pipeline.dispatch(&mut pipe_synth, noise, block_len, 8, threads);
            assert!(pipeline.is_rendering());

            pipeline.collect(&mut pipe_synth);
            assert!(!pipeline.is_rendering());
            assert_eq!(pipeline.pending().len(), read_inline);

            // Collect on idle pipeline is a no-op.
            pipeline.collect(&mut pipe_synth);

            let mut drain = vec![0i16; 64];
            while !pipeline.pending().is_empty() {
                let got = pipeline.read(&mut drain);
                async_samples.extend_from_slice(&drain[..got]);
            }
        }

        assert!(!inline_samples.is_empty());
        assert_eq!(async_samples, inline_samples);
    }

    #[test]
    fn idle_and_inflight_worker_drop_complete_within_a_bounded_wait() {
        let (done, completion) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            for inflight in [false, true] {
                let mut pipeline = AudioPipeline::new();
                if inflight {
                    let mut synth = make_synth();
                    for _ in 0..40 {
                        assert!(synth.write_input(&[0.5]));
                    }
                    synth.end_input_block();
                    let length = synth.pending_block_length();
                    let mut rng = Rng::new(42);
                    let noise = draw_block_noise(&mut rng, 1, length);
                    pipeline.dispatch(&mut synth, noise, length, 8, 1);
                }
                drop(pipeline);
            }
            done.send(()).unwrap();
        });
        completion
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("worker teardown completed");
        thread.join().unwrap();
    }

    #[test]
    fn failed_worker_collection_panics_but_drop_does_not_hang() {
        let (done, completion) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            let mut pipeline = AudioPipeline::new();
            let mut synth = make_synth();
            // Fault injection: an invalid prepared block (missing noise). This
            // violates dispatch's rendering contract; no recovery is promised.
            pipeline.dispatch(&mut synth, Vec::new(), 1, 8, 1);
            let error = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                pipeline.collect(&mut synth);
            }));
            assert!(error.is_err());
            drop(pipeline);
            done.send(()).unwrap();
        });
        completion
            .recv_timeout(std::time::Duration::from_secs(5))
            .expect("failed worker teardown completed");
        thread.join().unwrap();
    }
}

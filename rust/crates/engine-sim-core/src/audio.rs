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
                    .send(RenderedBlock { synthesizer: job.synthesizer, audio })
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
        // Closing the job channel ends the worker's loop; it then exits and the
        // join below cannot block.
        self.jobs.take();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}

//! The bookkeeping a queue-of-buffers sound sink needs, without a sound device.
//!
//! `waveOut` -- and ALSA's ring behind `engine-sim-play` -- plays buffers the
//! caller hands it, and the caller has to know two things: **which** buffer is
//! free to fill, and **how much audio is still in the device**. The first is the
//! sink's own business; the second used to be read back out of `WAVEHDR`, and
//! `WAVEHDR::dwBytesRecorded` is an *input* field -- `winmm` never fills it for
//! output -- so the sink reported everything it had ever written instead of what
//! was still playing.
//!
//! Keeping the count here makes it a number with a test rather than a field with
//! a comment, and the test runs on every target, not only on the one with a
//! `winmm` to talk to.

/// How many samples each buffer of a sink is holding.
///
/// One slot per buffer, indexed the way the sink indexes them. `depth` is the sum
/// of the slots until completion is released. `depth_where` additionally filters
/// device-reported completion for an `AudioSink::latency_samples` query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InFlight {
    slots: Vec<usize>,
}

impl InFlight {
    /// One slot per buffer, all empty.
    pub fn new(buffers: usize) -> Self {
        Self {
            slots: vec![0; buffers],
        }
    }

    /// Samples tracked until their slots are explicitly released. Use
    /// `depth_where` to exclude completed slots before they are reused.
    pub fn depth(&self) -> usize {
        self.slots.iter().sum()
    }

    /// Sum tracked buffers still pending according to the device. Completed
    /// slots need not wait until reuse to disappear from a latency query.
    pub fn depth_where(&self, mut pending: impl FnMut(usize) -> bool) -> usize {
        self.slots
            .iter()
            .enumerate()
            .filter_map(|(index, &samples)| (samples != 0 && pending(index)).then_some(samples))
            .sum()
    }

    /// Buffer `index` was handed to the device carrying `samples`.
    pub fn queue(&mut self, index: usize, samples: usize) {
        if let Some(slot) = self.slots.get_mut(index) {
            *slot = samples;
        }
    }

    /// Buffer `index` has come back: forget what it carried, and say how much that
    /// was.
    ///
    /// A buffer that was never queued -- which is every buffer at open time, and
    /// any buffer a device refused -- gives back zero, so releasing twice, or
    /// releasing a buffer that never left, cannot make the depth wrong.
    pub fn release(&mut self, index: usize) -> usize {
        match self.slots.get_mut(index) {
            Some(slot) => std::mem::replace(slot, 0),
            None => 0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completion_filter_counts_only_pending_accepted_slots_without_mutation() {
        let mut queue = InFlight::new(4);
        queue.queue(0, 100);
        queue.queue(2, 300);
        assert_eq!(queue.depth_where(|index| index == 2), 300);
        assert_eq!(queue.depth_where(|_| false), 0);
        assert_eq!(queue.depth_where(|_| true), 400);
        assert_eq!(queue.depth(), 400);
        queue.release(2);
        assert_eq!(queue.depth_where(|index| index == 2), 0);
    }

    #[test]
    fn the_depth_is_what_is_in_the_device_not_what_was_written() {
        let mut in_flight = InFlight::new(4);

        assert_eq!(in_flight.depth(), 0, "nothing has been queued yet");

        for index in 0..4 {
            in_flight.queue(index, 1_000);
        }
        assert_eq!(in_flight.depth(), 4_000, "four buffers of a thousand");

        // The first buffer comes back: one thousand samples are played, so the
        // depth drops by that much and not to zero -- the other three are still in
        // the device. A sink that recomputed from a running total, or that
        // subtracted a field the driver never fills, would say otherwise.
        assert_eq!(in_flight.release(0), 1_000);
        assert_eq!(in_flight.depth(), 3_000);

        for index in 1..4 {
            assert_eq!(in_flight.release(index), 1_000);
        }
        assert_eq!(in_flight.depth(), 0, "everything played");
    }

    #[test]
    fn releasing_twice_or_never_queued_cannot_go_wrong() {
        let mut in_flight = InFlight::new(2);

        assert_eq!(in_flight.release(0), 0, "nothing to give back");
        in_flight.queue(1, 512);
        assert_eq!(in_flight.release(1), 512);
        assert_eq!(in_flight.release(1), 0, "the second release finds it empty");
        assert_eq!(in_flight.depth(), 0);

        // An index a sink cannot have is not a panic in the audio path.
        in_flight.queue(9, 100);
        assert_eq!(in_flight.release(9), 0);
        assert_eq!(in_flight.depth(), 0);
    }

    #[test]
    fn a_queue_of_the_wrong_size_still_deepens_by_what_it_was_given() {
        // Short buffers are what a device under pressure produces: the count must
        // follow the samples, not the buffer count.
        let mut in_flight = InFlight::new(2);
        in_flight.queue(0, 4_096);
        in_flight.queue(1, 1);
        assert_eq!(in_flight.depth(), 4_097);
    }
}

//! Port of `include/synthesizer.h` / `src/synthesizer.cpp`.
//!
//! This is where the engine's exhaust-flow signal becomes audio: the 10 kHz
//! simulation signal is resampled to 44.1 kHz through a Butterworth
//! anti-aliasing filter, dithered with a jitter filter, differentiated and
//! mixed with filtered white noise, convolved with the impulse response of the
//! exhaust system, low-passed, level-matched and clipped to `int16`.
//!
//! Differences from the original, none of which change a sample:
//!
//! * There is no audio rendering thread. `render_block()` is the body of
//!   `Synthesizer::renderAudio()` minus its condition-variable wait, so a
//!   caller controls exactly when blocks are produced (deterministic, and no
//!   lock ordering to reason about).
//! * `rand()` is replaced by the shared [`Rng`], matching the reference build
//!   where the physics and the DSP draw from the same global sequence.
//!
//! Everything else is transliterated: including the reference's use of
//! `m_filters->airNoiseLowPass` (always channel 0) regardless of the channel
//! being rendered, and its consumption of one `rand()` draw per sample for a
//! value (`r_0`) that is never used.

use crate::dsp::{
    ButterworthLowPassFilterF32, ButterworthLowPassFilterF64, ConvolutionFilter, DelayFilter,
    DerivativeFilter, JitterFilter, LevelingFilter, LowPassFilter, RingBuffer,
};
use crate::fuel::Rng;

/// `Synthesizer::AudioParameters`
#[derive(Clone, Copy, Debug)]
pub struct AudioParameters {
    pub volume: f32,
    pub convolution: f32,
    pub df_f_mix: f32,
    pub input_sample_noise: f32,
    pub input_sample_noise_frequency_cutoff: f32,
    pub air_noise: f32,
    pub air_noise_frequency_cutoff: f32,
    pub leveler_target: f32,
    pub leveler_max_gain: f32,
    pub leveler_min_gain: f32,
}

impl Default for AudioParameters {
    fn default() -> Self {
        Self {
            volume: 1.0,
            convolution: 1.0,
            df_f_mix: 0.01,
            input_sample_noise: 0.5,
            input_sample_noise_frequency_cutoff: 10000.0,
            air_noise: 1.0,
            air_noise_frequency_cutoff: 2000.0,
            leveler_target: 30000.0,
            leveler_max_gain: 1.9,
            leveler_min_gain: 0.00001,
        }
    }
}

/// The largest block `render_block` can produce: its own buffer is filled to
/// 2000 samples and no more, whatever the input ring holds.
const BLOCK_CAPACITY: usize = 2000;

/// `Synthesizer::Parameters`
#[derive(Clone, Copy, Debug)]
pub struct SynthesizerParameters {
    pub input_channel_count: usize,
    pub input_buffer_size: usize,
    pub audio_buffer_size: usize,
    pub input_sample_rate: f32,
    pub audio_sample_rate: f32,
    pub initial_audio_parameters: AudioParameters,
}

impl Default for SynthesizerParameters {
    fn default() -> Self {
        Self {
            input_channel_count: 1,
            input_buffer_size: 1024,
            audio_buffer_size: 44100,
            input_sample_rate: 10000.0,
            audio_sample_rate: 44100.0,
            initial_audio_parameters: AudioParameters::default(),
        }
    }
}

/// `Synthesizer::InputChannel`
#[derive(Clone, Debug, Default)]
pub struct InputChannel {
    pub data: RingBuffer<f32>,
    pub transfer_buffer: Vec<f32>,
    pub last_input_sample: f64,
}

/// `Synthesizer::ProcessingFilters`
#[derive(Clone, Debug, Default)]
pub struct ProcessingFilters {
    pub convolution: ConvolutionFilter,
    pub derivative: DerivativeFilter,
    pub jitter_filter: JitterFilter,
    pub air_noise_low_pass: ButterworthLowPassFilterF32,
    pub input_dc_filter: LowPassFilter,
    pub antialiasing: ButterworthLowPassFilterF64,
}

/// `Synthesizer`
#[derive(Clone, Debug)]
pub struct Synthesizer {
    /// `m_antialiasing` (a member, distinct from the per-channel filter).
    pub antialiasing: ButterworthLowPassFilterF32,
    pub leveling_filter: LevelingFilter,

    pub input_channels: Vec<InputChannel>,
    pub audio_parameters: AudioParameters,
    pub input_channel_count: usize,
    pub input_buffer_size: usize,
    pub input_samples_read: usize,
    pub latency: usize,
    pub input_write_offset: f64,
    pub last_input_sample_offset: f64,

    pub audio_buffer: RingBuffer<i16>,
    pub audio_buffer_size: usize,

    pub input_sample_rate: f32,
    pub audio_sample_rate: f32,

    pub processed: bool,

    pub filters: Vec<ProcessingFilters>,

    /// Phase-A scratch, `input_channel_count * BLOCK_CAPACITY`: each channel's
    /// signal up to the convolution, for the whole block.
    pub block_inputs: Vec<f32>,
    /// Phase-B scratch, the same shape: what the convolution returned.
    pub block_conv: Vec<f32>,

    /// How many threads phase B may use: `0` means one per channel, bounded by
    /// the cores available. Only the convolution is parallel, so a stereo
    /// synthesizer can use at most two, and the rendered audio does not depend
    /// on the number -- `every_thread_count_renders_the_same_audio` is the gate.
    pub channel_threads: usize,
}

impl Synthesizer {
    pub fn new() -> Self {
        Self {
            antialiasing: ButterworthLowPassFilterF32::new(),
            leveling_filter: LevelingFilter::new(),
            input_channels: Vec::new(),
            audio_parameters: AudioParameters::default(),
            input_channel_count: 0,
            input_buffer_size: 0,
            input_samples_read: 0,
            latency: 0,
            input_write_offset: 0.0,
            last_input_sample_offset: 0.0,
            audio_buffer: RingBuffer::new(),
            audio_buffer_size: 0,
            input_sample_rate: 0.0,
            audio_sample_rate: 0.0,
            processed: true,
            filters: Vec::new(),
            block_inputs: Vec::new(),
            block_conv: Vec::new(),
            channel_threads: 0,
        }
    }

    /// `Synthesizer::initialize`
    pub fn initialize(&mut self, p: &SynthesizerParameters) {
        self.input_channel_count = p.input_channel_count;
        self.input_buffer_size = p.input_buffer_size;
        self.input_write_offset = p.input_buffer_size as f64;
        self.audio_buffer_size = p.audio_buffer_size;
        self.input_sample_rate = p.input_sample_rate;
        self.audio_sample_rate = p.audio_sample_rate;
        self.audio_parameters = p.initial_audio_parameters;

        self.input_samples_read = 0;

        self.input_write_offset = 0.0;
        self.last_input_sample_offset = 0.0;
        self.latency = 0;
        self.processed = true;

        self.audio_buffer.initialize(p.audio_buffer_size);

        self.input_channels = Vec::with_capacity(p.input_channel_count);
        for _ in 0..p.input_channel_count {
            let mut channel = InputChannel::default();
            channel.transfer_buffer = vec![0.0; p.input_buffer_size];
            channel.data.initialize(p.input_buffer_size);
            self.input_channels.push(channel);
        }

        self.filters = vec![ProcessingFilters::default(); p.input_channel_count];
        for filters in self.filters.iter_mut() {
            filters.air_noise_low_pass.set_cutoff_frequency(
                self.audio_parameters.air_noise_frequency_cutoff,
                self.audio_sample_rate,
            );

            filters.derivative.dt = (1.0 / self.audio_sample_rate) as f32;

            filters.input_dc_filter.set_cutoff_frequency(10.0);
            filters.input_dc_filter.dt = (1.0 / self.audio_sample_rate) as f32;

            filters.jitter_filter.initialize(
                10,
                self.audio_parameters.input_sample_noise_frequency_cutoff,
                self.audio_sample_rate,
            );

            filters
                .antialiasing
                .set_cutoff_frequency(1900.0, self.audio_sample_rate as f64);
        }

        // One block's worth of scratch per channel, allocated once: the render
        // path must not allocate per block, and a block is at most 2000 samples.
        self.block_inputs = vec![0.0; p.input_channel_count * BLOCK_CAPACITY];
        self.block_conv = vec![0.0; p.input_channel_count * BLOCK_CAPACITY];

        self.leveling_filter.target = self.audio_parameters.leveler_target;
        self.leveling_filter.max_level = self.audio_parameters.leveler_max_gain;
        self.leveling_filter.min_level = self.audio_parameters.leveler_min_gain;
        self.antialiasing.set_cutoff_frequency(
            self.audio_sample_rate as f32 * 0.45,
            self.audio_sample_rate as f32,
        );

        for _ in 0..self.audio_buffer_size {
            self.audio_buffer.write(0);
        }
    }

    /// `Synthesizer::initializeImpulseResponse`
    /// True once a non-empty impulse response has been installed with
    /// [`Synthesizer::initialize_impulse_response`].
    ///
    /// The reference stores the recording from the application and would read
    /// uninitialised memory if asked to render before that; the port refuses.
    pub fn has_impulse_response(&self) -> bool {
        !self.filters.is_empty() && self.filters[0].convolution.sample_count() > 0
    }

    pub fn initialize_impulse_response(
        &mut self,
        impulse_response: &[i16],
        volume: f32,
        index: usize,
    ) {
        if index >= self.filters.len() {
            return;
        }
        let mut clipped_length = 0usize;
        for (i, &sample) in impulse_response.iter().enumerate() {
            if (sample as i32).abs() > 100 {
                clipped_length = i + 1;
            }
        }

        let sample_count = clipped_length.min(10000);
        self.filters[index].convolution.initialize(sample_count);
        let response = self.filters[index].convolution.impulse_response_mut();
        for i in 0..sample_count {
            // `volume * impulseResponse[i] / INT16_MAX` — the multiplication
            // happens before the division in C++.
            response[i] = volume * impulse_response[i] as f32 / i16::MAX as f32;
        }
    }

    /// `Synthesizer::readAudioOutput` — reads up to `samples`, zero-filling the
    /// tail, and returns how many real samples were produced.
    /// Put already-rendered samples back into the audio buffer, in order.
    ///
    /// Only the asynchronous renderer needs this: when it is switched off mid-run,
    /// the samples it had collected but nobody had read yet belong in front of
    /// whatever `read_audio_output` returns next.
    pub fn write_audio_output(&mut self, samples: &[i16]) {
        for sample in samples {
            self.audio_buffer.write(*sample);
        }
    }

    pub fn read_audio_output(&mut self, buffer: &mut [i16]) -> usize {
        let samples = buffer.len();
        let new_data_length = self.audio_buffer.size();
        let consumed = samples.min(new_data_length);

        self.audio_buffer.read_and_remove(consumed, buffer);

        for value in buffer.iter_mut().skip(consumed) {
            *value = 0;
        }

        consumed
    }

    /// `Synthesizer::writeInput`. Returns false without changing input state if
    /// the clock cannot represent a positive interpolation span within the ring.
    /// A full-ring span aliases its endpoints; larger spans can wrap the loop
    /// counter indefinitely in the reference algorithm. Callers must report this
    /// failure rather than treating rejected input as rendered silence.
    #[must_use = "report rejected audio input rather than silently dropping it"]
    pub fn write_input(&mut self, data: &[f64]) -> bool {
        if data.len() < self.input_channel_count {
            return false;
        }
        let span = self.audio_sample_rate as f64 / self.input_sample_rate as f64;
        if !span.is_finite() || span <= 0.0 || span >= self.input_buffer_size as f64 {
            return false;
        }
        let mut next_write_offset = self.input_write_offset + span;
        if next_write_offset >= self.input_buffer_size as f64 {
            next_write_offset -= self.input_buffer_size as f64;
        }
        let distance = self.input_distance(next_write_offset, self.last_input_sample_offset);
        if !distance.is_finite() || distance <= 0.0 {
            return false;
        }
        self.input_write_offset = next_write_offset;

        for i in 0..self.input_channel_count {
            let last_input_sample = self.input_channels[i].last_input_sample;
            let base_index = self.input_channels[i].data.write_index();

            let mut s = self.input_distance(base_index as f64, self.last_input_sample_offset);
            while s <= distance {
                if s >= self.input_buffer_size as f64 {
                    s -= self.input_buffer_size as f64;
                }

                let f = s / distance;
                let sample = last_input_sample * (1.0 - f) + data[i] * f;

                // The reference narrows to float before the (double) filter and
                // the resulting f64 is stored in a float ring buffer.
                let filtered = self.filters[i].antialiasing.fast_f(sample as f32 as f64) as f32;
                self.input_channels[i].data.write(filtered);

                s += 1.0;
            }

            self.input_channels[i].last_input_sample = data[i];
        }

        self.last_input_sample_offset = self.input_write_offset;
        true
    }

    /// `Synthesizer::endInputBlock`
    pub fn end_input_block(&mut self) {
        for channel in self.input_channels.iter_mut() {
            channel.data.remove_beginning(self.input_samples_read);
        }

        if self.input_channel_count != 0 {
            self.latency = self.input_channels[0].data.size();
        }

        self.input_samples_read = 0;
        self.processed = false;
    }

    pub fn get_latency(&self) -> f64 {
        self.latency as f64 / self.audio_sample_rate as f64
    }

    /// `Synthesizer::inputDistance`
    pub fn input_distance(&self, s1: f64, s0: f64) -> f64 {
        if s1 < s0 {
            self.input_buffer_size as f64 - s0 + s1
        } else {
            s1 - s0
        }
    }

    pub fn set_input_sample_rate(&mut self, sample_rate: f64) {
        if sample_rate != self.input_sample_rate as f64 {
            self.input_sample_rate = sample_rate as f32;
        }
    }

    /// Body of `Synthesizer::renderAudio()` without the condition-variable
    /// wait: pull one block of input, render it, return the block length.
    pub fn render_block(&mut self, rng: &mut Rng) -> usize {
        let threads = self.channel_threads();
        self.render_block_with_threads(rng, 8, threads)
    }

    /// The number of threads phase B should use right now: the configured one,
    /// or -- for `0` -- one per channel bounded by the cores this machine has.
    pub fn channel_threads(&self) -> usize {
        if self.channel_threads > 0 {
            return self.channel_threads;
        }
        let cores = std::thread::available_parallelism()
            .map(|count| count.get())
            .unwrap_or(1);
        cores.min(self.input_channel_count).max(1)
    }

    /// Set the number of threads phase B may use; `0` restores "one per channel".
    pub fn set_channel_threads(&mut self, threads: usize) {
        self.channel_threads = threads;
    }

    /// How long the next block will be, from the buffers as they stand.
    pub fn pending_block_length(&self) -> usize {
        if self.input_channels.is_empty() || self.input_buffer_size == 0 {
            return 0;
        }
        let available = self.audio_buffer.size();
        let n = (2000i64 - available as i64).max(0) as usize;
        n.min(self.input_channels[0].data.size())
    }

    /// The body with the block length fixed by the caller.
    ///
    /// The async renderer makes this block's random draws on the frame thread --
    /// so the shared `rand()` sequence sees the same order it saw when the block
    /// was rendered inline -- and has to know how many samples the block will be
    /// before it can draw them. The length is a function of the synthesizer's
    /// own state, which is frozen while the block is abroad, so the caller and
    /// this function always agree; passing it in makes that agreement explicit.
    pub fn render_block_prepared(
        &mut self,
        noise: &[f32],
        block_length: usize,
        width: usize,
        threads: usize,
    ) -> usize {
        let mut random = RandomSource::Prepared(noise, 0);
        self.render_block_with_source(&mut random, Some(block_length), width, threads)
    }

    /// The body, with both knobs explicit: `width` for phase B's batching and
    /// `threads` for whether its channels run at once.
    ///
    /// `width` is how many output samples the convolution may batch at once:
    /// eight (one AVX2 lane each), two (the `f_two`/`f_pair_two` paths), or one,
    /// which is the reference's own order. The rendered audio has to be
    /// identical at every width, and `every_batching_width_renders_the_same_audio`
    /// is what says so. Nothing outside this file has any reason to pass
    /// anything but eight.
    fn render_block_with_threads(&mut self, rng: &mut Rng, width: usize, threads: usize) -> usize {
        let mut random = RandomSource::Stream(rng);
        self.render_block_with_source(&mut random, None, width, threads)
    }

    /// The body: `block_length` is `None` when it is to be computed from the
    /// buffers, which is what the inline path does.
    fn render_block_with_source(
        &mut self,
        random: &mut RandomSource,
        block_length: Option<usize>,
        width: usize,
        threads: usize,
    ) -> usize {
        if self.input_channels.is_empty() || self.input_buffer_size == 0 {
            self.input_samples_read = 0;
            self.processed = true;
            return 0;
        }
        let n = block_length
            .unwrap_or_else(|| self.pending_block_length())
            .min(self.input_buffer_size);

        // `RingBuffer::read` copies without consuming: the pending samples are
        // only removed by the next `endInputBlock`, exactly as in the original.
        for i in 0..self.input_channel_count {
            let block = self.input_channels[i].data.read_block(n);
            self.input_channels[i].transfer_buffer[..n].copy_from_slice(&block);
        }

        self.input_samples_read = n;
        self.processed = true;

        for i in 0..self.input_channel_count {
            self.filters[i].air_noise_low_pass.set_cutoff_frequency(
                self.audio_parameters.air_noise_frequency_cutoff,
                self.audio_sample_rate,
            );
            self.filters[i]
                .jitter_filter
                .set_jitter_scale(self.audio_parameters.input_sample_noise);
        }

        // Three phases, because the chain around the convolution is coupled in
        // three different ways:
        //
        //   A. input -- one shared `rand()` stream, two draws per sample in
        //      channel order, and one air-noise low pass shared by both
        //      channels. Sequential: sample by sample, channel by channel.
        //   B. convolution -- one independent shift register per channel and
        //      nothing else. Its results do not depend on the order the channels
        //      are computed in, which is the whole reason this phase exists.
        //   C. the tail -- `antialiasing` and `leveling_filter` are one filter
        //      each for the whole synthesizer, so this runs sample by sample, in
        //      order, after every channel has been convolved.
        //
        // The split is exact, not merely convenient: the input filters and the
        // convolution filters are disjoint state, so generating a block of input
        // ahead of the convolution cannot move a bit. `every_batching_width_
        // renders_the_same_audio` (three widths, mono and stereo) and the audio
        // gate are what hold that claim.
        self.ensure_block_buffers(n);

        let channels = self.input_channel_count;
        let air_noise = self.audio_parameters.air_noise;
        let df_f_mix = self.audio_parameters.df_f_mix;

        // A. Input, both channels, in the reference's draw order.
        for i in 0..n {
            for channel in 0..channels {
                let value = self.channel_input(channel, i, random, air_noise, df_f_mix);
                self.block_inputs[channel * n + i] = value;
            }
        }

        // B. Convolution, on `threads` channels at a time.
        self.convolve_block(n, width, threads);

        // C. Mix and finish, one sample at a time.
        let conv_amount = self.audio_parameters.convolution;
        for i in 0..n {
            let mut signal = 0.0f32;
            for channel in 0..channels {
                let v = self.block_inputs[channel * n + i];
                let conv = self.block_conv[channel * n + i];
                // Accumulated into a fresh zero exactly as `render_audio` does,
                // so the sign of a zero comes out the same.
                signal += conv_amount * conv + (1.0 - conv_amount) * v;
            }
            let sample = self.finish_sample(signal);
            self.audio_buffer.write(sample);
        }

        n
    }

    /// Make sure the scratch holds `input_channel_count` strides of `n`.
    fn ensure_block_buffers(&mut self, n: usize) {
        let needed = self.input_channel_count * BLOCK_CAPACITY.max(n);
        if self.block_inputs.len() < needed {
            self.block_inputs.resize(needed, 0.0);
        }
        if self.block_conv.len() < needed {
            self.block_conv.resize(needed, 0.0);
        }
    }

    /// Phase B: every channel's convolution over the block, into `block_conv`.
    ///
    /// This is the only place in the render path where the number of threads may
    /// vary, and it is safe because a channel's convolution touches nothing but
    /// that channel's own shift register: `filters[0]` and `filters[1]` are
    /// disjoint, `block_inputs` is read only, and the two halves of `block_conv`
    /// are disjoint. Nothing is summed across channels here -- phase C does that,
    /// in order -- so spawning and joining cannot reorder an operation.
    fn convolve_block(&mut self, n: usize, width: usize, threads: usize) {
        let channels = self.input_channel_count;

        if channels == 2 && threads >= 2 && n > 0 {
            let (first, second) = self.filters.split_at_mut(1);
            let (input_first, input_second) = self.block_inputs.split_at(n);
            let (conv_first, conv_second) = self.block_conv.split_at_mut(n);
            let (left_filter, right_filter) = (&mut first[0], &mut second[0]);

            std::thread::scope(|scope| {
                scope.spawn(move || {
                    convolve_channel(left_filter, &input_first[..n], &mut conv_first[..n], width)
                });
                scope.spawn(move || {
                    convolve_channel(
                        right_filter,
                        &input_second[..n],
                        &mut conv_second[..n],
                        width,
                    )
                });
            });
            return;
        }

        for channel in 0..channels {
            let input = &self.block_inputs[channel * n..(channel + 1) * n];
            let conv = &mut self.block_conv[channel * n..(channel + 1) * n];
            convolve_channel(&mut self.filters[channel], input, conv, width);
        }
    }

    /// One channel's signal up to the convolution: jitter, DC removal,
    /// differentiation, the shared air-noise low pass and the mix that feeds the
    /// impulse response. The two `rand()` draws happen here, in channel order,
    /// because that is the order the reference makes them in.
    fn channel_input(
        &mut self,
        i: usize,
        input_sample: usize,
        random: &mut RandomSource,
        air_noise: f32,
        df_f_mix: f32,
    ) -> f32 {
        // Consumed but unused in the reference; the draw still advances the
        // shared sequence, so it must be kept.
        random.discard();

        let input = self.input_channels[i].transfer_buffer[input_sample];

        let jittered_sample = self.filters[i].jitter_filter.fast_f(input, 1.0);

        let f_in = jittered_sample;
        let f_dc = self.filters[i].input_dc_filter.fast_f(f_in);
        let f = f_in - f_dc;
        let f_p = self.filters[i].derivative.f(f_in);

        let noise = random.noise();
        // Note: `m_filters->` in the reference -- always channel 0.
        let r = self.filters[0].air_noise_low_pass.fast_f(noise);
        let r_mixed = air_noise * r + (1.0 - air_noise);

        let mut v_in = f_p * df_f_mix + f * r_mixed * (1.0 - df_f_mix);
        if v_in.is_subnormal() {
            v_in = 0.0;
        }

        v_in
    }

    /// `Synthesizer::renderAudio(int inputSample)`
    pub fn render_audio(&mut self, input_sample: usize, rng: &mut Rng) -> i16 {
        let air_noise = self.audio_parameters.air_noise;
        let df_f_mix = self.audio_parameters.df_f_mix;
        let conv_amount = self.audio_parameters.convolution;

        let mut random = RandomSource::Stream(rng);
        let mut signal = 0.0f32;

        if self.input_channel_count == 2 {
            // The two channels differ in nothing but their own samples, and their
            // convolutions are independent: rendering them one after the other
            // makes the second wait for the first to finish its 10 000-dependent-
            // add chain. `ConvolutionFilter::f_pair` runs both chains in one pass
            // and returns the same pair of floats `f` would have.
            let v_0 = self.channel_input(0, input_sample, &mut random, air_noise, df_f_mix);
            let v_1 = self.channel_input(1, input_sample, &mut random, air_noise, df_f_mix);

            let (left, right) = self.filters.split_at_mut(1);
            let (conv_0, conv_1) = ConvolutionFilter::f_pair(
                &mut left[0].convolution,
                v_0,
                &mut right[0].convolution,
                v_1,
            );

            signal += conv_amount * conv_0 + (1.0 - conv_amount) * v_0;
            signal += conv_amount * conv_1 + (1.0 - conv_amount) * v_1;
        } else {
            for i in 0..self.input_channel_count {
                let v_in = self.channel_input(i, input_sample, &mut random, air_noise, df_f_mix);
                let conv_out = self.filters[i].convolution.f(v_in);
                let v = conv_amount * conv_out + (1.0 - conv_amount) * v_in;
                signal += v;
            }
        }

        self.finish_sample(signal)
    }

    /// `Synthesizer::renderAudio`'s tail: anti-aliasing, leveling, volume, and
    /// the conversion to `i16`. Inlined into both render paths: a sample is 2 us
    /// of convolution, but the stereo path calls this 44 100 times a second too.
    #[inline]
    fn finish_sample(&mut self, mut signal: f32) -> i16 {
        signal = self.antialiasing.fast_f(signal);

        self.leveling_filter.target = self.audio_parameters.leveler_target;
        let leveled = self.leveling_filter.f(signal);
        let v_leveled = leveled * self.audio_parameters.volume;
        let mut r_int = v_leveled.round() as i32;
        if r_int > i16::MAX as i32 {
            r_int = i16::MAX as i32;
        } else if r_int < i16::MIN as i32 {
            r_int = i16::MIN as i32;
        }

        r_int as i16
    }

    pub fn get_leveler_gain(&self) -> f32 {
        self.leveling_filter.attenuation()
    }

    pub fn audio_parameters(&self) -> AudioParameters {
        self.audio_parameters
    }

    pub fn set_audio_parameters(&mut self, params: AudioParameters) {
        self.audio_parameters = params;
    }
}

/// One channel's convolution over a whole block.
///
/// Eight samples per pass where the response is long enough for `f_multi8`, then
/// two through `f_two`, then one at a time. Each of those is bit-identical to the
/// `f` calls it replaces -- one lane is one sum in `f`'s order -- so the width is
/// a speed decision and nothing else, and this function is what makes the choice
/// per channel rather than per block.
fn convolve_channel(
    filter: &mut ProcessingFilters,
    input: &[f32],
    output: &mut [f32],
    width: usize,
) {
    let taps = filter.convolution.sample_count();
    let n = input.len();
    let mut i = 0;

    if width >= 8 && taps >= 8 {
        while i + 8 <= n {
            let mut samples = [0.0f32; 8];
            samples.copy_from_slice(&input[i..i + 8]);
            let convolved = filter.convolution.f_multi8(samples);
            output[i..i + 8].copy_from_slice(&convolved);
            i += 8;
        }
    }

    if width >= 2 && taps >= 2 {
        while i + 1 < n {
            let (a, b) = filter.convolution.f_two(input[i], input[i + 1]);
            output[i] = a;
            output[i + 1] = b;
            i += 2;
        }
    }

    while i < n {
        output[i] = filter.convolution.f(input[i]);
        i += 1;
    }
}

impl Default for Synthesizer {
    fn default() -> Self {
        Self::new()
    }
}

/// `DelayFilter` for the exhaust path, kept here so the simulator can build the
/// per-cylinder delay from the header/pipe lengths.
pub type ExhaustDelayFilter = DelayFilter;

/// Speed of sound used by `PistonEngineSimulator::placeAndInitialize` to turn a
/// header/pipe length into a delay (`units::m` and `units::sec` are 1.0).
pub const SPEED_OF_SOUND: f64 = 343.0;

#[cfg(test)]
mod tests {
    use super::*;

    /// An impulse response is mandatory: the reference indexes
    /// `m_shiftRegister` unconditionally, so an uninitialised convolution
    /// filter is undefined behaviour (a panic here).
    fn unit_impulse_response() -> Vec<i16> {
        let mut response = vec![0i16; 8];
        response[0] = i16::MAX;
        response
    }

    fn test_synth() -> Synthesizer {
        let mut synth = Synthesizer::new();
        synth.initialize(&SynthesizerParameters {
            input_channel_count: 1,
            input_buffer_size: 4096,
            audio_buffer_size: 44100,
            input_sample_rate: 10000.0,
            audio_sample_rate: 44100.0,
            initial_audio_parameters: AudioParameters::default(),
        });
        let response = unit_impulse_response();
        synth.initialize_impulse_response(&response, 1.0, 0);
        synth
    }

    #[test]
    fn unsupported_resampling_spans_are_rejected_without_mutating_input() {
        let mut synth = test_synth();
        let threshold = synth.audio_sample_rate / synth.input_buffer_size as f32;
        for rate in [
            0.0,
            -1.0,
            f32::NAN,
            f32::INFINITY,
            threshold,
            threshold * 0.5,
        ] {
            synth.set_input_sample_rate(rate as f64);
            let offset = synth.input_write_offset;
            let last = synth.last_input_sample_offset;
            let sample = synth.input_channels[0].last_input_sample;
            let size = synth.input_channels[0].data.size();
            assert!(!synth.write_input(&[0.5]), "rate {rate}");
            assert_eq!(synth.input_write_offset, offset);
            assert_eq!(synth.last_input_sample_offset, last);
            assert_eq!(synth.input_channels[0].last_input_sample, sample);
            assert_eq!(synth.input_channels[0].data.size(), size);
        }
        // A supported rate can still be installed and written after rejection.
        synth.set_input_sample_rate((threshold * 1.01) as f64);
        assert!(synth.write_input(&[0.5]));
        synth.set_input_sample_rate(10000.0);
        assert!(synth.write_input(&[0.25]));
    }

    #[test]
    fn silence_in_produces_silence_out_apart_from_dither() {
        let mut synth = test_synth();
        let mut rng = Rng::new(1);
        let mut peak = 0i16;

        for _ in 0..200 {
            assert!(synth.write_input(&[0.0]));
            synth.end_input_block();
            let n = synth.render_block(&mut rng);
            let mut buffer = vec![0i16; n];
            let read = synth.read_audio_output(&mut buffer);
            for &s in &buffer[..read] {
                peak = peak.max(s.abs());
            }
        }

        assert!(peak < 500, "unexpected output level for silence: {peak}");
    }

    #[test]
    fn render_block_consumes_the_pending_input() {
        let mut synth = test_synth();
        let mut rng = Rng::new(1);

        // 100 input samples at 10 kHz is ~441 samples at 44.1 kHz.
        for _ in 0..100 {
            assert!(synth.write_input(&[1.0]));
        }
        synth.end_input_block();

        let pending = synth.input_channels[0].data.size();
        assert!(pending > 0);

        let n = synth.render_block(&mut rng);
        assert_eq!(n, pending);
        assert_eq!(synth.audio_buffer.size(), n);

        let mut buffer = vec![0i16; n];
        let read = synth.read_audio_output(&mut buffer);
        assert_eq!(read, n);
    }

    #[test]
    fn latency_tracks_the_pending_input() {
        let mut synth = test_synth();
        for _ in 0..10 {
            assert!(synth.write_input(&[0.5]));
        }
        synth.end_input_block();
        assert!(synth.get_latency() > 0.0);

        let mut rng = Rng::new(1);
        synth.render_block(&mut rng);
        synth.read_audio_output(&mut vec![0i16; 4096]);
        synth.end_input_block();
        assert_eq!(synth.latency, 0);
    }

    fn block_test_synth(channels: usize) -> Synthesizer {
        let mut synth = Synthesizer::new();
        synth.initialize(&SynthesizerParameters {
            input_channel_count: channels,
            input_buffer_size: 4096,
            audio_buffer_size: 44100,
            input_sample_rate: 10000.0,
            audio_sample_rate: 44100.0,
            initial_audio_parameters: AudioParameters::default(),
        });

        // The engine's own clip: 10 000 taps is the cap an exhaust response
        // reaches, and the amplitude stays above the >100 threshold the
        // synthesizer uses to find the response's end, so all 10 000 taps are
        // kept. That matters: the batched paths only run at eight taps or
        // more, and `f_multi`'s main loop is `sample_count - 8` long.
        for channel in 0..channels {
            let response: Vec<i16> = (0..10_000)
                .map(|i| {
                    let value = ((i as i64 * 7919 + channel as i64 * 104_729) % 2001) - 1000;
                    let amplitude = 20_000 / (1 + i as i64 / 200);
                    (value * amplitude / 2000) as i16
                })
                .collect();
            synth.initialize_impulse_response(&response, 1.0, channel);
        }

        synth
    }

    const BLOCKS: usize = 40;

    fn render_blocks(channels: usize, width: usize, threads: usize) -> Vec<i16> {
        render_blocks_with(channels, width, threads, false)
    }

    /// The same run, with the block's randomness drawn in advance when
    /// `prepared` -- the shape the asynchronous renderer uses.
    fn render_blocks_with(
        channels: usize,
        width: usize,
        threads: usize,
        prepared: bool,
    ) -> Vec<i16> {
        let mut synth = block_test_synth(channels);
        let mut rng = Rng::new(7);
        let mut out = Vec::new();

        for block in 0..BLOCKS {
            // 100 input samples at 10 kHz is 441 at 44.1 kHz: 55 batches of
            // eight and a one-sample remainder, so every path is used.
            for i in 0..100 {
                let frame = (block * 100 + i) as i64;
                let left = ((frame * 7919 % 2001) - 1000) as f64 / 1000.0;
                let right = ((frame * 104_729 % 2001) - 1000) as f64 / 1000.0;
                assert!(match channels {
                    1 => synth.write_input(&[0.5 * left]),
                    _ => synth.write_input(&[0.5 * left, 0.5 * right]),
                });
            }
            synth.end_input_block();
            if prepared {
                let block_length = synth.pending_block_length();
                let noise = draw_block_noise(&mut rng, channels, block_length);
                synth.render_block_prepared(&noise, block_length, width, threads);
            } else {
                synth.render_block_with_threads(&mut rng, width, threads);
            }
            let mut audio = vec![0i16; 4096];
            let produced = synth.read_audio_output(&mut audio);
            out.extend_from_slice(&audio[..produced]);
        }

        out
    }

    /// Eight output samples per pass is a claim about arithmetic, not about
    /// speed: the batching may not move a single sample. This drives the same
    /// synthesizer state three times -- eight samples at a time, two, and one --
    /// over a 10 000-tap response and a block layout that leaves a remainder,
    /// and requires the three to agree sample for sample, on one channel and on
    /// two.
    ///
    /// The remainder is the point. Whoever fixed the batching first had the
    /// offset conventions of `f` and `f_multi` disagreeing by one register
    /// position: each path was exact on its own, and the first sample after a
    /// batch was not. A block is 441 samples, so 55 batches of eight are
    /// followed by exactly that one sample -- sample 440 is the first that can
    /// show it.
    #[test]
    fn every_batching_width_renders_the_same_audio() {
        for channels in [1usize, 2] {
            let eight = render_blocks(channels, 8, 1);
            let two = render_blocks(channels, 2, 1);
            let one = render_blocks(channels, 1, 1);

            assert_eq!(eight.len(), one.len(), "{channels} channels");
            assert_eq!(two.len(), one.len(), "{channels} channels");
            assert_ne!(eight.iter().filter(|s| **s != 0).count(), 0);

            for (name, other) in [("two", &two), ("one", &one)] {
                if let Some(index) = eight.iter().zip(other.iter()).position(|(a, b)| a != b) {
                    panic!(
                        "{channels} channels: eight-wide and {name}-wide disagree at \
                         sample {index}: {} != {}",
                        eight[index], other[index]
                    );
                }
            }
        }
    }

    /// The asynchronous renderer makes a block's random draws on the frame thread
    /// -- the physics and the audio share one `rand()` sequence, so the sequence
    /// has to be consumed in the reference's order whichever thread renders -- and
    /// hands them over. A block rendered from those draws has to be the block the
    /// inline renderer produced, sample for sample.
    #[test]
    fn prepared_noise_renders_the_same_audio_as_the_stream() {
        for channels in [1usize, 2] {
            let inline = render_blocks_with(channels, 8, 1, false);
            let prepared = render_blocks_with(channels, 8, 1, true);

            assert_ne!(
                inline.iter().filter(|s| **s != 0).count(),
                0,
                "{channels} channels"
            );
            assert_eq!(inline.len(), prepared.len(), "{channels} channels");

            if let Some(index) = inline.iter().zip(prepared.iter()).position(|(a, b)| a != b) {
                panic!(
                    "{channels} channels: the prepared draws and the shared stream \
                     disagree at sample {index}: {} != {}",
                    inline[index], prepared[index]
                );
            }
        }
    }

    /// The thread count is a scheduling decision, not an arithmetic one: two
    /// channels convolved by two threads have to be the same samples as two
    /// channels convolved by one, and asking for four has to be the same again --
    /// a stereo synthesizer has two convolutions to hand out, and the rest of the
    /// block (input, mix, antialiasing, leveling) stays sequential whatever the
    /// count says.
    #[test]
    fn every_thread_count_renders_the_same_audio() {
        for channels in [1usize, 2] {
            let one = render_blocks(channels, 8, 1);
            assert_ne!(
                one.iter().filter(|s| **s != 0).count(),
                0,
                "{channels} channels"
            );

            for threads in [2usize, 4] {
                let other = render_blocks(channels, 8, threads);
                assert_eq!(
                    one.len(),
                    other.len(),
                    "{channels} channels, {threads} threads"
                );

                if let Some(index) = one.iter().zip(other.iter()).position(|(a, b)| a != b) {
                    panic!(
                        "{channels} channels: {threads} threads and one disagree at sample \
                         {index}: {} != {}",
                        one[index], other[index]
                    );
                }
            }
        }
    }

    /// Golden output from `tools/parity/dsp_reference.cpp`'s synthesizer case:
    /// one 1600-scaled sample per frame, the deterministic impulse response, and
    /// the default audio parameters.
    #[test]
    fn renders_the_reference_audio() {
        let mut synth = Synthesizer::new();
        synth.initialize(&SynthesizerParameters {
            input_channel_count: 1,
            input_buffer_size: 4096,
            audio_buffer_size: 44100,
            input_sample_rate: 10000.0,
            audio_sample_rate: 44100.0,
            initial_audio_parameters: AudioParameters::default(),
        });

        let response: Vec<i16> = (0..512)
            .map(|i| {
                let value = ((i as i32 * 7919) % 4001) - 2000;
                let envelope = 255 - (i as i32 % 256);
                (value * envelope / 256) as i16
            })
            .collect();
        synth.initialize_impulse_response(&response, 1.0, 0);

        const EXPECTED: [i16; 20] = [
            0, 0, 0, 0, 0, 0, 0, 0, 0, 44, 423, 220, -1070, -914, -85, -1686, -2543, -517, -2744,
            -8277,
        ];

        let mut rng = Rng::new(1);
        let mut actual = Vec::new();
        let mut sample_index = 0usize;

        for _ in 0..5 {
            let input = ((sample_index as i64 * 7919) % 2001 - 1000) as f64 / 1000.0;
            sample_index += 1;
            assert!(synth.write_input(&[1600.0 * input]));
            synth.end_input_block();
            synth.render_block(&mut rng);

            let mut audio = vec![0i16; 4096];
            let produced = synth.read_audio_output(&mut audio);
            actual.extend_from_slice(&audio[..produced]);
        }

        assert_eq!(&actual[..20], &EXPECTED);
    }

    #[test]
    fn zero_channel_or_empty_impulse_synth_does_not_panic() {
        let mut zero_ch = Synthesizer::new();
        zero_ch.initialize(&SynthesizerParameters {
            input_channel_count: 0,
            ..Default::default()
        });
        assert_eq!(zero_ch.pending_block_length(), 0);
        zero_ch.initialize_impulse_response(&[1000], 1.0, 0);
        let mut rng = Rng::new(1);
        assert_eq!(zero_ch.render_block(&mut rng), 0);

        let mut silent_ir = test_synth();
        assert!(!silent_ir.write_input(&[]));
        silent_ir.initialize_impulse_response(&[0, 50, -50], 1.0, 0);
        assert!(!silent_ir.has_impulse_response());
        assert!(silent_ir.write_input(&[1.0]));
        silent_ir.end_input_block();
        let rendered = silent_ir.render_block(&mut rng);
        assert!(rendered > 0);
    }
}

/// Where `channel_input` takes its two draws per sample from.
///
/// The physics and the audio share one `rand()` sequence, which is why the
/// renderer cannot simply carry its own generator: the sequence has to be
/// consumed in the same order whichever thread renders. `Stream` is the inline
/// case -- draw as the reference does. `Prepared` is the async case -- the draws
/// were made on the frame thread, in the reference's order, before the block was
/// handed over.
pub enum RandomSource<'a> {
    Stream(&'a mut Rng),
    Prepared(&'a [f32], usize),
}

impl RandomSource<'_> {
    /// The reference draws and discards one value before the noise sample; the
    /// draw has to happen even though its value is unused.
    fn discard(&mut self) {
        if let RandomSource::Stream(rng) = self {
            let _ = (2.0 * rng.next_unit() - 1.0) as f32;
        }
    }

    fn noise(&mut self) -> f32 {
        match self {
            RandomSource::Stream(rng) => (2.0 * rng.next_unit() - 1.0) as f32,
            RandomSource::Prepared(values, index) => {
                let value = values[*index];
                *index += 1;
                value
            }
        }
    }
}

/// One block's draws, taken up front for [`Synthesizer::render_block_prepared`].
///
/// The order is phase A's exactly -- per sample, per channel, discarded draw then
/// noise -- so a block rendered from this slice consumes the shared sequence
/// where the inline renderer would have.
pub fn draw_block_noise(rng: &mut Rng, channels: usize, samples: usize) -> Vec<f32> {
    let mut noise = Vec::with_capacity(channels * samples);
    for _ in 0..samples {
        for _ in 0..channels {
            let _discarded = (2.0 * rng.next_unit() - 1.0) as f32;
            noise.push((2.0 * rng.next_unit() - 1.0) as f32);
        }
    }
    noise
}

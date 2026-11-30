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
            filters
                .air_noise_low_pass
                .set_cutoff_frequency(self.audio_parameters.air_noise_frequency_cutoff, self.audio_sample_rate);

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

    /// `Synthesizer::writeInput`
    pub fn write_input(&mut self, data: &[f64]) {
        self.input_write_offset +=
            self.audio_sample_rate as f64 / self.input_sample_rate as f64;
        if self.input_write_offset >= self.input_buffer_size as f64 {
            self.input_write_offset -= self.input_buffer_size as f64;
        }

        for i in 0..self.input_channel_count {
            let last_input_sample = self.input_channels[i].last_input_sample;
            let base_index = self.input_channels[i].data.write_index();
            let distance =
                self.input_distance(self.input_write_offset, self.last_input_sample_offset);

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
        self.render_block_with(rng, 8)
    }

    /// The same, with the widest convolution pass it is allowed to use.
    ///
    /// `width` is how many output samples the convolution may batch at once:
    /// eight (one AVX2 lane each), two (the `f_two`/`f_pair_two` paths), or one,
    /// which is the reference's own order. The rendered audio has to be
    /// identical at every width, and `every_batching_width_renders_the_same_audio`
    /// is what says so. Nothing outside this file has any reason to pass
    /// anything but eight.
    fn render_block_with(&mut self, rng: &mut Rng, width: usize) -> usize {
        let available = self.audio_buffer.size();
        let n = (2000i64 - available as i64).max(0) as usize;
        let n = n.min(self.input_channels[0].data.size());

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

        // A convolution is one dependent add per tap, so one sample at a time
        // leaves the pipeline empty. Two samples at a time gives two chains for a
        // mono signal (`render_audio_pair`) and four for a stereo one, where each
        // channel contributes two (`render_audio_pair_stereo`). Anything else,
        // and the odd last sample of a block, goes through the one-sample path.
        let mut i = 0;

        // Eight samples at a time first: `f_multi8` puts one *output sample* in
        // each AVX2 lane, so eight samples of one channel, or eight of each of
        // two, cost about what four scalar chains cost. Every lane is a separate
        // sum in `f`'s order, which is why this is exact (see `ConvolutionFilter`).
        if width >= 8 && self.filters[0].convolution.sample_count() >= 8 {
            if self.input_channel_count == 1 {
                while i + 8 <= n {
                    for sample in self.render_audio_eight(i, rng) {
                        self.audio_buffer.write(sample);
                    }
                    i += 8;
                }
            } else if self.input_channel_count == 2
                && self.filters[1].convolution.sample_count() >= 8
            {
                while i + 8 <= n {
                    for sample in self.render_audio_eight_stereo(i, rng) {
                        self.audio_buffer.write(sample);
                    }
                    i += 8;
                }
            }
        }

        if width >= 2 && self.filters[0].convolution.sample_count() >= 2 {
            if self.input_channel_count == 1 {
                while i + 1 < n {
                    let (first, second) = self.render_audio_pair(i, rng);
                    self.audio_buffer.write(first);
                    self.audio_buffer.write(second);
                    i += 2;
                }
            } else if self.input_channel_count == 2
                && self.filters[1].convolution.sample_count() >= 2
            {
                while i + 1 < n {
                    let (first, second) = self.render_audio_pair_stereo(i, rng);
                    self.audio_buffer.write(first);
                    self.audio_buffer.write(second);
                    i += 2;
                }
            }
        }

        while i < n {
            let sample = self.render_audio(i, rng);
            self.audio_buffer.write(sample);
            i += 1;
        }

        n
    }

    /// One channel's signal up to the convolution: jitter, DC removal,
    /// differentiation, the shared air-noise low pass and the mix that feeds the
    /// impulse response. The two `rand()` draws happen here, in channel order,
    /// because that is the order the reference makes them in.
    fn channel_input(
        &mut self,
        i: usize,
        input_sample: usize,
        rng: &mut Rng,
        air_noise: f32,
        df_f_mix: f32,
    ) -> f32 {
        // Consumed but unused in the reference; the draw still advances the
        // shared sequence, so it must be kept.
        let _r_0 = (2.0 * rng.next_unit() - 1.0) as f32;

        let input = self.input_channels[i].transfer_buffer[input_sample];

        let jittered_sample = self.filters[i].jitter_filter.fast_f(input, 1.0);

        let f_in = jittered_sample;
        let f_dc = self.filters[i].input_dc_filter.fast_f(f_in);
        let f = f_in - f_dc;
        let f_p = self.filters[i].derivative.f(f_in);

        let noise = (2.0 * rng.next_unit() - 1.0) as f32;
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

        let mut signal = 0.0f32;

        if self.input_channel_count == 2 {
            // The two channels differ in nothing but their own samples, and their
            // convolutions are independent: rendering them one after the other
            // makes the second wait for the first to finish its 10 000-dependent-
            // add chain. `ConvolutionFilter::f_pair` runs both chains in one pass
            // and returns the same pair of floats `f` would have.
            let v_0 = self.channel_input(0, input_sample, rng, air_noise, df_f_mix);
            let v_1 = self.channel_input(1, input_sample, rng, air_noise, df_f_mix);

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
                let v_in = self.channel_input(i, input_sample, rng, air_noise, df_f_mix);
                let conv_out = self.filters[i].convolution.f(v_in);
                let v = conv_amount * conv_out + (1.0 - conv_amount) * v_in;
                signal += v;
            }
        }

        self.finish_sample(signal)
    }

    /// Eight consecutive samples of a mono signal, one per AVX2 lane.
    ///
    /// The `rand()` draws are taken in the same order the one- and two-sample
    /// paths take them -- sample by sample, channel by channel within a sample --
    /// and `finish_sample` still runs once per sample, in order, so every
    /// stateful filter in the chain (jitter, DC, derivative, the shared air-noise
    /// low pass, the leveler, the antialiaser) advances exactly as it does one
    /// sample at a time. Only the convolution is batched, and each of its eight
    /// lanes is a separate sum in `f`'s order.
    fn render_audio_eight(&mut self, input_sample: usize, rng: &mut Rng) -> [i16; 8] {
        debug_assert_eq!(self.input_channel_count, 1);

        let air_noise = self.audio_parameters.air_noise;
        let df_f_mix = self.audio_parameters.df_f_mix;
        let conv_amount = self.audio_parameters.convolution;

        let mut inputs = [0.0f32; 8];
        for (j, value) in inputs.iter_mut().enumerate() {
            *value = self.channel_input(0, input_sample + j, rng, air_noise, df_f_mix);
        }

        let convolution = self.filters[0].convolution.f_multi8(inputs);

        let mut out = [0i16; 8];
        for j in 0..8 {
            // Accumulated into a fresh zero exactly as `render_audio` does, so the
            // sign of a zero comes out the same.
            let mut signal = 0.0f32;
            signal += conv_amount * convolution[j] + (1.0 - conv_amount) * inputs[j];
            out[j] = self.finish_sample(signal);
        }

        out
    }

    /// Eight consecutive samples of each channel, one lane per sample.
    fn render_audio_eight_stereo(&mut self, input_sample: usize, rng: &mut Rng) -> [i16; 8] {
        debug_assert_eq!(self.input_channel_count, 2);

        let air_noise = self.audio_parameters.air_noise;
        let df_f_mix = self.audio_parameters.df_f_mix;
        let conv_amount = self.audio_parameters.convolution;

        let mut left_in = [0.0f32; 8];
        let mut right_in = [0.0f32; 8];

        // Sample order, channel order within a sample: the order the reference
        // makes its `rand()` draws in, whatever the batch size.
        for j in 0..8 {
            left_in[j] = self.channel_input(0, input_sample + j, rng, air_noise, df_f_mix);
            right_in[j] = self.channel_input(1, input_sample + j, rng, air_noise, df_f_mix);
        }

        let (left, right) = self.filters.split_at_mut(1);
        let left_out = left[0].convolution.f_multi8(left_in);
        let right_out = right[0].convolution.f_multi8(right_in);

        let mut out = [0i16; 8];
        for j in 0..8 {
            // The two channels' contributions, in the order `render_audio`
            // accumulates them.
            let mut signal = 0.0f32;
            signal += conv_amount * left_out[j] + (1.0 - conv_amount) * left_in[j];
            signal += conv_amount * right_out[j] + (1.0 - conv_amount) * right_in[j];
            out[j] = self.finish_sample(signal);
        }

        out
    }

    /// Two consecutive samples of a mono signal, one pass over the impulse
    /// response instead of two.
    ///
    /// `ConvolutionFilter::f_two` is bit-identical to two `f` calls. Around it,
    /// everything has to stay in sample order: the two `rand()` draws per sample
    /// are taken for `input_sample` and then `input_sample + 1`, and the tail
    /// (`finish_sample`) advances one sample at a time, so the state of the
    /// jitter, DC, derivative, noise, antialiasing and leveling filters advances
    /// exactly as it does one sample at a time.
    fn render_audio_pair(&mut self, input_sample: usize, rng: &mut Rng) -> (i16, i16) {
        debug_assert_eq!(self.input_channel_count, 1);

        let air_noise = self.audio_parameters.air_noise;
        let df_f_mix = self.audio_parameters.df_f_mix;
        let conv_amount = self.audio_parameters.convolution;

        let v_0 = self.channel_input(0, input_sample, rng, air_noise, df_f_mix);
        let v_1 = self.channel_input(0, input_sample + 1, rng, air_noise, df_f_mix);

        let (conv_0, conv_1) = self.filters[0].convolution.f_two(v_0, v_1);

        // `render_audio` accumulates into a fresh `0.0` per sample; the `+=` is
        // kept so that the sign of a zero is the same as there.
        let mut signal_0 = 0.0f32;
        signal_0 += conv_amount * conv_0 + (1.0 - conv_amount) * v_0;
        let mut signal_1 = 0.0f32;
        signal_1 += conv_amount * conv_1 + (1.0 - conv_amount) * v_1;

        (self.finish_sample(signal_0), self.finish_sample(signal_1))
    }

    /// Two consecutive samples of a stereo signal: `f_pair`'s two channels and
    /// `f_two`'s two samples in one pass over the impulse responses, four
    /// independent chains.
    ///
    /// The one-sample stereo path takes both channels' `rand()` draws for a
    /// sample before moving on, so the draws here are taken in sample order --
    /// channel 0 then channel 1 of `input_sample`, then the same two of
    /// `input_sample + 1` -- and the tail runs one sample at a time, in order.
    /// Every filter in the chain (jitter, DC, derivative, the shared air-noise
    /// low pass, the leveler, the antialiaser) therefore advances exactly as it
    /// does one sample at a time, which is what makes this bit-identical to two
    /// `render_audio` calls rather than merely equivalent.
    fn render_audio_pair_stereo(&mut self, input_sample: usize, rng: &mut Rng) -> (i16, i16) {
        debug_assert_eq!(self.input_channel_count, 2);

        let air_noise = self.audio_parameters.air_noise;
        let df_f_mix = self.audio_parameters.df_f_mix;
        let conv_amount = self.audio_parameters.convolution;

        let v_0 = self.channel_input(0, input_sample, rng, air_noise, df_f_mix);
        let v_1 = self.channel_input(1, input_sample, rng, air_noise, df_f_mix);
        let w_0 = self.channel_input(0, input_sample + 1, rng, air_noise, df_f_mix);
        let w_1 = self.channel_input(1, input_sample + 1, rng, air_noise, df_f_mix);

        let (left, right) = self.filters.split_at_mut(1);
        let (conv_0, conv_1, conv_2, conv_3) = ConvolutionFilter::f_pair_two(
            &mut left[0].convolution,
            v_0,
            w_0,
            &mut right[0].convolution,
            v_1,
            w_1,
        );

        // The first sample is the sum of both channels' first results, the second
        // the sum of both second results, each accumulated in the same order
        // `render_audio` accumulates them.
        let mut signal_0 = 0.0f32;
        signal_0 += conv_amount * conv_0 + (1.0 - conv_amount) * v_0;
        signal_0 += conv_amount * conv_2 + (1.0 - conv_amount) * v_1;
        let mut signal_1 = 0.0f32;
        signal_1 += conv_amount * conv_1 + (1.0 - conv_amount) * w_0;
        signal_1 += conv_amount * conv_3 + (1.0 - conv_amount) * w_1;

        (self.finish_sample(signal_0), self.finish_sample(signal_1))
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
    fn silence_in_produces_silence_out_apart_from_dither() {
        let mut synth = test_synth();
        let mut rng = Rng::new(1);
        let mut peak = 0i16;

        for _ in 0..200 {
            synth.write_input(&[0.0]);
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
            synth.write_input(&[1.0]);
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
            synth.write_input(&[0.5]);
        }
        synth.end_input_block();
        assert!(synth.get_latency() > 0.0);

        let mut rng = Rng::new(1);
        synth.render_block(&mut rng);
        synth.read_audio_output(&mut vec![0i16; 4096]);
        synth.end_input_block();
        assert_eq!(synth.latency, 0);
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
        fn synth(channels: usize) -> Synthesizer {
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

        fn render(channels: usize, width: usize) -> Vec<i16> {
            let mut synth = synth(channels);
            let mut rng = Rng::new(7);
            let mut out = Vec::new();

            for block in 0..BLOCKS {
                // 100 input samples at 10 kHz is 441 at 44.1 kHz: 55 batches of
                // eight and a one-sample remainder, so every path is used.
                for i in 0..100 {
                    let frame = (block * 100 + i) as i64;
                    let left = ((frame * 7919 % 2001) - 1000) as f64 / 1000.0;
                    let right = ((frame * 104_729 % 2001) - 1000) as f64 / 1000.0;
                    match channels {
                        1 => synth.write_input(&[0.5 * left]),
                        _ => synth.write_input(&[0.5 * left, 0.5 * right]),
                    }
                }
                synth.end_input_block();
                synth.render_block_with(&mut rng, width);
                let mut audio = vec![0i16; 4096];
                let produced = synth.read_audio_output(&mut audio);
                out.extend_from_slice(&audio[..produced]);
            }

            out
        }

        for channels in [1usize, 2] {
            let eight = render(channels, 8);
            let two = render(channels, 2);
            let one = render(channels, 1);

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
            synth.write_input(&[1600.0 * input]);
            synth.end_input_block();
            synth.render_block(&mut rng);

            let mut audio = vec![0i16; 4096];
            let produced = synth.read_audio_output(&mut audio);
            actual.extend_from_slice(&audio[..produced]);
        }

        assert_eq!(&actual[..20], &EXPECTED);
    }
}

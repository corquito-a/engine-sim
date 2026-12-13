//! Port of the DSP chain used by the synthesizer:
//! `ring_buffer.h`, `filter.h`, `low_pass_filter.h`, `butterworth_low_pass_filter.h`,
//! `derivative_filter.h`, `delay_filter.h`, `convolution_filter.h`,
//! `leveling_filter.h`, `jitter_filter.h`.
//!
//! Everything here is shared between the C++ and Rust builds of the *audio*
//! path, so the same transliteration rules apply as for the physics core:
//! identical operation order, and identical intermediate precision. The C++
//! mixes `float` and `double` in several places (`0.999f`, `0.9 * m_attenuation
//! + 0.1 * attenuation`, the Butterworth coefficient formulas); the explicit
//! `as` conversions below reproduce exactly where the reference narrows.
//!
//! The jitter filter uses `std::default_random_engine` +
//! `std::uniform_real_distribution<float>`, so `MinStdRand0` below replicates
//! libstdc++'s `minstd_rand0` and its `generate_canonical` adaptor. Without
//! that, the dither noise (and therefore every output sample) would differ
//! between the two implementations for reasons that have nothing to do with the
//! port.

use crate::constants;
use engine_sim_maths::Maths;

// ---------------------------------------------------------------------------
// ring_buffer.h
// ---------------------------------------------------------------------------

/// `RingBuffer<T_Data>`
#[derive(Clone, Debug)]
pub struct RingBuffer<T> {
    buffer: Vec<T>,
    capacity: usize,
    write_index: usize,
    start: usize,
}

impl<T: Copy + Default> RingBuffer<T> {
    /// `RingBuffer::RingBuffer()` — an uninitialized (zero-capacity) buffer.
    pub fn new() -> Self {
        Self {
            buffer: Vec::new(),
            capacity: 0,
            write_index: 0,
            start: 0,
        }
    }

    /// `RingBuffer::initialize`
    pub fn initialize(&mut self, capacity: usize) {
        self.buffer = vec![T::default(); capacity];
        self.capacity = capacity;
        self.write_index = 0;
        self.start = 0;
    }

    pub fn write(&mut self, data: T) {
        self.buffer[self.write_index] = data;

        self.write_index += 1;
        if self.write_index >= self.capacity {
            self.write_index = 0;
        }
    }

    /// `RingBuffer::read(size_t index)`
    pub fn read(&self, index: usize) -> T {
        if self.start + index >= self.capacity {
            self.buffer[self.start + index - self.capacity]
        } else {
            self.buffer[self.start + index]
        }
    }

    /// `RingBuffer::read(size_t n, T_Data *target)`
    pub fn read_block(&self, n: usize) -> Vec<T> {
        if n == 0 {
            return Vec::new();
        }
        assert!(
            n <= self.capacity,
            "RingBuffer::read_block length {n} exceeds capacity {}",
            self.capacity
        );
        let mut target = Vec::with_capacity(n);
        if self.start + n <= self.capacity {
            target.extend_from_slice(&self.buffer[self.start..self.start + n]);
        } else {
            let head = self.capacity - self.start;
            target.extend_from_slice(&self.buffer[self.start..self.start + head]);
            target.extend_from_slice(&self.buffer[0..n - head]);
        }
        target
    }

    /// `RingBuffer::read(size_t n, T_Data *target)` into a caller-provided
    /// slice (the C++ signature takes a raw pointer).
    pub fn read_into(&self, n: usize, target: &mut [T]) {
        if n == 0 {
            return;
        }
        assert!(
            n <= self.capacity && n <= target.len(),
            "RingBuffer::read_into length {n} out of range (capacity={}, target={})",
            self.capacity,
            target.len()
        );
        if self.start + n <= self.capacity {
            target[..n].copy_from_slice(&self.buffer[self.start..self.start + n]);
        } else {
            let head = self.capacity - self.start;
            target[..head].copy_from_slice(&self.buffer[self.start..self.start + head]);
            target[head..n].copy_from_slice(&self.buffer[0..n - head]);
        }
    }

    /// `RingBuffer::readAndRemove`
    pub fn read_and_remove(&mut self, n: usize, target: &mut [T]) {
        if n == 0 {
            return;
        }
        assert!(
            n <= self.capacity && n <= target.len(),
            "RingBuffer::read_and_remove length {n} out of range (capacity={}, target={})",
            self.capacity,
            target.len()
        );
        if self.start + n <= self.capacity {
            target[..n].copy_from_slice(&self.buffer[self.start..self.start + n]);
        } else {
            let head = self.capacity - self.start;
            target[..head].copy_from_slice(&self.buffer[self.start..self.start + head]);
            target[head..n].copy_from_slice(&self.buffer[0..n - head]);
        }

        self.start = (self.start + n) % self.capacity;
    }

    pub fn set_write_index(&mut self, write_index: usize) {
        self.write_index = write_index;
    }

    /// `RingBuffer::removeBeginning`
    pub fn remove_beginning(&mut self, n: usize) {
        if self.capacity == 0 {
            return;
        }
        self.start = (self.start + n) % self.capacity;
    }

    pub fn set_start_index(&mut self, start_index: usize) {
        self.start = start_index;
    }

    pub fn size(&self) -> usize {
        if self.write_index < self.start {
            self.write_index + (self.capacity - self.start)
        } else {
            self.write_index - self.start
        }
    }

    pub fn write_index(&self) -> usize {
        self.write_index
    }

    pub fn start(&self) -> usize {
        self.start
    }
}

impl<T: Copy + Default> Default for RingBuffer<T> {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// filter.h / low_pass_filter.h
// ---------------------------------------------------------------------------

/// `LowPassFilter`
#[derive(Clone, Debug)]
pub struct LowPassFilter {
    pub dt: f32,
    y: f32,
    rc: f32,
}

impl LowPassFilter {
    pub fn new() -> Self {
        Self {
            y: 0.0,
            rc: 0.0,
            dt: 1.0 / 44100.0,
        }
    }

    /// `LowPassFilter::fast_f`
    pub fn fast_f(&mut self, sample: f32) -> f32 {
        let denom = self.rc + self.dt;
        let alpha = if denom == 0.0 { 0.0 } else { self.dt / denom };
        self.y = alpha * sample + (1.0 - alpha) * self.y;

        self.y
    }

    /// `LowPassFilter::setCutoffFrequency`
    pub fn set_cutoff_frequency(&mut self, f: f32) {
        self.rc = 1.0 / (f * 2.0 * constants::pi() as f32);
    }
}

impl Default for LowPassFilter {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// butterworth_low_pass_filter.h
// ---------------------------------------------------------------------------

macro_rules! butterworth_filter {
    ($name:ident, $real:ty, $wide:ty) => {
        /// `ButterworthLowPassFilter<T_Real>` (4th order, two biquads in one
        /// direct-form-I stage, exactly as the reference writes it).
        #[derive(Clone, Debug)]
        pub struct $name {
            y: RingBuffer<$real>,
            x: RingBuffer<$real>,
            a: [$real; 5],
            f_4: $real,
        }

        impl $name {
            pub fn new() -> Self {
                let mut y = RingBuffer::new();
                y.initialize(4);

                let mut x = RingBuffer::new();
                x.initialize(4);

                for _ in 0..4 {
                    y.write(0.0);
                    x.write(0.0);
                }

                Self {
                    y,
                    x,
                    a: [0.0; 5],
                    f_4: 0.0,
                }
            }

            /// `ButterworthLowPassFilter::fast_f`
            /// The five denominator coefficients and `f_4` (exposed for the
            /// filter-level parity harness).
            pub fn coefficients(&self) -> ([$real; 5], $real) {
                (self.a, self.f_4)
            }

            pub fn fast_f(&mut self, sample: $real) -> $real {
                let y_prev = [
                    self.y.read(3),
                    self.y.read(2),
                    self.y.read(1),
                    self.y.read(0),
                ];
                let x_prev = [
                    self.x.read(3),
                    self.x.read(2),
                    self.x.read(1),
                    self.x.read(0),
                ];

                let n = self.f_4 / self.a[0]
                    * (sample + 4.0 * x_prev[0] + 6.0 * x_prev[1] + 4.0 * x_prev[2] + x_prev[3]);
                let d = -self.a[1] * y_prev[0]
                    - self.a[2] * y_prev[1]
                    - self.a[3] * y_prev[2]
                    - self.a[4] * y_prev[3];
                let y = n + d;

                self.x.remove_beginning(1);
                self.x.write(sample);

                self.y.remove_beginning(1);
                self.y.write(y);

                y
            }

            /// `ButterworthLowPassFilter::setCutoffFrequency`
            ///
            /// The reference mixes precisions here: `f`, `f_2`, `f_3`, `f_4` and
            /// `(m + n) * f` stay at the filter's own precision, while the `2.0`
            /// literals promote `(2.0 + n * m)` and the whole polynomial sum to
            /// `double`. Both are reproduced exactly; getting this wrong shifts
            /// every coefficient by ~1 ulp and the resulting noise floor by
            /// enough to change audio samples.
            pub fn set_cutoff_frequency(&mut self, f_c: $real, sample_rate: $real) {
                let f: $real = Maths::tan((constants::pi() as $real * f_c / sample_rate));
                let f_2: $real = f * f;
                let f_3: $real = f_2 * f;
                let f_4: $real = f_2 * f_2;

                let m: $real = (-2.0 as $wide
                    * Maths::cos((5.0 as $wide * constants::pi() as $wide / 8.0)))
                    as $real;
                let n: $real = (-2.0 as $wide
                    * Maths::cos((7.0 as $wide * constants::pi() as $wide / 8.0)))
                    as $real;

                let m_n_sum: $real = m + n;
                // `m * n` is a float multiply in the reference; only the `2.0 +`
                // promotes to double.
                let m_n: $real = m * n;
                let two_plus_mn: $wide = 2.0 as $wide + (m_n as $wide);

                let a0: $wide = 1.0 as $wide
                    + ((m_n_sum * f) as $wide)
                    + (two_plus_mn * (f_2 as $wide))
                    + ((m_n_sum * f_3) as $wide)
                    + (f_4 as $wide);
                self.a[0] = a0 as $real;

                let a1: $wide = (-4.0 as $wide - 2.0 as $wide * ((n + m) as $wide) * (f as $wide)
                    + 2.0 as $wide * ((m + n) as $wide) * (f_3 as $wide)
                    + 4.0 as $wide * (f_4 as $wide))
                    / (self.a[0] as $wide);
                self.a[1] = a1 as $real;

                let a2: $wide = (6.0 as $wide - 2.0 as $wide * two_plus_mn * (f_2 as $wide)
                    + 6.0 as $wide * (f_4 as $wide))
                    / (self.a[0] as $wide);
                self.a[2] = a2 as $real;

                let a3: $wide = (-4.0 as $wide + 2.0 as $wide * ((m + n) as $wide) * (f as $wide)
                    - 2.0 as $wide * ((m + n) as $wide) * (f_3 as $wide)
                    + 4.0 as $wide * (f_4 as $wide))
                    / (self.a[0] as $wide);
                self.a[3] = a3 as $real;

                let a4: $wide = (1.0 as $wide - ((n + m) * f) as $wide
                    + two_plus_mn * (f_2 as $wide)
                    - ((m + n) * f_3) as $wide
                    + (f_4 as $wide))
                    / (self.a[0] as $wide);
                self.a[4] = a4 as $real;

                self.f_4 = f_4;
            }
        }

        impl Default for $name {
            fn default() -> Self {
                Self::new()
            }
        }
    };
}

butterworth_filter!(ButterworthLowPassFilterF32, f32, f64);
butterworth_filter!(ButterworthLowPassFilterF64, f64, f64);

// ---------------------------------------------------------------------------
// derivative_filter.h
// ---------------------------------------------------------------------------

/// `DerivativeFilter`
#[derive(Clone, Debug, Default)]
pub struct DerivativeFilter {
    pub dt: f32,
    previous: f32,
}

impl DerivativeFilter {
    pub fn new() -> Self {
        Self {
            previous: 0.0,
            dt: 0.0,
        }
    }

    pub fn f(&mut self, sample: f32) -> f32 {
        let temp = self.previous;
        self.previous = sample;

        if self.dt == 0.0 {
            0.0
        } else {
            (sample - temp) / self.dt
        }
    }
}

// ---------------------------------------------------------------------------
// delay_filter.h
// ---------------------------------------------------------------------------

/// `DelayFilter` (used on the exhaust flow signal before it reaches the
/// synthesizer, so the pipe length shows up as a delay).
#[derive(Clone, Debug, Default)]
pub struct DelayFilter {
    latency_samples: i32,
    history: RingBuffer<f64>,
}

impl DelayFilter {
    pub fn new() -> Self {
        Self {
            latency_samples: 0,
            history: RingBuffer::new(),
        }
    }

    /// `DelayFilter::initialize`
    pub fn initialize(&mut self, delay: f64, audio_frequency: f64) {
        let samples = if delay.is_finite() && audio_frequency.is_finite() {
            (delay * audio_frequency)
                .round()
                .clamp(0.0, (i32::MAX - 32) as f64) as i32
        } else {
            0
        };
        let capacity = samples as usize + 32;

        self.history.initialize(capacity);
        self.latency_samples = samples;
    }

    /// `DelayFilter::fast_f`
    pub fn fast_f(&mut self, sample: f64) -> f64 {
        self.history.write(sample);

        if self.history.size() <= self.latency_samples as usize {
            0.0
        } else {
            let mut v = [0.0];
            self.history.read_and_remove(1, &mut v);
            v[0]
        }
    }
}

// ---------------------------------------------------------------------------
// convolution_filter.h
// ---------------------------------------------------------------------------

/// `ConvolutionFilter`
///
/// The shift register is stored **twice**, back to back. A sample is written at
/// `offset` and again at `offset + count`, so the `count` samples the next output
/// is built from are one contiguous run — `register[offset..offset + count]` — and
/// neither the tap loop nor the offset arithmetic has to know where the register
/// wraps: reading past the wrap is reading the second copy.
///
/// That is the whole of step 3's change here. Every tap `i` still contributes
/// `h[i] * x[s-i]`, still added ascending, so all four entry points stay
/// bit-identical to the versions that split their loops at the wrap
/// (`paired_convolution_*` and `paired_two_samples_*` assert it, down to `-0.0`),
/// and the pass over the register becomes a `zip` of two slices whose lengths the
/// bounds checker can see agree — no `%` in the index, no second loop, no check
/// inside it.
#[derive(Clone, Debug, Default)]
pub struct ConvolutionFilter {
    shift_register: Vec<f32>,
    shift_offset: usize,
    impulse_response: Vec<f32>,
    sample_count: usize,
}

/// The register position one sample older than `offset`, wrapped.
#[inline]
fn older(offset: usize, count: usize) -> usize {
    if offset == 0 {
        count - 1
    } else {
        offset - 1
    }
}

/// `h[i] * w[i]`, summed ascending: one chain, in `f`'s own order.
#[inline]
fn taps(response: &[f32], window: &[f32]) -> f32 {
    let mut sum = 0.0f32;

    for (h, w) in response.iter().zip(window) {
        sum += h * w;
    }

    sum
}

/// The head of every lane: lane `j`'s first `j + 1` taps, in `f`'s order.
#[inline]
fn multi_heads<const LANES: usize>(
    response: &[f32],
    samples: &[f32; LANES],
    out: &mut [f32; LANES],
) {
    for j in 0..LANES {
        let mut acc = 0.0f32;

        for k in 0..=j {
            acc += response[k] * samples[j - k];
        }

        out[j] = acc;
    }
}

/// The taps the shortest lane runs out of first, added after the main loop.
#[inline]
fn multi_tails<const LANES: usize>(
    response: &[f32],
    window: &[f32],
    out: &mut [f32; LANES],
    main: usize,
) {
    for j in 0..LANES - 1 {
        for m in main..(window.len() - j - 1) {
            out[j] += response[j + 1 + m] * window[m];
        }
    }
}

impl ConvolutionFilter {
    pub fn new() -> Self {
        Self::default()
    }

    /// `ConvolutionFilter::initialize`
    pub fn initialize(&mut self, samples: usize) {
        self.sample_count = samples;
        self.shift_offset = 0;
        // Two copies, so the window never wraps (see the struct's comment).
        self.shift_register = vec![0.0; 2 * samples];
        self.impulse_response = vec![0.0; samples];
    }

    /// `ConvolutionFilter::getImpulseResponse`
    pub fn impulse_response_mut(&mut self) -> &mut [f32] {
        &mut self.impulse_response
    }

    pub fn sample_count(&self) -> usize {
        self.sample_count
    }

    /// `ConvolutionFilter::f`
    pub fn f(&mut self, sample: f32) -> f32 {
        let count = self.sample_count;
        if count == 0 {
            return 0.0;
        }
        let offset = self.shift_offset;

        self.shift_register[offset] = sample;
        self.shift_register[offset + count] = sample;

        let result = taps(
            &self.impulse_response,
            &self.shift_register[offset..offset + count],
        );

        self.shift_offset = older(offset, count);

        result
    }

    /// Two consecutive samples of *this* filter in one pass.
    ///
    /// `f` is one dependent add per tap, so a 5 636-tap response costs 5 636 add
    /// latencies per sample, and a mono engine never reaches `f_pair` (which
    /// needs a second filter). Two consecutive output samples of the same filter
    /// are two independent chains:
    ///
    /// ```text
    /// out(s)   = sum h[i]   * x[s-i]              i = 0 .. n-1
    /// out(s+1) = h[0] * y + sum h[i+1] * x[s-i]   i = 0 .. n-2
    /// ```
    ///
    /// because `w[i]` holds `x[s-i]` and `y` is `x[s+1]`. Every term is the same
    /// product the single-sample path would form, added in the same order --
    /// `out(s+1)`'s leading `h[0]*y` is its first term, exactly as `f` would add
    /// it. Nothing is reassociated, so both results are bit-identical to two `f`
    /// calls; `paired_convolution_in_one_filter_is_bit_identical` proves it, down
    /// to `-0.0`.
    ///
    /// Measured at 1.99x `f` on a 5 636-tap response before the register was
    /// linearised (three samples per pass buys another 4%, and two chains already
    /// saturate the machine's add throughput: `docs/performance-options.md` §2).
    pub fn f_two(&mut self, x: f32, y: f32) -> (f32, f32) {
        let count = self.sample_count;
        let offset = self.shift_offset;

        // Nothing to interleave: fall back to the one-sample path. `offset == 0`
        // used to be the second case here, because `y` had to go just before the
        // ring's start; the doubled register makes that position ordinary.
        if count < 2 {
            return (self.f(x), self.f(y));
        }

        self.shift_register[offset] = x;
        self.shift_register[offset + count] = x;

        let response = &self.impulse_response;
        let window = &self.shift_register[offset..offset + count];

        let first = taps(response, window);

        let mut second = response[0] * y;
        for (h, w) in response[1..].iter().zip(window) {
            second += h * w;
        }

        let newest = older(offset, count);
        self.shift_register[newest] = y;
        self.shift_register[newest + count] = y;
        self.shift_offset = older(newest, count);

        (first, second)
    }

    /// Two `f()` calls in one pass, for the two channels of the synthesizer.
    ///
    /// `f` is a chain of `sample_count` dependent multiply-adds: nothing in it
    /// can start until the previous add has finished, so it costs about four
    /// cycles a tap however fast the machine is. At the 10 000 taps the engine
    /// simulator's impulse responses are clipped to, that is the entire cost of
    /// rendering a frame -- 44 100 samples a second, two channels, 20 000
    /// serial adds each. Two *independent* chains interleaved in one loop fill
    /// the pipeline instead of waiting on it.
    ///
    /// This is not a shortcut that trades accuracy for speed: each filter keeps
    /// its own shift register, its own offset and its own order of summation, so
    /// the pair of results is bit-identical to calling `f` twice. Reordering the
    /// additions -- a wider accumulator, a partitioned FFT, four partial sums --
    /// would not be.
    pub fn f_pair(a: &mut Self, x: f32, b: &mut Self, y: f32) -> (f32, f32) {
        let (count_a, offset_a) = (a.sample_count, a.shift_offset);
        let (count_b, offset_b) = (b.sample_count, b.shift_offset);
        if count_a == 0 || count_b == 0 {
            return (a.f(x), b.f(y));
        }

        a.shift_register[offset_a] = x;
        a.shift_register[offset_a + count_a] = x;
        b.shift_register[offset_b] = y;
        b.shift_register[offset_b + count_b] = y;

        let response_a = &a.impulse_response;
        let window_a = &a.shift_register[offset_a..offset_a + count_a];
        let response_b = &b.impulse_response;
        let window_b = &b.shift_register[offset_b..offset_b + count_b];

        let mut result_a = 0.0f32;
        let mut result_b = 0.0f32;

        if count_a == count_b {
            // The usual case: both channels were initialised together, so both
            // windows are the same length and the two chains share one loop. They
            // still accumulate independently, each in its own order.
            for ((h_a, w_a), (h_b, w_b)) in response_a
                .iter()
                .zip(window_a)
                .zip(response_b.iter().zip(window_b))
            {
                result_a += h_a * w_a;
                result_b += h_b * w_b;
            }
        } else {
            // Different lengths: the same two chains, each to its own end. The
            // order inside each chain is unchanged, so the results are unchanged;
            // only the interleaving is lost.
            result_a = taps(response_a, window_a);
            result_b = taps(response_b, window_b);
        }

        a.shift_offset = older(offset_a, count_a);
        b.shift_offset = older(offset_b, count_b);

        (result_a, result_b)
    }

    /// Two consecutive samples of *each* channel in one pass: four independent
    /// chains where [`Self::f_pair`] has two.
    ///
    /// `f_pair` interleaves the two channels, which fills the pipeline for one
    /// sample. Rendering two samples at once fills it again: `out(s)` and
    /// `out(s+1)` are two more independent chains, so the loop keeps four
    /// multiply-adds in flight instead of two. Measured at 1.66x `f_pair` on the
    /// 5 636-tap response and 1.72x at 10 000 taps, on a machine where one chain
    /// runs at 0.83 G mac/s and four at 3.30 (`docs/performance-options.md` §7.2).
    ///
    /// Exactness is [`Self::f_two`]'s argument applied to two filters: sample
    /// `s+1`'s term at tap `i+1` reuses the register value sample `s` loads at
    /// tap `i`, and each of the four accumulators adds its own terms in `f`'s
    /// order -- the leading `h[0] * y` first, then ascending taps. Nothing is
    /// reassociated, so the result is bit-identical to two `f_pair` calls, which
    /// is what `paired_two_samples_of_two_channels_are_bit_identical` asserts.
    ///
    /// Returns `(a[s], a[s+1], b[s], b[s+1])`.
    pub fn f_pair_two(
        a: &mut Self,
        x_a: f32,
        y_a: f32,
        b: &mut Self,
        x_b: f32,
        y_b: f32,
    ) -> (f32, f32, f32, f32) {
        let (count_a, offset_a) = (a.sample_count, a.shift_offset);
        let (count_b, offset_b) = (b.sample_count, b.shift_offset);

        // The interleaved loop reads one register position for both channels, so
        // it needs them to agree. They always do in the synthesizer (both filters
        // are initialised together), and when they do not, two `f_pair` calls are
        // exactly what `render_audio` would have done anyway.
        if count_a != count_b || offset_a != offset_b || count_a < 2 {
            let (p, q) = Self::f_pair(a, x_a, b, x_b);
            let (r, s) = Self::f_pair(a, y_a, b, y_b);
            return (p, r, q, s);
        }

        let count = count_a;
        let offset = offset_a;

        a.shift_register[offset] = x_a;
        a.shift_register[offset + count] = x_a;
        b.shift_register[offset] = x_b;
        b.shift_register[offset + count] = x_b;

        let response_a = &a.impulse_response;
        let window_a = &a.shift_register[offset..offset + count];
        let response_b = &b.impulse_response;
        let window_b = &b.shift_register[offset..offset + count];

        // `a[s+1]` and `b[s+1]` take `y` as their newest sample, which is why
        // their chains start with `h[0] * y` and then walk one tap behind.
        let mut a_0 = 0.0f32;
        let mut a_1 = response_a[0] * y_a;
        let mut b_0 = 0.0f32;
        let mut b_1 = response_b[0] * y_b;

        // `i = 0 .. count - 2`: four chains, two taps of each response per step.
        // `response[1..]` is one shorter than `response`, so the zip stops exactly
        // where the second sample's chain has to stop.
        let chains_a = response_a.iter().zip(response_a[1..].iter());
        let chains_b = response_b.iter().zip(response_b[1..].iter());

        for (((h_0, h_1), (k_0, k_1)), (w_a, w_b)) in
            chains_a.zip(chains_b).zip(window_a.iter().zip(window_b))
        {
            a_0 += h_0 * w_a;
            a_1 += h_1 * w_a;
            b_0 += k_0 * w_b;
            b_1 += k_1 * w_b;
        }

        a_0 += response_a[count - 1] * window_a[count - 1];
        b_0 += response_b[count - 1] * window_b[count - 1];

        let newest = older(offset, count);
        a.shift_register[newest] = y_a;
        a.shift_register[newest + count] = y_a;
        b.shift_register[newest] = y_b;
        b.shift_register[newest + count] = y_b;

        a.shift_offset = older(newest, count);
        b.shift_offset = older(newest, count);

        (a_0, a_1, b_0, b_1)
    }

    /// `LANES` consecutive output samples of this filter, one per lane.
    ///
    /// `samples[j]` is the `j`-th newest input, so the returned `[j]` is the
    /// output for that sample -- the same value `j + 1` successive `f` calls
    /// would return. Lane `j` sums its own taps in `f`'s order:
    ///
    /// ```text
    /// out(s+j) = h[0]*x[j] + h[1]*x[j-1] + ... + h[j]*x[0]      the head
    ///          + h[j+1]*w[0] + h[j+2]*w[1] + ...               ascending taps
    /// ```
    ///
    /// where `w[m]` is the `m`-th sample before the batch: the register read from
    /// `shift_offset + 1`, the position `f` would have left the newest sample in.
    /// That is the whole of the
    /// step 4 argument: the lanes are *different sums*, not a reassociated one,
    /// so each lane can be computed in any width the machine likes -- the order
    /// inside a lane never changes. That is exactly the distinction that rules out
    /// FMA (which would round a product-and-add once instead of twice) and rules
    /// out partial sums (which would change one lane's own order), and it is why
    /// this can be vectorised at all.
    ///
    /// The tails are the `LANES - 1` taps that the shortest lane does not have;
    /// they are added after the loop, still ascending, still per lane.
    pub fn f_multi<const LANES: usize>(&mut self, samples: &[f32; LANES]) -> [f32; LANES] {
        let count = self.sample_count;

        // Too short to interleave, or nothing to interleave with: one sample at a
        // time is the same answer.
        if count < LANES {
            let mut out = [0.0f32; LANES];
            for (j, &x) in samples.iter().enumerate() {
                out[j] = self.f(x);
            }
            return out;
        }

        let offset = self.shift_offset;
        let response = &self.impulse_response;
        // `shift_offset` is the slot the next sample will be written to, so the
        // newest sample already in the register is one position newer: that is
        // where `f` would have put it, and where this batch's history starts.
        let window = &self.shift_register[offset + 1..offset + 1 + count];

        let mut out = [0.0f32; LANES];
        multi_heads(response, samples, &mut out);

        let main = count - LANES;
        for m in 0..main {
            let v = window[m];
            for (j, acc) in out.iter_mut().enumerate() {
                *acc += response[j + 1 + m] * v;
            }
        }

        multi_tails(response, window, &mut out, main);

        self.push_multi(samples);

        out
    }

    /// Eight consecutive samples, through AVX2 when the machine has it.
    ///
    /// The vector path computes the same heads, the same `LANES` chains in the
    /// same order and the same tails as [`Self::f_multi`]; the only difference is
    /// that eight `+=` in one step become one `vaddps`. No FMA: the multiply and
    /// the add stay two roundings, which is what keeps the result bit-identical
    /// to the scalar path (and `multi_lane_kernels_are_bit_identical` checks it).
    pub fn f_multi8(&mut self, samples: [f32; 8]) -> [f32; 8] {
        #[cfg(target_arch = "x86_64")]
        {
            if self.sample_count >= 8 && std::is_x86_feature_detected!("avx2") {
                // SAFETY: the feature was just detected.
                return unsafe { self.f_multi8_avx2(&samples) };
            }
        }

        self.f_multi(&samples)
    }

    #[cfg(target_arch = "x86_64")]
    #[target_feature(enable = "avx2")]
    unsafe fn f_multi8_avx2(&mut self, samples: &[f32; 8]) -> [f32; 8] {
        use std::arch::x86_64::*;

        let count = self.sample_count;
        let offset = self.shift_offset;
        let response = &self.impulse_response;
        // See `f_multi`: one position newer than the write offset.
        let window = &self.shift_register[offset + 1..offset + 1 + count];

        let mut heads = [0.0f32; 8];
        multi_heads(response, samples, &mut heads);

        let mut acc = _mm256_loadu_ps(heads.as_ptr());
        let main = count - 8;

        for m in 0..main {
            let v = _mm256_set1_ps(*window.get_unchecked(m));
            let h = _mm256_loadu_ps(response.as_ptr().add(1 + m));
            acc = _mm256_add_ps(acc, _mm256_mul_ps(h, v));
        }

        let mut out = [0.0f32; 8];
        _mm256_storeu_ps(out.as_mut_ptr(), acc);

        multi_tails(response, window, &mut out, main);

        self.push_multi(samples);

        out
    }

    /// Writes `samples` into the register and steps the offset, exactly as
    /// `LANES` successive `f` calls would.
    ///
    /// `f` writes at `shift_offset` and *then* steps to `older(shift_offset)`, so
    /// after a sample the newest one sits at `shift_offset + 1`. Writing first
    /// here as well is what makes a batch leave the register in the same state a
    /// run of single samples would: the offset is a write position, not the
    /// position of the newest sample, and `f_multi`'s history window starts at
    /// `shift_offset + 1` for that reason.
    fn push_multi<const LANES: usize>(&mut self, samples: &[f32; LANES]) {
        let count = self.sample_count;
        let mut position = self.shift_offset;

        for &x in samples {
            self.shift_register[position] = x;
            self.shift_register[position + count] = x;
            position = older(position, count);
        }

        self.shift_offset = position;
    }
}

// ---------------------------------------------------------------------------
// leveling_filter.h
// ---------------------------------------------------------------------------

/// `LevelingFilter`
#[derive(Clone, Debug)]
pub struct LevelingFilter {
    peak: f32,
    attenuation: f32,

    pub max_level: f32,
    pub min_level: f32,
    pub target: f32,
}

impl LevelingFilter {
    pub fn new() -> Self {
        Self {
            peak: 30000.0,
            attenuation: 1.0,
            target: 30000.0,
            min_level: 0.0,
            max_level: 1.0,
        }
    }

    pub fn attenuation(&self) -> f32 {
        self.attenuation
    }

    /// `LevelingFilter::f`
    pub fn f(&mut self, sample: f32) -> f32 {
        self.peak = 0.999f32 * self.peak;
        if sample.abs() > self.peak {
            self.peak = sample.abs();
        }

        if self.peak == 0.0 {
            return 0.0;
        }

        let raw_attenuation = self.target / self.peak;

        let mut attenuation = raw_attenuation;
        if attenuation < self.min_level {
            attenuation = self.min_level;
        } else if attenuation > self.max_level {
            attenuation = self.max_level;
        }

        // `m_attenuation = 0.9 * m_attenuation + 0.1 * attenuation` in C++
        // promotes both operands to double before narrowing back to float.
        self.attenuation = (0.9f64 * self.attenuation as f64 + 0.1f64 * attenuation as f64) as f32;

        sample * self.attenuation
    }
}

impl Default for LevelingFilter {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// libstdc++ <random> compatibility (jitter filter dither noise)
// ---------------------------------------------------------------------------

/// libstdc++'s `std::default_random_engine` is `std::minstd_rand0`
/// (`linear_congruential_engine<uint_fast32_t, 16807, 0, 2147483647>`).
#[derive(Clone, Debug)]
pub struct MinStdRand0 {
    state: u32,
}

impl MinStdRand0 {
    /// Default-constructed `std::default_random_engine` (seed 1).
    pub fn new() -> Self {
        Self { state: 1 }
    }

    pub fn next_u32(&mut self) -> u32 {
        self.state = ((16807u64 * self.state as u64) % 2147483647) as u32;
        self.state
    }

    /// `std::uniform_real_distribution<float>(0.0f, b)(engine)` as implemented
    /// by libstdc++: `generate_canonical<float, 24>` through `_Adaptor`, with
    /// `__m = 1` because the engine supplies 31 bits per draw.
    pub fn uniform_real_0_b(&mut self, b: f32) -> f32 {
        let u = self.next_u32();
        // generate_canonical<float, 24>: sum = float(u - min) * 1; tmp = 1 * r
        // with r = max - min + 1 = 2^31 in float (~2147483648.0f).
        let r: f32 = 2147483648.0;
        let mut ret = (u - 1) as f32 / r;
        if ret == 0.0 {
            ret = f32::MIN_POSITIVE;
        }

        ret * b + 0.0
    }
}

impl Default for MinStdRand0 {
    fn default() -> Self {
        Self::new()
    }
}

// ---------------------------------------------------------------------------
// jitter_filter.h
// ---------------------------------------------------------------------------

fn clamp_f32(v: f32, min: f32, max: f32) -> f32 {
    if v < min {
        min
    } else if v > max {
        max
    } else {
        v
    }
}

/// `JitterFilter` — resamples the input with a small, noise-driven time offset,
/// which is what gives the synth its "air".
#[derive(Clone, Debug)]
pub struct JitterFilter {
    noise_filter: ButterworthLowPassFilterF32,
    jitter_scale: f32,
    max_jitter: i32,
    offset: i32,
    history: Vec<f32>,
    generator: MinStdRand0,
}

impl JitterFilter {
    pub fn new() -> Self {
        Self {
            noise_filter: ButterworthLowPassFilterF32::new(),
            jitter_scale: 0.0,
            max_jitter: 0,
            offset: 0,
            history: Vec::new(),
            generator: MinStdRand0::new(),
        }
    }

    /// `JitterFilter::initialize`
    pub fn initialize(&mut self, max_jitter: i32, cutoff_frequency: f32, audio_frequency: f32) {
        let max_jitter = max_jitter.max(1);
        self.max_jitter = max_jitter;
        self.history = vec![0.0; max_jitter as usize];
        self.offset = 0;
        self.noise_filter
            .set_cutoff_frequency(cutoff_frequency, audio_frequency);
    }

    /// `JitterFilter::fast_f`
    pub fn fast_f(&mut self, sample: f32, jitter_scale: f32) -> f32 {
        if self.max_jitter <= 0 || self.history.is_empty() {
            return sample;
        }
        self.history[self.offset as usize] = sample;
        self.offset += 1;

        if self.offset >= self.max_jitter {
            self.offset = 0;
        }

        let dist = self
            .generator
            .uniform_real_0_b((self.max_jitter - 1) as f32);
        let raw_s = self
            .noise_filter
            .fast_f(dist * self.jitter_scale * jitter_scale);
        let s = if raw_s.is_finite() { raw_s } else { 0.0 };
        let s_i_0 = clamp_f32(s.floor(), 0.0, (self.max_jitter - 1) as f32);
        let s_i_1 = clamp_f32(s.ceil(), 0.0, (self.max_jitter - 1) as f32);

        let s_frac = s - s_i_0;

        let i_0 = s_i_0 as i32 + self.offset;
        let i_1 = s_i_1 as i32 + self.offset;

        let v0 = self.history[if i_0 >= self.max_jitter {
            (i_0 - self.max_jitter) as usize
        } else {
            i_0 as usize
        }];
        let v1 = self.history[if i_1 >= self.max_jitter {
            (i_1 - self.max_jitter) as usize
        } else {
            i_1 as usize
        }];

        v1 * s_frac + v0 * (1.0 - s_frac)
    }

    pub fn set_jitter_scale(&mut self, jitter_scale: f32) {
        self.jitter_scale = jitter_scale;
    }

    pub fn jitter_scale(&self) -> f32 {
        self.jitter_scale
    }
}

impl Default for JitterFilter {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minstd_rand0_matches_reference_sequence() {
        // minstd_rand0 seeded with 1: x = 16807 * x mod (2^31 - 1).
        let mut rng = MinStdRand0::new();
        assert_eq!(rng.next_u32(), 16807);
        assert_eq!(rng.next_u32(), 282475249);
        assert_eq!(rng.next_u32(), 1622650073);
    }

    /// The reference computes `(2.0 + m * n) * f_2` with `m * n` as a *float*
    /// multiply and only the `2.0 +` promoted to double. Doing the product in
    /// double shifts every coefficient by an ulp, which is enough to change the
    /// noise floor and break bit-exact audio. These are the reference's bits.
    ///
    /// `black_box` keeps the cutoff runtime-valued: when LLVM can see a constant
    /// cutoff it folds `tan` at compile time, and its folded `tanf` differs from
    /// the `tanf` the reference calls at run time by an ulp.
    #[test]
    fn butterworth_coefficients_match_the_reference() {
        let cases: [(f32, [u32; 5]); 2] = [
            (
                1900.0,
                [0x3fb68b85, 0xc052cae7, 0x4083d5a2, 0xc01418c6, 0x3efbbd1f],
            ),
            (
                10000.0,
                [0x4100b277, 0xbeb9f0a1, 0x3f071a3e, 0xbd9fc740, 0x3ca5d159],
            ),
        ];

        for (cutoff, expected) in cases {
            let mut filter = ButterworthLowPassFilterF32::new();
            filter
                .set_cutoff_frequency(std::hint::black_box(cutoff), std::hint::black_box(44100.0));
            let (coefficients, _f_4) = filter.coefficients();

            for (i, (actual, expected)) in coefficients.iter().zip(expected).enumerate() {
                assert_eq!(
                    actual.to_bits(),
                    expected,
                    "a[{i}] at {cutoff} Hz: {actual:?} != {:?}",
                    f32::from_bits(expected)
                );
            }
        }
    }

    #[test]
    fn butterworth_attenuates_high_frequencies() {
        let mut low = ButterworthLowPassFilterF32::new();
        low.set_cutoff_frequency(2000.0, 44100.0);
        let mut low_sum = 0.0f32;

        let mut high = ButterworthLowPassFilterF32::new();
        high.set_cutoff_frequency(2000.0, 44100.0);
        let mut high_sum = 0.0f32;

        for i in 0..44100 {
            let t = i as f32 / 44100.0;
            let slow = Maths::sin(2.0 * std::f32::consts::PI * 50.0 * t);
            let fast = Maths::sin(2.0 * std::f32::consts::PI * 10000.0 * t);
            low_sum += low.fast_f(slow).abs();
            high_sum += high.fast_f(fast).abs();
        }

        assert!(low_sum > 100.0 * high_sum, "low={low_sum} high={high_sum}");
    }

    /// Characterisation: the reference's direct-form float IIR is numerically
    /// unstable when the cutoff is a very small fraction of the sample rate
    /// (it drifts past `f32::MAX` after ~30 000 samples at 100 Hz). The
    /// synthesizer only uses 1900 Hz / 2000 Hz / 0.45 * fs, all of which are
    /// well behaved, so this is recorded rather than "fixed" — changing the
    /// topology would change the sound.
    #[test]
    fn butterworth_diverges_at_pathological_cutoffs() {
        let mut filter = ButterworthLowPassFilterF32::new();
        filter.set_cutoff_frequency(100.0, 44100.0);

        let mut diverged = false;
        for i in 0..44100 {
            let t = i as f32 / 44100.0;
            let y = filter.fast_f(Maths::sin(2.0 * std::f32::consts::PI * 50.0 * t));
            if !y.is_finite() {
                diverged = true;
                break;
            }
        }

        assert!(diverged);
    }

    #[test]
    fn delay_filter_holds_zeros_for_the_latency() {
        let mut delay = DelayFilter::new();
        delay.initialize(0.01, 10000.0); // 100 samples
        for i in 0..100 {
            assert_eq!(delay.fast_f(i as f64), 0.0);
        }
        // The history is full now, so the oldest samples come back out.
        assert_eq!(delay.fast_f(100.0), 0.0);
        assert_eq!(delay.fast_f(101.0), 1.0);
        assert_eq!(delay.fast_f(102.0), 2.0);
    }

    #[test]
    fn convolution_with_unit_impulse_passes_the_signal_through() {
        let mut conv = ConvolutionFilter::new();
        conv.initialize(4);
        conv.impulse_response_mut()[0] = 1.0;

        for i in 0..10 {
            let x = i as f32;
            assert!((conv.f(x) - x).abs() < 1e-6);
        }
    }

    /// `f_pair` has to be two `f`s, bit for bit -- not approximately: the audio
    /// gate compares samples, and a single ulp here is a different waveform.
    #[test]
    fn paired_convolution_is_bit_identical_to_two_single_convolutions() {
        let mut seed = 0x2545f491_4f6cdd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f32
        };

        // Same length, same offset: the interleaved fast path.
        let mut single_a = ConvolutionFilter::new();
        let mut single_b = ConvolutionFilter::new();
        single_a.initialize(37);
        single_b.initialize(37);
        let mut pair_a = single_a.clone();
        let mut pair_b = single_b.clone();

        for i in 0..37 {
            let value = next() / 1e6;
            single_a.impulse_response_mut()[i] = value;
            pair_a.impulse_response_mut()[i] = value;
            let value = next() / 1e7;
            single_b.impulse_response_mut()[i] = value;
            pair_b.impulse_response_mut()[i] = value;
        }

        for _ in 0..500 {
            let x = next() / 1e5;
            let y = next() / 1e5;
            let expected_a = single_a.f(x);
            let expected_b = single_b.f(y);
            let (actual_a, actual_b) = ConvolutionFilter::f_pair(&mut pair_a, x, &mut pair_b, y);

            assert_eq!(actual_a.to_bits(), expected_a.to_bits());
            assert_eq!(actual_b.to_bits(), expected_b.to_bits());
        }

        // Different lengths and therefore different wrapping points: the general
        // path, which must agree just as exactly.
        let mut single_a = ConvolutionFilter::new();
        let mut single_b = ConvolutionFilter::new();
        single_a.initialize(29);
        single_b.initialize(41);
        let mut pair_a = single_a.clone();
        let mut pair_b = single_b.clone();

        for i in 0..41 {
            let value = next() / 1e6;
            if i < 29 {
                single_a.impulse_response_mut()[i] = value;
                pair_a.impulse_response_mut()[i] = value;
            }
            single_b.impulse_response_mut()[i] = value;
            pair_b.impulse_response_mut()[i] = value;
        }

        for _ in 0..500 {
            let x = next() / 1e5;
            let y = next() / 1e5;
            let expected_a = single_a.f(x);
            let expected_b = single_b.f(y);
            let (actual_a, actual_b) = ConvolutionFilter::f_pair(&mut pair_a, x, &mut pair_b, y);

            assert_eq!(actual_a.to_bits(), expected_a.to_bits());
            assert_eq!(actual_b.to_bits(), expected_b.to_bits());
        }
    }

    /// `f_two` has to be two `f`s of the same filter, bit for bit, at every wrap
    /// position -- including on a response the length of the real one.
    #[test]
    fn paired_convolution_in_one_filter_is_bit_identical() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f32
        };

        // Short responses first: every wrap phase of every length, so the two
        // boundaries in `f_two` are crossed many times.
        for n in 2..=40usize {
            let mut single = ConvolutionFilter::new();
            single.initialize(n);
            for i in 0..n {
                let value = next() / 1e6;
                single.impulse_response_mut()[i] = value;
            }
            let mut paired = single.clone();

            for _ in 0..(3 * n + 5) / 2 {
                let x = next() / 1e5;
                let y = next() / 1e5;

                let expected_x = single.f(x);
                let expected_y = single.f(y);
                let (actual_x, actual_y) = paired.f_two(x, y);

                assert_eq!(
                    actual_x.to_bits(),
                    expected_x.to_bits(),
                    "n = {n}, first sample"
                );
                assert_eq!(
                    actual_y.to_bits(),
                    expected_y.to_bits(),
                    "n = {n}, second sample"
                );
            }
        }

        // Then the response `assets/main.mr` installs, over more than three wrap
        // periods, which is the case the audio path actually runs.
        let n = 5636;
        let mut single = ConvolutionFilter::new();
        single.initialize(n);
        for i in 0..n {
            single.impulse_response_mut()[i] = ((i % 97) as f32 - 48.0) / 1000.0;
        }
        let mut paired = single.clone();

        for _ in 0..(2 * n) {
            let x = next() / 1e5;
            let y = next() / 1e5;

            let expected_x = single.f(x);
            let expected_y = single.f(y);
            let (actual_x, actual_y) = paired.f_two(x, y);

            assert_eq!(actual_x.to_bits(), expected_x.to_bits());
            assert_eq!(actual_y.to_bits(), expected_y.to_bits());
        }
    }

    /// Eight lanes have to be eight `f` calls, bit for bit, at every wrap
    /// position and through both kernels -- the scalar `f_multi` and the AVX2
    /// `f_multi8`, which is where a machine's one-rounding FMA would show up as a
    /// last-bit difference if the compiler ever fused the multiply and the add.
    #[test]
    fn multi_lane_kernels_are_bit_identical() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f32
        };

        // Lengths on both sides of 8 (the shorter ones take the fallback), every
        // wrap phase of the short ones, and the two sizes the engine actually
        // runs: `assets/main.mr`'s 5 636 and the 10 000-tap clip.
        for n in [1usize, 2, 7, 8, 9, 13, 16, 40, 5_636, 10_000] {
            let mut single = ConvolutionFilter::new();
            single.initialize(n);
            for i in 0..n {
                single.impulse_response_mut()[i] = (next() / 1e6) - 0.5;
            }

            let mut scalar = single.clone();
            let mut vector = single.clone();
            let rounds = if n > 40 { 3 } else { (2 * n + 7) / 8 + 2 };

            for _ in 0..rounds {
                let samples: [f32; 8] = std::array::from_fn(|_| next() / 1e5);

                let mut want = [0.0f32; 8];
                for (j, &x) in samples.iter().enumerate() {
                    want[j] = single.f(x);
                }

                let got_scalar = scalar.f_multi(&samples);
                let got_vector = vector.f_multi8(samples);

                for j in 0..8 {
                    assert_eq!(
                        got_scalar[j].to_bits(),
                        want[j].to_bits(),
                        "f_multi, n = {n}, lane {j}"
                    );
                    assert_eq!(
                        got_vector[j].to_bits(),
                        want[j].to_bits(),
                        "f_multi8, n = {n}, lane {j}"
                    );
                }
            }
        }
    }

    /// A batch and a lone sample have to leave the register in the same state.
    ///
    /// `f` writes at `shift_offset` and *then* steps to `older(shift_offset)`, so
    /// the offset names a write position and the newest sample sits one position
    /// newer. `f_multi` reads its history from `shift_offset + 1` for exactly
    /// that reason, and `push_multi` writes and then steps to match.
    ///
    /// No test that keeps one path to itself can see either half being wrong:
    /// `multi_lane_kernels_are_bit_identical` passes with the two conventions
    /// disagreeing, because each is exact on its own. The disagreement only
    /// shows where they meet, which is what the synthesizer does at the end of
    /// every block -- whole batches of eight, then the remainder a sample at a
    /// time (440 = 55 * 8, so one sample is left over). That is how the first
    /// version of this shipped: eight-wide output was right up to sample 439 and
    /// one to three LSB off from sample 440 on.
    #[test]
    fn batches_and_lone_samples_can_be_mixed() {
        let mut seed = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f32 / 1e5
        };

        for n in [1usize, 2, 8, 9, 16, 194, 5_636, 10_000] {
            let mut base = ConvolutionFilter::new();
            base.initialize(n);
            for i in 0..n {
                base.impulse_response_mut()[i] = (next() / 1e6) - 0.5;
            }

            let mut single = base.clone();
            let mut batched = base.clone();

            for round in 0..200 {
                // A lone sample first on even rounds, so both orders of the
                // transition are covered: single into batch and batch into single.
                if round % 2 == 0 {
                    let x = next();
                    assert_eq!(
                        batched.f(x).to_bits(),
                        single.f(x).to_bits(),
                        "n = {n}, round {round}: lone sample after a batch"
                    );
                }

                let batch: [f32; 8] = std::array::from_fn(|_| next());
                let mut want = [0.0f32; 8];
                for (j, &x) in batch.iter().enumerate() {
                    want[j] = single.f(x);
                }
                let got = batched.f_multi8(batch);
                for j in 0..8 {
                    assert_eq!(
                        got[j].to_bits(),
                        want[j].to_bits(),
                        "n = {n}, round {round}, lane {j}"
                    );
                }

                if round % 2 == 1 {
                    let x = next();
                    assert_eq!(
                        batched.f(x).to_bits(),
                        single.f(x).to_bits(),
                        "n = {n}, round {round}: lone sample after a batch"
                    );
                }
            }
        }
    }

    /// `f_pair_two` has to be two `f_pair`s, bit for bit, at every wrap position
    /// -- on short responses of every length, on the response the audio path
    /// actually runs, and through the fallback that unequal filters take.
    #[test]
    fn paired_two_samples_of_two_channels_are_bit_identical() {
        let mut seed = 0x2545_f491_4f6c_dd1du64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            (seed >> 11) as f32
        };

        // Every wrap phase of every short length: 2n + 3 steps walks the offset
        // through the whole cycle twice.
        for n in 2..=40usize {
            let mut a = ConvolutionFilter::new();
            let mut b = ConvolutionFilter::new();
            a.initialize(n);
            b.initialize(n);
            for i in 0..n {
                a.impulse_response_mut()[i] = next() / 1e6;
                b.impulse_response_mut()[i] = next() / 1e6;
            }
            let mut pair_a = a.clone();
            let mut pair_b = b.clone();

            for step in 0..(2 * n + 3) {
                let x_a = next() / 1e5;
                let y_a = next() / 1e5;
                let x_b = next() / 1e5;
                let y_b = next() / 1e5;

                let (want_a0, want_b0) = ConvolutionFilter::f_pair(&mut a, x_a, &mut b, x_b);
                let (want_a1, want_b1) = ConvolutionFilter::f_pair(&mut a, y_a, &mut b, y_b);

                let (a0, a1, b0, b1) =
                    ConvolutionFilter::f_pair_two(&mut pair_a, x_a, y_a, &mut pair_b, x_b, y_b);

                assert_eq!(
                    a0.to_bits(),
                    want_a0.to_bits(),
                    "n = {n}, step {step}: a[s]"
                );
                assert_eq!(
                    a1.to_bits(),
                    want_a1.to_bits(),
                    "n = {n}, step {step}: a[s+1]"
                );
                assert_eq!(
                    b0.to_bits(),
                    want_b0.to_bits(),
                    "n = {n}, step {step}: b[s]"
                );
                assert_eq!(
                    b1.to_bits(),
                    want_b1.to_bits(),
                    "n = {n}, step {step}: b[s+1]"
                );
            }
        }

        // The stereo assets' response: 10 000 taps, two wrap periods.
        let n = 10_000;
        let mut a = ConvolutionFilter::new();
        let mut b = ConvolutionFilter::new();
        a.initialize(n);
        b.initialize(n);
        for i in 0..n {
            a.impulse_response_mut()[i] = ((i % 97) as f32 - 48.0) / 1000.0;
            b.impulse_response_mut()[i] = ((i % 31) as f32 - 15.0) / 700.0;
        }
        let mut pair_a = a.clone();
        let mut pair_b = b.clone();

        for _ in 0..(2 * n) {
            let x_a = next() / 1e5;
            let y_a = next() / 1e5;
            let x_b = next() / 1e5;
            let y_b = next() / 1e5;

            let (want_a0, want_b0) = ConvolutionFilter::f_pair(&mut a, x_a, &mut b, x_b);
            let (want_a1, want_b1) = ConvolutionFilter::f_pair(&mut a, y_a, &mut b, y_b);

            let (a0, a1, b0, b1) =
                ConvolutionFilter::f_pair_two(&mut pair_a, x_a, y_a, &mut pair_b, x_b, y_b);

            assert_eq!(a0.to_bits(), want_a0.to_bits());
            assert_eq!(a1.to_bits(), want_a1.to_bits());
            assert_eq!(b0.to_bits(), want_b0.to_bits());
            assert_eq!(b1.to_bits(), want_b1.to_bits());
        }

        // Unequal lengths take the fallback, and must still be exactly two
        // `f_pair`s.
        let mut a = ConvolutionFilter::new();
        let mut b = ConvolutionFilter::new();
        a.initialize(29);
        b.initialize(41);
        for i in 0..41 {
            let value = next() / 1e6;
            if i < 29 {
                a.impulse_response_mut()[i] = value;
            }
            b.impulse_response_mut()[i] = value;
        }
        let mut pair_a = a.clone();
        let mut pair_b = b.clone();

        for _ in 0..500 {
            let x_a = next() / 1e5;
            let y_a = next() / 1e5;
            let x_b = next() / 1e5;
            let y_b = next() / 1e5;

            let (want_a0, want_b0) = ConvolutionFilter::f_pair(&mut a, x_a, &mut b, x_b);
            let (want_a1, want_b1) = ConvolutionFilter::f_pair(&mut a, y_a, &mut b, y_b);

            let (a0, a1, b0, b1) =
                ConvolutionFilter::f_pair_two(&mut pair_a, x_a, y_a, &mut pair_b, x_b, y_b);

            assert_eq!(a0.to_bits(), want_a0.to_bits());
            assert_eq!(a1.to_bits(), want_a1.to_bits());
            assert_eq!(b0.to_bits(), want_b0.to_bits());
            assert_eq!(b1.to_bits(), want_b1.to_bits());
        }
    }

    #[test]
    fn leveling_filter_targets_the_configured_peak() {
        let mut leveler = LevelingFilter::new();
        leveler.target = 1000.0;
        leveler.max_level = 10.0;
        leveler.min_level = 0.00001;

        for _ in 0..10_000 {
            leveler.f(100.0);
        }

        let out = leveler.f(100.0);
        assert!(out.abs() > 0.0);
        assert!(leveler.attenuation() <= 10.0);
    }

    #[test]
    fn zero_sample_count_convolution_returns_zero_without_underflow() {
        let mut a = ConvolutionFilter::new();
        let mut b = ConvolutionFilter::new();
        assert_eq!(a.f(1.0), 0.0);
        assert_eq!(a.f_two(1.0, 2.0), (0.0, 0.0));
        assert_eq!(ConvolutionFilter::f_pair(&mut a, 1.0, &mut b, 2.0), (0.0, 0.0));
        assert_eq!(
            ConvolutionFilter::f_pair_two(&mut a, 1.0, 2.0, &mut b, 3.0, 4.0),
            (0.0, 0.0, 0.0, 0.0)
        );
        assert_eq!(a.f_multi(&[1.0, 2.0]), [0.0, 0.0]);
        assert_eq!(a.f_multi8([1.0; 8]), [0.0; 8]);
    }

    #[test]
    fn uninitialized_or_degenerate_dsp_filters_do_not_panic_or_produce_nan() {
        let mut ring: RingBuffer<f32> = RingBuffer::new();
        assert_eq!(ring.read_block(0), Vec::<f32>::new());
        ring.read_into(0, &mut []);
        ring.read_and_remove(0, &mut []);
        ring.remove_beginning(5);
        ring.initialize(4);
        ring.write(1.0);
        ring.write(2.0);
        assert_eq!(ring.read_block(2), vec![1.0, 2.0]);

        let mut lpf = LowPassFilter {
            dt: 0.0,
            ..LowPassFilter::new()
        };
        assert_eq!(lpf.fast_f(5.0), 0.0);

        let mut deriv = DerivativeFilter::new();
        assert_eq!(deriv.f(3.0), 0.0);

        let mut delay = DelayFilter::new();
        delay.initialize(-0.5, 10000.0);
        assert_eq!(delay.fast_f(4.0), 4.0);
        delay.initialize(f64::NAN, 10000.0);
        assert_eq!(delay.fast_f(5.0), 5.0);

        let mut jitter = JitterFilter::new();
        assert_eq!(jitter.fast_f(2.5, 1.0), 2.5);
        jitter.initialize(0, 100.0, 44100.0);
        jitter.set_jitter_scale(1.0);
        let y = jitter.fast_f(3.0, 1.0);
        assert!(y.is_finite());
    }
}

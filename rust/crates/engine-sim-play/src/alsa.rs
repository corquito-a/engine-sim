//! The sound card: a small handwritten FFI boundary against libasound.
//!
//! **Physical playback is unverified.** Nothing in this repository's CI has
//! an audio device and the `PLAY` gate renders through the null sink, so the ALSA
//! path is the one part of the port whose behaviour is described rather than
//! demonstrated on hardware. Device-free unit tests exercise the FFI call
//! sequence with injected results; they are not a listening test. It builds (CI checks `--features alsa`), it declares exactly the
//! calls it makes, and it has had no listening test; treat the first playback as
//! its verification, not this comment.
//!
//! It is hand-written because of the port's own constraints: this tree cannot
//! fetch crates, so `cpal` is not an option, and adding a dependency to reach
//! two dozen C symbols would be the larger change. The function set is the
//! minimum for "16-bit mono at 44.1 kHz out of the default device":
//! `snd_pcm_open`, the hardware-parameter dance (`hw_params_any`,
//! `set_access`, `set_format`, `set_channels`, `set_rate`, `hw_params`),
//! `snd_pcm_writei` with `snd_pcm_recover` for `-EPIPE`, `snd_pcm_delay` for the
//! reported latency, and `snd_pcm_drain` + `snd_pcm_close` on the way out.
//!
//! The device name defaults to `default` and can be overridden with
//! `ENGINE_SIM_ALSA_DEVICE`, which is the difference between the two useful
//! names on a machine with PipeWire in front of the hardware.

#![allow(non_camel_case_types)]

#[cfg(not(target_os = "linux"))]
compile_error!(
    "the `alsa` feature is Linux's sound card; there is no WASAPI or CoreAudio \
     sink in this tree yet -- use --null-device or --pacing"
);

use std::ffi::{c_char, c_int, c_long, c_uint, c_ulong, c_void, CString};

use engine_sim_cli::AudioSink;

/// ALSA's opaque handle types. Only ever used behind a pointer, so an
/// incomplete `repr(C)` type is enough and `bindgen` is not needed.
#[repr(C)]
pub struct snd_pcm_t {
    _private: [u8; 0],
}

#[repr(C)]
pub struct snd_pcm_hw_params_t {
    _private: [u8; 0],
}

// `snd_pcm_stream_t`, `snd_pcm_access_t` and `snd_pcm_format_t` values, from
// `<alsa/pcm.h>`.
const SND_PCM_STREAM_PLAYBACK: c_int = 0;
const SND_PCM_ACCESS_RW_INTERLEAVED: c_int = 3;
const SND_PCM_FORMAT_S16_LE: c_int = 2;

const SAMPLE_RATE: c_uint = 44_100;
const CHANNELS: c_uint = 1;
/// Bound successful recovery attempts that accept no audio in a single write.
const MAX_STALLED_RECOVERIES: usize = 8;

#[cfg(not(test))]
#[link(name = "asound")]
extern "C" {
    fn snd_pcm_open(
        pcm: *mut *mut snd_pcm_t,
        name: *const c_char,
        stream: c_int,
        mode: c_int,
    ) -> c_int;
    fn snd_pcm_close(pcm: *mut snd_pcm_t) -> c_int;

    fn snd_pcm_hw_params_malloc(params: *mut *mut snd_pcm_hw_params_t) -> c_int;
    fn snd_pcm_hw_params_free(params: *mut snd_pcm_hw_params_t);
    fn snd_pcm_hw_params_any(pcm: *mut snd_pcm_t, params: *mut snd_pcm_hw_params_t) -> c_int;
    fn snd_pcm_hw_params_set_access(
        pcm: *mut snd_pcm_t,
        params: *mut snd_pcm_hw_params_t,
        access: c_int,
    ) -> c_int;
    fn snd_pcm_hw_params_set_format(
        pcm: *mut snd_pcm_t,
        params: *mut snd_pcm_hw_params_t,
        format: c_int,
    ) -> c_int;
    fn snd_pcm_hw_params_set_channels(
        pcm: *mut snd_pcm_t,
        params: *mut snd_pcm_hw_params_t,
        channels: c_uint,
    ) -> c_int;
    fn snd_pcm_hw_params_set_rate(
        pcm: *mut snd_pcm_t,
        params: *mut snd_pcm_hw_params_t,
        rate: c_uint,
        dir: c_int,
    ) -> c_int;
    fn snd_pcm_hw_params(pcm: *mut snd_pcm_t, params: *mut snd_pcm_hw_params_t) -> c_int;

    fn snd_pcm_writei(pcm: *mut snd_pcm_t, buffer: *const c_void, frames: c_ulong) -> c_long;
    fn snd_pcm_recover(pcm: *mut snd_pcm_t, error: c_int, silent: c_int) -> c_int;
    fn snd_pcm_delay(pcm: *mut snd_pcm_t, delay: *mut c_long) -> c_int;
    fn snd_pcm_drain(pcm: *mut snd_pcm_t) -> c_int;

    fn snd_strerror(error: c_int) -> *const c_char;
}

/// The message ALSA gives for a status code.
fn error_text(code: c_int) -> String {
    // SAFETY: `snd_strerror` returns a NUL-terminated string owned by the
    // library, and it is copied out before anything else can touch it.
    let message = unsafe { snd_strerror(code) };

    if message.is_null() {
        return format!("ALSA error {}", code);
    }

    unsafe { std::ffi::CStr::from_ptr(message) }
        .to_string_lossy()
        .into_owned()
}

/// One playback stream, opened for 16-bit mono at 44.1 kHz.
pub struct AlsaSink {
    pcm: *mut snd_pcm_t,
    closed: bool,
}

impl AlsaSink {
    /// Open `device` (usually `default`) and configure it. Every failure names
    /// the call that failed and what ALSA said, because the first person to run
    /// this will be reading the message with no way to attach a debugger to it.
    pub fn open(device: &str) -> Result<Self, String> {
        let name =
            CString::new(device).map_err(|_| format!("`{}` is not a device name", device))?;

        let mut pcm: *mut snd_pcm_t = std::ptr::null_mut();

        // SAFETY: `pcm` is a valid out-pointer and `name` lives for the call.
        let code = unsafe { snd_pcm_open(&mut pcm, name.as_ptr(), SND_PCM_STREAM_PLAYBACK, 0) };

        if code < 0 {
            return Err(format!(
                "could not open `{}` for playback: {}",
                device,
                error_text(code)
            ));
        }

        let sink = AlsaSink { pcm, closed: false };

        sink.configure()?;

        Ok(sink)
    }

    fn configure(&self) -> Result<(), String> {
        let mut params: *mut snd_pcm_hw_params_t = std::ptr::null_mut();

        // SAFETY: the calls follow ALSA's documented order, each checked, and the
        // parameters are freed on both paths.
        unsafe {
            let code = snd_pcm_hw_params_malloc(&mut params);

            if code < 0 {
                return Err(format!(
                    "could not allocate hardware parameters: {}",
                    error_text(code)
                ));
            }

            // Evaluate one call at a time: later setters must not run after
            // an earlier setup error.
            macro_rules! setting {
                ($name:literal, $call:expr) => {
                    let code = $call;
                    if code < 0 {
                        snd_pcm_hw_params_free(params);
                        return Err(format!("{} failed: {}", $name, error_text(code)));
                    }
                };
            }
            setting!("any", snd_pcm_hw_params_any(self.pcm, params));
            setting!(
                "set_access",
                snd_pcm_hw_params_set_access(self.pcm, params, SND_PCM_ACCESS_RW_INTERLEAVED)
            );
            setting!(
                "set_format",
                snd_pcm_hw_params_set_format(self.pcm, params, SND_PCM_FORMAT_S16_LE)
            );
            setting!(
                "set_channels",
                snd_pcm_hw_params_set_channels(self.pcm, params, CHANNELS)
            );
            // Unlike set_rate_near, set_rate takes an integer direction, not
            // an in-out pointer. Zero requests exactly the supplied rate.
            setting!(
                "set_rate",
                snd_pcm_hw_params_set_rate(self.pcm, params, SAMPLE_RATE, 0)
            );

            let code = snd_pcm_hw_params(self.pcm, params);

            snd_pcm_hw_params_free(params);

            if code < 0 {
                return Err(format!(
                    "could not install hardware parameters: {}",
                    error_text(code)
                ));
            }
        }

        Ok(())
    }
}

impl AudioSink for AlsaSink {
    fn write(&mut self, samples: &[i16]) -> usize {
        if self.closed {
            return 0;
        }
        let mut written = 0usize;
        let mut recoveries_without_progress = 0;

        while written < samples.len() {
            let frames = (samples.len() - written) as c_ulong;
            let buffer = samples[written..].as_ptr() as *const c_void;

            // SAFETY: `buffer` points at `frames` samples of the mono 16-bit
            // buffer the parameters above configured.
            let code = unsafe { snd_pcm_writei(self.pcm, buffer, frames) };

            if code < 0 {
                // `-EPIPE` is an underrun and is recoverable; anything else that
                // `recover` cannot fix ends the block, which the caller records as
                // a short write rather than a lie about having played it.
                let recovered = unsafe { snd_pcm_recover(self.pcm, code as c_int, 1) };

                // Some backends report recovery success without accepting
                // any frames. Bound retries per stalled suffix; progress resets
                // the budget, so ordinary underruns remain recoverable.
                recoveries_without_progress += 1;
                if recovered < 0 || recoveries_without_progress >= MAX_STALLED_RECOVERIES {
                    break;
                }

                continue;
            }

            if code == 0 {
                break;
            }

            recoveries_without_progress = 0;
            written += (code as usize).min(samples.len() - written);
        }

        written
    }

    fn latency_samples(&self) -> usize {
        if self.closed {
            return 0;
        }

        let mut delay: c_long = 0;

        // SAFETY: `delay` is a valid out-pointer; a failure leaves it at zero,
        // which is the honest answer for "not known".
        let code = unsafe { snd_pcm_delay(self.pcm, &mut delay) };

        if code < 0 || delay <= 0 {
            return 0;
        }

        delay as usize
    }

    fn close(&mut self) {
        if self.closed {
            return;
        }

        self.closed = true;

        // SAFETY: the handle is still open exactly once, and drain waits for the
        // queued samples before the stream goes away.
        unsafe {
            snd_pcm_drain(self.pcm);
            snd_pcm_close(self.pcm);
        }
    }
}

impl Drop for AlsaSink {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn alsa_constants_and_opaque_handles_match_headers() {
        assert_eq!(SND_PCM_STREAM_PLAYBACK, 0);
        assert_eq!(SND_PCM_ACCESS_RW_INTERLEAVED, 3);
        assert_eq!(SND_PCM_FORMAT_S16_LE, 2);
        assert_eq!(SAMPLE_RATE, 44_100);
        assert_eq!(CHANNELS, 1);
        assert_eq!(std::mem::size_of::<snd_pcm_t>(), 0);
        assert_eq!(std::mem::size_of::<snd_pcm_hw_params_t>(), 0);
    }

    #[test]
    fn open_rejects_embedded_nul_without_calling_alsa() {
        let err = match AlsaSink::open("bad\0device") {
            Ok(_) => panic!("embedded NUL device name should fail"),
            Err(err) => err,
        };
        assert!(err.contains("not a device name"));
    }
}

// Tests replace only the C boundary, so the real sink's ownership, setup,
// write/recovery and close paths run unchanged without libasound or hardware.
#[cfg(test)]
use fake::*;

#[cfg(test)]
#[allow(non_snake_case)]
mod fake {
    use super::*;
    use std::cell::RefCell;
    use std::collections::VecDeque;
    #[derive(Default)]
    pub struct State {
        pub calls: Vec<&'static str>,
        pub fail: Option<&'static str>,
        pub writes: VecDeque<c_long>,
        pub always_underrun: bool,
        pub recovery: c_int,
        pub delay: c_long,
        pub rate_dir: c_int,
        pub offered: Vec<Vec<i16>>,
    }
    thread_local! { pub static STATE: RefCell<State> = RefCell::new(State::default()); }
    fn call(name: &'static str) -> c_int {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.calls.push(name);
            if s.fail == Some(name) {
                -5
            } else {
                0
            }
        })
    }
    pub unsafe fn snd_pcm_open(
        p: *mut *mut snd_pcm_t,
        _: *const c_char,
        _: c_int,
        _: c_int,
    ) -> c_int {
        let code = call("open");
        if code == 0 {
            *p = std::ptr::NonNull::dangling().as_ptr();
        }
        code
    }
    pub unsafe fn snd_pcm_hw_params_malloc(p: *mut *mut snd_pcm_hw_params_t) -> c_int {
        let code = call("malloc");
        if code == 0 {
            *p = std::ptr::NonNull::dangling().as_ptr();
        }
        code
    }
    pub unsafe fn snd_pcm_hw_params_free(_: *mut snd_pcm_hw_params_t) {
        call("free");
    }
    macro_rules! config {
        ($fn:ident, $name:literal $(, $arg:ident: $ty:ty)*) => {
            pub unsafe fn $fn(_: *mut snd_pcm_t, _: *mut snd_pcm_hw_params_t $(, $arg: $ty)*) -> c_int {
                $(let _ = $arg;)* call($name)
            }
        }
    }
    config!(snd_pcm_hw_params_any, "any");
    config!(snd_pcm_hw_params_set_access, "set_access", access: c_int);
    config!(snd_pcm_hw_params_set_format, "set_format", format: c_int);
    config!(snd_pcm_hw_params_set_channels, "set_channels", channels: c_uint);
    config!(snd_pcm_hw_params, "install");
    pub unsafe fn snd_pcm_hw_params_set_rate(
        _: *mut snd_pcm_t,
        _: *mut snd_pcm_hw_params_t,
        rate: c_uint,
        dir: c_int,
    ) -> c_int {
        assert_eq!(rate, SAMPLE_RATE);
        STATE.with(|s| s.borrow_mut().rate_dir = dir);
        call("set_rate")
    }
    pub unsafe fn snd_pcm_writei(
        _: *mut snd_pcm_t,
        buffer: *const c_void,
        frames: c_ulong,
    ) -> c_long {
        call("write");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.offered
                .push(std::slice::from_raw_parts(buffer.cast::<i16>(), frames as usize).to_vec());
            if s.always_underrun {
                assert!(
                    s.offered.len() <= 32,
                    "fake device watchdog: retry loop made no progress"
                );
                -32
            } else {
                s.writes.pop_front().unwrap_or(frames as c_long)
            }
        })
    }
    pub unsafe fn snd_pcm_recover(_: *mut snd_pcm_t, _: c_int, _: c_int) -> c_int {
        call("recover");
        STATE.with(|s| s.borrow().recovery)
    }
    pub unsafe fn snd_pcm_delay(_: *mut snd_pcm_t, delay: *mut c_long) -> c_int {
        *delay = STATE.with(|s| s.borrow().delay);
        call("delay")
    }
    pub unsafe fn snd_pcm_drain(_: *mut snd_pcm_t) -> c_int {
        call("drain")
    }
    pub unsafe fn snd_pcm_close(_: *mut snd_pcm_t) -> c_int {
        call("close")
    }
    pub unsafe fn snd_strerror(_: c_int) -> *const c_char {
        c"injected failure".as_ptr()
    }
}

#[cfg(test)]
mod lifecycle_tests {
    use super::*;
    mod fixture {
        include!("../../engine-sim-core/fixtures/trx520.rs");
        pub(super) fn simulator() -> Simulator {
            build_simulator()
        }
    }

    #[test]
    fn cooperative_cancellation_collects_pending_render_and_closes_device_once() {
        struct StopAfterThree(usize);
        impl engine_sim_cli::Controller for StopAfterThree {
            fn frame(&mut self, _: &mut engine_sim_core::simulator::Simulator, _: f64) {
                self.0 += 1;
            }
            fn stop_requested(&self) -> bool {
                self.0 >= 4
            }
        }
        for asynchronous in [false, true] {
            reset();
            let mut sim = fixture::simulator();
            sim.synthesizer
                .initialize_impulse_response(&[i16::MAX], 1.0, 0);
            sim.set_async_audio(asynchronous);
            let mut sink = AlsaSink::open("fake").unwrap();
            let options = engine_sim_cli::Options {
                seconds: 1.0,
                async_audio: asynchronous,
                ..Default::default()
            };
            let run =
                engine_sim_cli::simulate(&mut sim, &options, &mut sink, &mut StopAfterThree(0));
            assert_eq!(run.rows.len(), 3);
            assert!(run.written_samples > 0);
            assert_eq!(run.written_samples, sim.rendered_samples());
            drop(sink);
            STATE.with(|s| {
                let s = s.borrow();
                assert_eq!(
                    s.offered.iter().map(Vec::len).sum::<usize>(),
                    run.written_samples
                );
                assert_eq!(&s.calls[s.calls.len() - 2..], &["drain", "close"]);
                assert_eq!(s.calls.iter().filter(|&&call| call == "close").count(), 1);
            });
        }
    }

    fn reset() {
        STATE.with(|s| *s.borrow_mut() = State::default());
    }
    #[test]
    fn every_setup_failure_stops_immediately_and_releases_owned_resources() {
        let stages = [
            "open",
            "malloc",
            "any",
            "set_access",
            "set_format",
            "set_channels",
            "set_rate",
            "install",
        ];
        for (index, stage) in stages.iter().enumerate() {
            reset();
            STATE.with(|s| s.borrow_mut().fail = Some(stage));
            let error = AlsaSink::open("fake").err().expect("injected failure");
            assert!(error.contains("injected failure"));
            STATE.with(|s| {
                let s = s.borrow();
                assert_eq!(&s.calls[..index + 1], &stages[..index + 1]);
                let expected_tail: &[&str] = if index == 0 {
                    &[]
                } else if index == 1 {
                    &["drain", "close"]
                } else {
                    &["free", "drain", "close"]
                };
                assert_eq!(&s.calls[index + 1..], expected_tail);
            });
        }
    }
    #[test]
    fn partial_writes_and_recovery_retry_only_the_unwritten_suffix() {
        reset();
        let mut sink = AlsaSink::open("fake").unwrap();
        STATE.with(|s| s.borrow_mut().writes.extend([2, -32, 1, 1]));
        assert_eq!(sink.write(&[11, 22, 33, 44]), 4);
        STATE.with(|s| {
            let s = s.borrow();
            assert_eq!(
                s.offered,
                [vec![11, 22, 33, 44], vec![33, 44], vec![33, 44], vec![44]]
            );
            assert_eq!(s.rate_dir, 0);
        });
    }
    #[test]
    fn zero_disconnect_and_repeated_recovery_are_bounded_short_writes() {
        for (results, recovery, expected) in [
            (vec![2, 0], 0, 2),
            (vec![1, -19], -19, 1),
            (vec![-32; 16], 0, 0),
        ] {
            reset();
            let mut sink = AlsaSink::open("fake").unwrap();
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.always_underrun = results.len() == 16;
                s.writes.extend(results);
                s.recovery = recovery;
            });
            assert_eq!(sink.write(&[1, 2, 3, 4]), expected);
            STATE.with(|s| assert!(s.borrow().offered.len() <= 8));
        }
    }
    #[test]
    fn close_and_drop_release_once_even_if_drain_fails_and_closed_writes_are_noops() {
        reset();
        let mut sink = AlsaSink::open("fake").unwrap();
        STATE.with(|s| s.borrow_mut().fail = Some("drain"));
        sink.close();
        sink.close();
        assert_eq!(sink.write(&[1, 2]), 0);
        assert_eq!(sink.latency_samples(), 0);
        drop(sink);
        STATE.with(|s| {
            let s = s.borrow();
            assert_eq!(s.calls.iter().filter(|&&c| c == "close").count(), 1);
            assert_eq!(s.calls.iter().filter(|&&c| c == "drain").count(), 1);
            assert!(!s.calls.contains(&"write"));
        });
    }
    #[test]
    fn dropping_an_open_sink_on_normal_return_or_unwind_closes_once() {
        for unwind in [false, true] {
            reset();
            let result = std::panic::catch_unwind(|| {
                let _sink = AlsaSink::open("fake").unwrap();
                if unwind {
                    panic!("injected application panic");
                }
            });
            assert_eq!(result.is_err(), unwind);
            STATE.with(|s| {
                let s = s.borrow();
                assert_eq!(&s.calls[s.calls.len() - 2..], &["drain", "close"]);
                assert_eq!(s.calls.iter().filter(|&&call| call == "close").count(), 1);
            });
        }
    }

    #[test]
    fn delay_errors_and_negative_delays_report_zero() {
        reset();
        let sink = AlsaSink::open("fake").unwrap();
        for (delay, failure, expected) in [(42, None, 42), (-1, None, 0), (42, Some("delay"), 0)] {
            STATE.with(|s| {
                let mut s = s.borrow_mut();
                s.delay = delay;
                s.fail = failure;
            });
            assert_eq!(sink.latency_samples(), expected);
        }
    }
}

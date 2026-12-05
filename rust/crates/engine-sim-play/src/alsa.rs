//! The sound card: about 150 lines of `extern "C"` against libasound.
//!
//! **This has been compiled and never run.** Nothing in this repository's CI has
//! an audio device and the `PLAY` gate renders through the null sink, so the ALSA
//! path is the one part of the port whose behaviour is described rather than
//! demonstrated. It builds (CI checks `--features alsa`), it declares exactly the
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
        dir: *mut c_int,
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

            let settings = [
                ("any", snd_pcm_hw_params_any(self.pcm, params)),
                (
                    "set_access",
                    snd_pcm_hw_params_set_access(self.pcm, params, SND_PCM_ACCESS_RW_INTERLEAVED),
                ),
                (
                    "set_format",
                    snd_pcm_hw_params_set_format(self.pcm, params, SND_PCM_FORMAT_S16_LE),
                ),
                (
                    "set_channels",
                    snd_pcm_hw_params_set_channels(self.pcm, params, CHANNELS),
                ),
            ];

            for (call, code) in settings {
                if code < 0 {
                    snd_pcm_hw_params_free(params);
                    return Err(format!("{} failed: {}", call, error_text(code)));
                }
            }

            // `dir` is an in-out: ALSA rounds the rate to something it can do and
            // says which way. Not being able to do exactly 44 100 is an error
            // here rather than a resample, because the port's whole claim is that
            // these bits are the render.
            let mut dir: c_int = 0;
            let code = snd_pcm_hw_params_set_rate(self.pcm, params, SAMPLE_RATE, &mut dir);

            if code < 0 {
                snd_pcm_hw_params_free(params);
                return Err(format!(
                    "could not set {} Hz: {}",
                    SAMPLE_RATE,
                    error_text(code)
                ));
            }

            if dir != 0 {
                snd_pcm_hw_params_free(params);
                return Err(format!(
                    "the device cannot do exactly {} Hz; refusing to resample",
                    SAMPLE_RATE
                ));
            }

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
        let mut written = 0usize;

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

                if recovered < 0 {
                    break;
                }

                continue;
            }

            if code == 0 {
                break;
            }

            written += code as usize;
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

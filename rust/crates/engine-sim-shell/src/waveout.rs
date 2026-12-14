//! The sound card: `winmm`'s `waveOut`, declared by hand.
//!
//! The counterpart of `engine-sim-play`'s ALSA sink, and `winmm` is the reason
//! this one is shorter: `waveOutWrite` is a queue of pre-prepared buffers rather
//! than a ring to negotiate, and every Windows since 3.1 has it.
//!
//! The block size and the number of buffers are the sink's whole policy. Four
//! buffers of 4 096 samples hold up to 372 ms at 44.1 kHz (93 ms per buffer).
//! These are capacity numbers, not measured playback latency. The ALSA sink's
//! numbers are its own; neither is a claim about the other.

use std::cell::UnsafeCell;
use std::ptr;
use std::sync::atomic::{fence, Ordering};

use engine_sim_cli::AudioSink;

use crate::audio_queue::InFlight;

type Handle = isize;
type Hwaveout = isize;
type Mmresult = u32;

const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
const WAVE_FORMAT_PCM: u16 = 1;
const CALLBACK_EVENT: u32 = 0x0005_0000;
const WHDR_DONE: u32 = 0x0000_0001;
const WHDR_INQUEUE: u32 = 0x0000_0010;
const MMSYSERR_NOERROR: Mmresult = 0;

/// `WAVEFORMATEX` (18 bytes under `<mmsystem.h>`'s 1-byte packing).
#[repr(C, packed)]
struct WaveFormatEx {
    format_tag: u16,
    channels: u16,
    samples_per_sec: u32,
    avg_bytes_per_sec: u32,
    block_align: u16,
    bits_per_sample: u16,
    cb_size: u16,
}

/// `WAVEHDR`.
#[repr(C)]
struct WaveHdr {
    data: *mut u8,
    buffer_length: u32,
    bytes_recorded: u32,
    user: usize,
    flags: u32,
    loops: u32,
    next: *mut WaveHdr,
    reserved: usize,
}

#[cfg(not(test))]
#[link(name = "winmm")]
extern "system" {
    fn waveOutOpen(
        device: *mut Hwaveout,
        device_id: u32,
        format: *const WaveFormatEx,
        callback: usize,
        instance: usize,
        flags: u32,
    ) -> Mmresult;
    fn waveOutPrepareHeader(device: Hwaveout, header: *mut WaveHdr, size: u32) -> Mmresult;
    fn waveOutUnprepareHeader(device: Hwaveout, header: *mut WaveHdr, size: u32) -> Mmresult;
    fn waveOutWrite(device: Hwaveout, header: *mut WaveHdr, size: u32) -> Mmresult;
    fn waveOutReset(device: Hwaveout) -> Mmresult;
    fn waveOutClose(device: Hwaveout) -> Mmresult;
}

#[cfg(not(test))]
#[link(name = "kernel32")]
extern "system" {
    fn CreateEventW(
        attributes: *const std::ffi::c_void,
        manual_reset: i32,
        initial_state: i32,
        name: *const u16,
    ) -> Handle;
    fn WaitForSingleObject(handle: Handle, milliseconds: u32) -> u32;
    fn CloseHandle(handle: Handle) -> i32;
}

/// The rate the simulator renders at, and the rate the ALSA sink opens at.
pub const SAMPLE_RATE: u32 = 44_100;

/// Samples per buffer, and how many buffers are kept in flight.
const BUFFER_SAMPLES: usize = 4_096;
const BUFFERS: usize = 4;

/// The flag word of a header the device owns while it plays.
///
/// `winmm` writes `dwFlags` from its own thread, so this is a volatile read: a
/// plain one can be hoisted out of the poll loop below, which would turn "wait
/// for a free buffer" into "wait forever" (or, worse, into "hand back a buffer
/// the device is still reading"). Rust has no atomics for memory it does not own,
/// so polling still relies on WinMM's completion contract. UnsafeCell permits
/// driver mutation without making immutable references to the header; it does
/// not turn volatile access into general-purpose cross-thread synchronization.
fn header_flags(header: &UnsafeCell<WaveHdr>) -> u32 {
    // Do not create a shared reference to driver-mutated WAVEHDR storage.
    let flags = unsafe { ptr::read_volatile(ptr::addr_of!((*header.get()).flags)) };
    #[cfg(test)]
    return fake::observe(header.get(), flags);
    #[cfg(not(test))]
    flags
}

/// Mono 16-bit PCM into the default output device.
pub struct WaveOutSink {
    device: Hwaveout,
    event: Handle,
    /// The sample memory. Boxed and never resized: the headers point into these,
    /// so a reallocation would leave `winmm` writing into freed memory.
    buffers: Vec<Vec<i16>>,
    headers: Vec<Box<UnsafeCell<WaveHdr>>>,
    next: usize,
    /// Samples in the device, per buffer. `WAVEHDR::dwBytesRecorded` is an *input*
    /// field -- the driver never fills it for output -- so the count is kept here.
    in_flight: InFlight,
}

// SAFETY: moving the owner does not move header/sample allocations. Public
// mutation requires &mut self; driver ownership ends before buffers are reused
// or freed. UnsafeCell keeps the type !Sync: it is not a shared-thread API.
unsafe impl Send for WaveOutSink {}

impl WaveOutSink {
    /// Opens the default output device at [`SAMPLE_RATE`], mono, 16 bits.
    pub fn open(sample_rate: u32) -> Result<Self, String> {
        let byte_rate = sample_rate
            .checked_mul(2)
            .filter(|_| sample_rate != 0)
            .ok_or_else(|| "waveOut sample rate is not representable".to_string())?;
        let format = WaveFormatEx {
            format_tag: WAVE_FORMAT_PCM,
            channels: 1,
            samples_per_sec: sample_rate,
            avg_bytes_per_sec: byte_rate,
            block_align: 2,
            bits_per_sample: 16,
            cb_size: 0,
        };

        let event = unsafe { CreateEventW(ptr::null(), 0, 0, ptr::null()) };
        if event == 0 {
            return Err("CreateEventW failed".to_string());
        }

        let mut device: Hwaveout = 0;
        let code = unsafe {
            waveOutOpen(
                &mut device,
                WAVE_MAPPER,
                &format,
                event as usize,
                0,
                CALLBACK_EVENT,
            )
        };
        if code != MMSYSERR_NOERROR {
            unsafe {
                CloseHandle(event);
            }
            return Err(format!("waveOutOpen failed with {code} (no audio device?)"));
        }

        let mut sink = Self {
            device,
            event,
            buffers: Vec::with_capacity(BUFFERS),
            headers: Vec::with_capacity(BUFFERS),
            next: 0,
            in_flight: InFlight::new(BUFFERS),
        };
        for _ in 0..BUFFERS {
            let mut buffer = vec![0i16; BUFFER_SAMPLES];
            let header = Box::new(UnsafeCell::new(WaveHdr {
                data: buffer.as_mut_ptr() as *mut u8,
                buffer_length: (BUFFER_SAMPLES * std::mem::size_of::<i16>()) as u32,
                bytes_recorded: 0,
                user: 0,
                flags: 0,
                loops: 0,
                next: ptr::null_mut(),
                reserved: 0,
            }));

            let code = unsafe {
                waveOutPrepareHeader(device, header.get(), std::mem::size_of::<WaveHdr>() as u32)
            };
            if code != MMSYSERR_NOERROR {
                // Drop releases every header already prepared on this handle
                // along with the device handle and completion event.
                return Err(format!("waveOutPrepareHeader failed with {code}"));
            }

            sink.buffers.push(buffer);
            sink.headers.push(header);
        }

        Ok(sink)
    }

    fn close_with_timeout(&mut self, timeout: std::time::Duration) {
        if self.device == 0 {
            return;
        }
        let deadline = std::time::Instant::now() + timeout;
        while self.headers.iter().any(|h| {
            let flags = header_flags(h);
            flags & WHDR_INQUEUE != 0 && flags & WHDR_DONE == 0
        }) {
            let now = std::time::Instant::now();
            if now >= deadline {
                break;
            }
            let remaining_ms = (deadline - now).as_millis();
            let wait_ms = remaining_ms.clamp(1, u32::MAX as u128 - 1) as u32;
            unsafe {
                WaitForSingleObject(self.event, wait_ms);
            }
        }
        // Reset returns outstanding buffers after a stalled-device timeout.
        // Unprepare every idle or reset header, leak only buffers/headers the
        // driver may still own, and always attempt to close the device handle.
        let device = std::mem::replace(&mut self.device, 0);
        let reset_ok = unsafe { waveOutReset(device) } == MMSYSERR_NOERROR;
        fence(Ordering::Acquire);
        let headers = std::mem::take(&mut self.headers);
        let buffers = std::mem::take(&mut self.buffers);
        let hdr_size = std::mem::size_of::<WaveHdr>() as u32;
        for (header, buffer) in headers.into_iter().zip(buffers.into_iter()) {
            let flags = header_flags(&header);
            let still_queued = !reset_ok && (flags & WHDR_INQUEUE != 0 && flags & WHDR_DONE == 0);
            let unprepared = if still_queued {
                false
            } else {
                let status = unsafe { waveOutUnprepareHeader(device, header.get(), hdr_size) };
                status == MMSYSERR_NOERROR
            };
            if !unprepared {
                // Keep driver-visible allocations alive rather than leaving the
                // device writing into freed memory.
                std::mem::forget(header);
                std::mem::forget(buffer);
            }
        }
        let event = std::mem::replace(&mut self.event, 0);
        let close_ok = unsafe { waveOutClose(device) } == MMSYSERR_NOERROR;
        if event != 0 && close_ok {
            unsafe {
                CloseHandle(event);
            }
        }
        self.in_flight = InFlight::new(BUFFERS);
    }

    // The deadline bounds polling within this write, not time inside WinMM.
    // Timeout preserves queued ownership and reports only the accepted prefix.
    fn write_with_timeout(&mut self, samples: &[i16], timeout: std::time::Duration) -> usize {
        if self.device == 0 {
            return 0;
        }
        let mut written = 0;
        let deadline = std::time::Instant::now() + timeout;

        while written < samples.len() {
            if !self.wait_for_a_free_buffer(deadline) {
                break;
            }

            let index = self.next;
            let count = (samples.len() - written).min(BUFFER_SAMPLES);

            // Copy into the buffer the header points at, then hand it over.
            self.buffers[index][..count].copy_from_slice(&samples[written..written + count]);

            let header = &self.headers[index];
            // Completion was observed before the copy above. The allocation is
            // stable, and this length never exceeds its prepared capacity.
            unsafe {
                (*header.get()).buffer_length = (count * 2) as u32;
            }

            let code = unsafe {
                waveOutWrite(
                    self.device,
                    header.get(),
                    std::mem::size_of::<WaveHdr>() as u32,
                )
            };
            if code == MMSYSERR_NOERROR {
                self.in_flight.queue(index, count);
                written += count;
            } else {
                // A device that refuses a block is a device that cannot keep up:
                // report what was taken rather than pretending it played.
                break;
            }

            self.next = (self.next + 1) % BUFFERS;
        }

        written
    }

    /// Waits until the next ring buffer has finished playing.
    ///
    /// WinMM signals the `CALLBACK_EVENT` handle whenever a buffer finishes,
    /// avoiding polling sleeps while still pacing a faster-than-real-time
    /// render loop. The caller's deadline turns a stalled queue into a short
    /// write without releasing the occupied slot.
    fn wait_for_a_free_buffer(&mut self, deadline: std::time::Instant) -> bool {
        loop {
            let index = self.next;
            let flags = header_flags(&self.headers[index]);
            if flags & WHDR_INQUEUE == 0 || flags & WHDR_DONE != 0 {
                // The device has finished reading this buffer: everything it wrote
                // happened before this point, and the copy below overwrites it.
                fence(Ordering::Acquire);
                self.in_flight.release(index);
                return true;
            }
            let now = std::time::Instant::now();
            if now >= deadline {
                return false;
            }
            let remaining_ms = (deadline - now).as_millis();
            let wait_ms = remaining_ms.clamp(1, u32::MAX as u128 - 1) as u32;
            unsafe {
                WaitForSingleObject(self.event, wait_ms);
            }
        }
    }
}

impl AudioSink for WaveOutSink {
    fn write(&mut self, samples: &[i16]) -> usize {
        self.write_with_timeout(samples, std::time::Duration::from_secs(2))
    }

    fn latency_samples(&self) -> usize {
        self.in_flight.depth_where(|index| {
            let flags = header_flags(&self.headers[index]);
            flags & WHDR_INQUEUE != 0 && flags & WHDR_DONE == 0
        })
    }

    fn close(&mut self) {
        // Four buffers hold at most 372 ms. Give normal playback time to finish
        // before reset, but do not poll a stalled device indefinitely on close.
        self.close_with_timeout(std::time::Duration::from_secs(2));
    }
}

impl Drop for WaveOutSink {
    fn drop(&mut self) {
        // Explicit close clears the handle; Drop must not reuse it.
        if self.device != 0 {
            self.close();
            self.device = 0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem::{offset_of, size_of};

    #[cfg(target_pointer_width = "64")]
    #[test]
    fn winmm_repr_c_layouts_match_x64_abi() {
        assert_eq!(size_of::<WaveHdr>(), 48);
        assert_eq!(offset_of!(WaveHdr, data), 0);
        assert_eq!(offset_of!(WaveHdr, buffer_length), 8);
        assert_eq!(offset_of!(WaveHdr, bytes_recorded), 12);
        assert_eq!(offset_of!(WaveHdr, user), 16);
        assert_eq!(offset_of!(WaveHdr, flags), 24);
        assert_eq!(offset_of!(WaveHdr, loops), 28);
        assert_eq!(offset_of!(WaveHdr, next), 32);
        assert_eq!(offset_of!(WaveHdr, reserved), 40);

        assert_eq!(size_of::<WaveFormatEx>(), 18);
        assert_eq!(offset_of!(WaveFormatEx, format_tag), 0);
        assert_eq!(offset_of!(WaveFormatEx, channels), 2);
        assert_eq!(offset_of!(WaveFormatEx, samples_per_sec), 4);
        assert_eq!(offset_of!(WaveFormatEx, avg_bytes_per_sec), 8);
        assert_eq!(offset_of!(WaveFormatEx, block_align), 12);
        assert_eq!(offset_of!(WaveFormatEx, bits_per_sample), 14);
        assert_eq!(offset_of!(WaveFormatEx, cb_size), 16);
    }

    #[test]
    fn header_flags_volatile_read_observes_flag_updates() {
        let mut hdr = UnsafeCell::new(WaveHdr {
            data: ptr::null_mut(),
            buffer_length: 0,
            bytes_recorded: 0,
            user: 0,
            flags: WHDR_INQUEUE,
            loops: 0,
            next: ptr::null_mut(),
            reserved: 0,
        });
        assert_eq!(header_flags(&hdr), WHDR_INQUEUE);
        hdr.get_mut().flags |= WHDR_DONE;
        assert_eq!(header_flags(&hdr), WHDR_INQUEUE | WHDR_DONE);
        assert_eq!(WAVE_FORMAT_PCM, 1);
        assert_eq!(WAVE_MAPPER, 0xFFFF_FFFF);
        assert_eq!(SAMPLE_RATE, 44_100);
    }
}

#[cfg(test)]
use fake::*;

#[cfg(test)]
#[allow(non_snake_case)]
mod fake {
    use super::*;
    use std::cell::RefCell;
    #[derive(Default)]
    pub struct State {
        pub calls: Vec<&'static str>,
        pub fail_event: bool,
        pub fail_open: bool,
        pub fail_prepare: usize,
        pub prepares: usize,
        pub fail_write: usize,
        pub writes: usize,
        pub reset_error: bool,
        pub unprepare_error: bool,
        pub fail_unprepare_at: usize,
        pub unprepares: usize,
        pub outstanding: usize,
        pub polls: usize,
        pub poll_limit: Option<usize>,
        pub stall: bool,
        pub complete_on_wait: bool,
        pub waits: usize,
        pub events_open: usize,
        pub open_flags: u32,
        pub open_callback: usize,
        pub reset_discarded: usize,
        pub completed: std::collections::HashSet<usize>,
        pub queued: std::collections::HashSet<usize>,
        pub prepared_lengths: std::collections::HashMap<usize, u32>,
        pub samples: Vec<i16>,
    }
    thread_local! { pub static STATE: RefCell<State> = RefCell::new(State::default()); }
    fn call(name: &'static str) {
        STATE.with(|s| s.borrow_mut().calls.push(name));
    }
    pub fn observe(header: *mut WaveHdr, flags: u32) -> u32 {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.polls += 1;
            if s.poll_limit.is_some_and(|limit| s.polls > limit) {
                s.stall = false;
                s.poll_limit = None;
                panic!("fake watchdog: polling never yielded");
            }
            let id = header as usize;
            if !s.stall && s.queued.contains(&id) && flags & WHDR_INQUEUE != 0 {
                if s.completed.insert(id) {
                    s.outstanding = s.outstanding.saturating_sub(1);
                }
                (flags & !WHDR_INQUEUE) | WHDR_DONE
            } else {
                flags
            }
        })
    }
    pub unsafe fn CreateEventW(
        _: *const std::ffi::c_void,
        _: i32,
        _: i32,
        _: *const u16,
    ) -> Handle {
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            if s.fail_event {
                return 0;
            }
            s.events_open += 1;
            99
        })
    }
    pub unsafe fn WaitForSingleObject(handle: Handle, _: u32) -> u32 {
        assert_eq!(handle, 99, "waited on invalid event handle");
        let stalled = STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.waits += 1;
            if s.complete_on_wait {
                s.stall = false;
                s.complete_on_wait = false;
            }
            s.stall
        });
        if stalled {
            std::thread::sleep(std::time::Duration::from_millis(1));
            0x0000_0102 // WAIT_TIMEOUT
        } else {
            0 // WAIT_OBJECT_0
        }
    }
    pub unsafe fn CloseHandle(handle: Handle) -> i32 {
        assert_eq!(handle, 99, "closed invalid event handle");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.events_open = s.events_open.checked_sub(1).expect("double CloseHandle");
        });
        1
    }
    pub unsafe fn waveOutOpen(
        device: *mut Hwaveout,
        _: u32,
        _: *const WaveFormatEx,
        callback: usize,
        _: usize,
        flags: u32,
    ) -> Mmresult {
        call("open");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.open_callback = callback;
            s.open_flags = flags;
            if s.fail_open {
                return 1;
            }
            *device = 7;
            0
        })
    }
    pub unsafe fn waveOutPrepareHeader(_: Hwaveout, header: *mut WaveHdr, _: u32) -> Mmresult {
        call("prepare");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.prepares += 1;
            if s.prepares == s.fail_prepare {
                return 1;
            }
            s.prepared_lengths
                .insert(header as usize, (*header).buffer_length);
            0
        })
    }
    pub unsafe fn waveOutUnprepareHeader(_: Hwaveout, header: *mut WaveHdr, _: u32) -> Mmresult {
        call("unprepare");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.unprepares += 1;
            if s.unprepare_error || s.unprepares == s.fail_unprepare_at {
                return 1;
            }
            s.prepared_lengths.remove(&(header as usize));
            0
        })
    }
    pub unsafe fn waveOutWrite(device: Hwaveout, header: *mut WaveHdr, _: u32) -> Mmresult {
        assert_ne!(device, 0, "write used a closed handle");
        call("write");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.writes += 1;
            if s.writes == s.fail_write {
                return 1;
            }
            // The SDK requires write length not to exceed prepared capacity.
            if s.prepared_lengths
                .get(&(header as usize))
                .is_none_or(|&capacity| (*header).buffer_length > capacity)
            {
                return 2;
            }
            s.samples.extend_from_slice(std::slice::from_raw_parts(
                (*header).data.cast::<i16>(),
                (*header).buffer_length as usize / 2,
            ));
            s.completed.remove(&(header as usize));
            s.queued.insert(header as usize);
            (*header).flags |= WHDR_INQUEUE;
            s.outstanding += 1;
            0
        })
    }
    pub unsafe fn waveOutReset(device: Hwaveout) -> Mmresult {
        assert_ne!(device, 0, "reset used a closed handle");
        call("reset");
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            if s.reset_error {
                return 1;
            }
            s.reset_discarded += s.outstanding;
            s.outstanding = 0;
            0
        })
    }
    pub unsafe fn waveOutClose(device: Hwaveout) -> Mmresult {
        assert_ne!(device, 0, "close used a closed handle");
        call("close");
        STATE.with(|s| u32::from(!s.borrow().prepared_lengths.is_empty()))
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
    fn shell_frame_order_and_output_helper_match_inline_with_fake_device() {
        let mut reference = fixture::simulator();
        let mut worker = fixture::simulator();
        for sim in [&mut reference, &mut worker] {
            sim.synthesizer
                .initialize_impulse_response(&[i16::MAX], 1.0, 0);
            sim.set_starter_enabled(true);
        }
        worker.set_async_audio(true);
        reset();
        let mut sink = WaveOutSink::open(SAMPLE_RATE).unwrap();
        let mut expected = engine_sim_cli::Collector::default();
        let mut read_total = 0;
        let mut queued_total = 0;
        for _ in 0..8 {
            for (sim, output) in [
                (&mut reference, &mut expected as &mut dyn AudioSink),
                (&mut worker, &mut sink as &mut dyn AudioSink),
            ] {
                assert!(sim.start_frame(1.0 / 60.0));
                assert!(sim.simulation_steps() <= 512);
                let mut completed = false;
                for _ in 0..=512 {
                    if !sim.simulate_step() {
                        completed = true;
                        break;
                    }
                }
                assert!(completed);
                sim.collect_audio_block();
                let (read, queued) = crate::audio_output::drain_audio(sim, Some(&mut *output));
                if sim.async_audio() {
                    read_total += read;
                    queued_total += queued;
                }
                sim.end_frame();
                sim.render_audio_block();
                if !sim.async_audio() {
                    crate::audio_output::drain_audio(sim, Some(output));
                }
            }
        }
        reference.collect_audio_block();
        crate::audio_output::drain_audio(&mut reference, Some(&mut expected));
        worker.collect_audio_block();
        let (read, queued) = crate::audio_output::drain_audio(&mut worker, Some(&mut sink));
        read_total += read;
        queued_total += queued;
        assert_eq!(read_total, worker.rendered_samples());
        assert_eq!(queued_total, read_total);
        assert_eq!(worker.rng.next_unit(), reference.rng.next_unit());
        sink.close();
        STATE.with(|s| {
            let s = s.borrow();
            assert_eq!(s.samples, expected.samples);
            assert_eq!(s.reset_discarded, 0);
            assert!(s.prepared_lengths.is_empty());
            assert_eq!(s.calls.iter().filter(|&&call| call == "close").count(), 1);
        });
    }

    fn reset() {
        STATE.with(|s| *s.borrow_mut() = State::default());
    }
    #[test]
    fn writes_respect_prepared_capacity_through_short_and_full_buffer_reuse() {
        reset();
        let mut sink = WaveOutSink::open(SAMPLE_RATE).unwrap();
        let mut expected = vec![1, 2, 3];
        assert_eq!(sink.write(&expected), expected.len());
        let large: Vec<i16> = (0..BUFFER_SAMPLES * (BUFFERS + 2) + 17)
            .map(|n| (n % 1000) as i16 - 500)
            .collect();
        assert_eq!(sink.write(&large), large.len());
        expected.extend(large);
        STATE.with(|s| assert_eq!(s.borrow().samples, expected));
    }

    #[test]
    fn latency_excludes_completed_buffers_before_their_next_reuse() {
        reset();
        STATE.with(|s| s.borrow_mut().stall = true);
        let mut sink = WaveOutSink::open(SAMPLE_RATE).unwrap();
        assert_eq!(sink.write(&[1, 2, 3]), 3);
        assert_eq!(sink.latency_samples(), 3);
        STATE.with(|s| s.borrow_mut().stall = false);
        assert_eq!(sink.latency_samples(), 0);
        assert_eq!(sink.latency_samples(), 0);
        STATE.with(|s| assert_eq!(s.borrow().writes, 1));
    }

    #[test]
    fn stalled_write_returns_accepted_prefix_without_overwriting_driver_buffers() {
        reset();
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.stall = true;
            s.poll_limit = Some(32);
        });
        let mut sink = WaveOutSink::open(SAMPLE_RATE).unwrap();
        let samples: Vec<i16> = (0..BUFFER_SAMPLES * BUFFERS + 17)
            .map(|n| (n % 1000) as i16)
            .collect();
        let prefix = BUFFER_SAMPLES * BUFFERS;
        assert_eq!(
            sink.write_with_timeout(&samples, std::time::Duration::ZERO),
            prefix
        );
        STATE.with(|s| {
            let s = s.borrow();
            assert_eq!(s.writes, BUFFERS);
            assert_eq!(s.samples, samples[..prefix]);
        });
        assert_eq!(sink.latency_samples(), prefix);
        // The failed wait must not overwrite, release or resubmit a slot.
        assert_eq!(
            sink.write_with_timeout(&samples[prefix..], std::time::Duration::ZERO),
            0
        );
        assert_eq!(sink.in_flight.depth(), prefix);
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.stall = false;
            s.poll_limit = None;
        });
        assert_eq!(
            sink.write_with_timeout(&samples[prefix..], std::time::Duration::ZERO),
            17
        );
        sink.close();
        STATE.with(|s| {
            let s = s.borrow();
            assert_eq!(s.samples, samples);
            assert_eq!(s.reset_discarded, 0);
        });
    }

    #[test]
    fn failed_prepare_releases_every_previously_prepared_header() {
        for failed in 1..=BUFFERS {
            reset();
            STATE.with(|s| s.borrow_mut().fail_prepare = failed);
            assert!(WaveOutSink::open(SAMPLE_RATE).is_err());
            STATE.with(|s| {
                let s = s.borrow();
                assert_eq!(
                    s.calls.iter().filter(|&&c| c == "unprepare").count(),
                    failed - 1
                );
                assert_eq!(s.calls.last(), Some(&"close"));
            });
        }
    }
    #[test]
    fn repeated_close_and_writes_after_close_never_reuse_handle() {
        reset();
        let mut sink = WaveOutSink::open(SAMPLE_RATE).unwrap();
        sink.close();
        sink.close();
        assert_eq!(sink.write(&[1, 2]), 0);
        assert_eq!(sink.latency_samples(), 0);
        drop(sink);
        STATE.with(|s| {
            assert_eq!(
                s.borrow().calls.iter().filter(|&&c| c == "close").count(),
                1
            )
        });
    }
    #[test]
    fn normal_close_plays_pending_buffers_before_reset() {
        reset();
        let mut sink = WaveOutSink::open(SAMPLE_RATE).unwrap();
        assert_eq!(sink.write(&[1; BUFFER_SAMPLES + 3]), BUFFER_SAMPLES + 3);
        sink.close();
        STATE.with(|s| assert_eq!(s.borrow().reset_discarded, 0));
    }
    #[test]
    fn open_failure_does_not_attempt_cleanup_on_an_unowned_handle() {
        reset();
        STATE.with(|s| s.borrow_mut().fail_open = true);
        assert!(WaveOutSink::open(SAMPLE_RATE).is_err());
        STATE.with(|s| {
            let s = s.borrow();
            assert_eq!(s.calls, ["open"]);
            assert_eq!(s.events_open, 0);
        });
    }
    #[test]
    fn event_creation_failure_is_reported_before_opening_device() {
        reset();
        STATE.with(|s| s.borrow_mut().fail_event = true);
        assert!(WaveOutSink::open(SAMPLE_RATE).is_err());
        STATE.with(|s| {
            let s = s.borrow();
            assert!(s.calls.is_empty());
            assert_eq!(s.events_open, 0);
        });
    }
    #[test]
    fn callback_event_waits_for_driver_completion_without_polling_sleep() {
        reset();
        let mut sink = WaveOutSink::open(SAMPLE_RATE).unwrap();
        STATE.with(|s| {
            let s = s.borrow();
            assert_eq!(s.open_flags, CALLBACK_EVENT);
            assert_eq!(s.open_callback, 99);
            assert_eq!(s.events_open, 1);
        });
        STATE.with(|s| {
            let mut s = s.borrow_mut();
            s.stall = true;
            s.complete_on_wait = true;
        });
        let samples = vec![7i16; BUFFER_SAMPLES * BUFFERS + 10];
        let timeout = std::time::Duration::from_millis(50);
        assert_eq!(sink.write_with_timeout(&samples, timeout), samples.len());
        STATE.with(|s| assert_eq!(s.borrow().waits, 1));
        sink.close();
        STATE.with(|s| assert_eq!(s.borrow().events_open, 0));
    }
    #[test]
    fn stalled_drain_resets_after_deadline_instead_of_waiting_forever() {
        reset();
        STATE.with(|s| s.borrow_mut().stall = true);
        let mut sink = WaveOutSink::open(SAMPLE_RATE).unwrap();
        assert_eq!(sink.write(&[1, 2, 3]), 3);
        sink.close_with_timeout(std::time::Duration::ZERO);
        STATE.with(|s| {
            let s = s.borrow();
            assert_eq!(s.reset_discarded, 1);
            assert_eq!(s.calls.last(), Some(&"close"));
            assert_eq!(s.events_open, 0);
        });
    }
    #[test]
    fn failed_reset_or_unprepare_retains_only_driver_visible_allocations_and_attempts_close() {
        // 1. reset fails while 1 buffer is stalled in-queue: the 3 idle headers
        // unprepare cleanly, only the 1 queued header is retained, and close is tried.
        reset();
        STATE.with(|s| s.borrow_mut().stall = true);
        let mut sink = WaveOutSink::open(SAMPLE_RATE).unwrap();
        assert_eq!(sink.write(&[1, 2, 3]), 3);
        STATE.with(|s| s.borrow_mut().reset_error = true);
        sink.close_with_timeout(std::time::Duration::ZERO);
        assert_eq!(sink.device, 0);
        assert!(sink.headers.is_empty());
        assert!(sink.buffers.is_empty());
        assert_eq!(sink.write(&[1]), 0);
        drop(sink);
        STATE.with(|s| {
            let s = s.borrow();
            assert_eq!(s.prepared_lengths.len(), 1);
            assert_eq!(s.unprepares, BUFFERS - 1);
            assert_eq!(s.calls.iter().filter(|&&c| c == "close").count(), 1);
            assert_eq!(s.events_open, 1);
        });

        // 2. Partial unprepare failure keeps only the header that refused unprepare.
        reset();
        STATE.with(|s| s.borrow_mut().fail_unprepare_at = 2);
        let mut sink = WaveOutSink::open(SAMPLE_RATE).unwrap();
        sink.close_with_timeout(std::time::Duration::ZERO);
        drop(sink);
        STATE.with(|s| {
            let s = s.borrow();
            assert_eq!(s.prepared_lengths.len(), 1);
            assert_eq!(s.calls.iter().filter(|&&c| c == "close").count(), 1);
        });

        // 3. Full unprepare error retains all 4 headers and still attempts close once.
        reset();
        STATE.with(|s| s.borrow_mut().unprepare_error = true);
        let mut sink = WaveOutSink::open(SAMPLE_RATE).unwrap();
        sink.close_with_timeout(std::time::Duration::ZERO);
        drop(sink);
        STATE.with(|s| {
            let s = s.borrow();
            assert_eq!(s.prepared_lengths.len(), BUFFERS);
            assert_eq!(s.calls.iter().filter(|&&c| c == "close").count(), 1);
        });
    }
    #[test]
    fn invalid_sample_rates_are_rejected_before_opening_device() {
        for rate in [0, u32::MAX] {
            reset();
            assert!(WaveOutSink::open(rate).is_err());
            STATE.with(|s| assert!(s.borrow().calls.is_empty()));
        }
    }

    #[test]
    fn failed_second_write_reports_only_the_accepted_prefix() {
        reset();
        STATE.with(|s| s.borrow_mut().fail_write = 2);
        let mut sink = WaveOutSink::open(SAMPLE_RATE).unwrap();
        assert_eq!(sink.write(&vec![123; BUFFER_SAMPLES + 10]), BUFFER_SAMPLES);
    }
}

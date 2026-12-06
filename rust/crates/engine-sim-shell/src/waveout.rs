//! The sound card: `winmm`'s `waveOut`, declared by hand.
//!
//! The counterpart of `engine-sim-play`'s ALSA sink, and `winmm` is the reason
//! this one is shorter: `waveOutWrite` is a queue of pre-prepared buffers rather
//! than a ring to negotiate, and every Windows since 3.1 has it.
//!
//! The block size and the number of buffers are the sink's whole policy. Four
//! buffers of 4 096 samples is 93 ms of audio at 44.1 kHz: enough that a frame
//! taking 16 ms does not underrun, small enough that a key press is heard in about
//! a tenth of a second. The ALSA sink's numbers are its own; neither is a claim
//! about the other.

use std::ptr;
use std::sync::atomic::{compiler_fence, Ordering};

use engine_sim_cli::AudioSink;

use crate::audio_queue::InFlight;

type Hwaveout = isize;
type Mmresult = u32;

const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
const WAVE_FORMAT_PCM: u16 = 1;
const CALLBACK_NULL: u32 = 0;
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
/// so a volatile read plus the acquire fence at the point the buffer is reused is
/// the closest this gets to correct.
fn header_flags(header: &WaveHdr) -> u32 {
    unsafe { ptr::read_volatile(&header.flags) }
}

/// Mono 16-bit PCM into the default output device.
pub struct WaveOutSink {
    device: Hwaveout,
    /// The sample memory. Boxed and never resized: the headers point into these,
    /// so a reallocation would leave `winmm` writing into freed memory.
    buffers: Vec<Vec<i16>>,
    headers: Vec<Box<WaveHdr>>,
    next: usize,
    /// Samples in the device, per buffer. `WAVEHDR::dwBytesRecorded` is an *input*
    /// field -- the driver never fills it for output -- so the count is kept here.
    in_flight: InFlight,
}

unsafe impl Send for WaveOutSink {}

impl WaveOutSink {
    /// Opens the default output device at [`SAMPLE_RATE`], mono, 16 bits.
    pub fn open(sample_rate: u32) -> Result<Self, String> {
        let format = WaveFormatEx {
            format_tag: WAVE_FORMAT_PCM,
            channels: 1,
            samples_per_sec: sample_rate,
            avg_bytes_per_sec: sample_rate * 2,
            block_align: 2,
            bits_per_sample: 16,
            cb_size: 0,
        };

        let mut device: Hwaveout = 0;
        let code = unsafe { waveOutOpen(&mut device, WAVE_MAPPER, &format, 0, 0, CALLBACK_NULL) };
        if code != MMSYSERR_NOERROR {
            return Err(format!("waveOutOpen failed with {code} (no audio device?)"));
        }

        let mut buffers = Vec::with_capacity(BUFFERS);
        let mut headers = Vec::with_capacity(BUFFERS);
        for _ in 0..BUFFERS {
            let mut buffer = vec![0i16; BUFFER_SAMPLES];
            let mut header = Box::new(WaveHdr {
                data: buffer.as_mut_ptr() as *mut u8,
                buffer_length: 0,
                bytes_recorded: 0,
                user: 0,
                flags: 0,
                loops: 0,
                next: ptr::null_mut(),
                reserved: 0,
            });

            let code = unsafe {
                waveOutPrepareHeader(device, &mut *header, std::mem::size_of::<WaveHdr>() as u32)
            };
            if code != MMSYSERR_NOERROR {
                unsafe { waveOutClose(device) };
                return Err(format!("waveOutPrepareHeader failed with {code}"));
            }

            buffers.push(buffer);
            headers.push(header);
        }

        Ok(Self {
            device,
            buffers,
            headers,
            next: 0,
            in_flight: InFlight::new(BUFFERS),
        })
    }

    /// Waits until at least one buffer has finished playing.
    ///
    /// This is the sink's pacing: a render loop faster than real time blocks here
    /// exactly as the ALSA sink blocks in the driver. A tenth of a millisecond per
    /// poll is nothing against a 93 ms queue.
    fn wait_for_a_free_buffer(&mut self) {
        loop {
            let index = self.next;
            let flags = header_flags(&self.headers[index]);
            if flags & WHDR_INQUEUE == 0 || flags & WHDR_DONE != 0 {
                // The device has finished reading this buffer: everything it wrote
                // happened before this point, and the copy below overwrites it.
                compiler_fence(Ordering::Acquire);
                self.in_flight.release(index);
                return;
            }
            std::thread::sleep(std::time::Duration::from_micros(100));
        }
    }
}

impl AudioSink for WaveOutSink {
    fn write(&mut self, samples: &[i16]) -> usize {
        let mut written = 0;

        while written < samples.len() {
            self.wait_for_a_free_buffer();

            let index = self.next;
            let count = (samples.len() - written).min(BUFFER_SAMPLES);

            // Copy into the buffer the header points at, then hand it over.
            self.buffers[index][..count].copy_from_slice(&samples[written..written + count]);

            let header = &mut self.headers[index];
            header.buffer_length = (count * 2) as u32;
            header.flags &= !WHDR_DONE;

            let code = unsafe {
                waveOutWrite(
                    self.device,
                    &mut **header,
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

    fn latency_samples(&self) -> usize {
        self.in_flight.depth()
    }

    fn close(&mut self) {
        unsafe {
            waveOutReset(self.device);
            for header in &mut self.headers {
                waveOutUnprepareHeader(
                    self.device,
                    &mut **header,
                    std::mem::size_of::<WaveHdr>() as u32,
                );
            }
            waveOutClose(self.device);
        }
        self.in_flight = InFlight::new(BUFFERS);
        // Cleared so `Drop` cannot close the same handle twice.
        self.device = 0;
    }
}

impl Drop for WaveOutSink {
    fn drop(&mut self) {
        // `close` is idempotent enough for a demo; a double close would be a
        // device handle used after release, so the handle is cleared first.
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
        let mut hdr = WaveHdr {
            data: ptr::null_mut(),
            buffer_length: 0,
            bytes_recorded: 0,
            user: 0,
            flags: WHDR_INQUEUE,
            loops: 0,
            next: ptr::null_mut(),
            reserved: 0,
        };
        assert_eq!(header_flags(&hdr), WHDR_INQUEUE);
        hdr.flags |= WHDR_DONE;
        assert_eq!(header_flags(&hdr), WHDR_INQUEUE | WHDR_DONE);
        assert_eq!(WAVE_FORMAT_PCM, 1);
        assert_eq!(WAVE_MAPPER, 0xFFFF_FFFF);
        assert_eq!(SAMPLE_RATE, 44_100);
    }
}

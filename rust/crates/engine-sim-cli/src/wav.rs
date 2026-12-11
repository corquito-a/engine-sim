//! A 16-bit PCM wave file, written the way the application's audio device would
//! have played it.
//!
//! `engine-sim-script`'s `wav` module is the *reader* (`ysWindowsAudioWaveFile`,
//! which the application loads impulse responses with). This is the other
//! direction, and it is deliberately minimal: one `fmt ` chunk, one `data` chunk,
//! mono, 16-bit, 44.1 kHz -- the synthesizer's own format, so nothing is resampled
//! on the way out.

use std::io::{self, Write};

/// Writes a complete mono PCM WAV, replacing an existing regular file only
/// after successful serialization and flush. Symlink/device targets found at
/// preflight are rejected; this is not a hostile-directory security boundary.
pub fn write(path: &str, samples: &[i16], sample_rate: u32) -> Result<(), String> {
    sizes(samples.len(), sample_rate)
        .map_err(|error| format!("could not write {}: {}", path, error))?;
    crate::export::write(path, |writer| write_to(writer, samples, sample_rate))
}

fn sizes(samples: usize, rate: u32) -> io::Result<(u32, u32)> {
    let invalid = || {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "PCM WAV size or sample rate is not representable",
        )
    };
    let data = samples
        .checked_mul(2)
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| n.checked_add(36).is_some())
        .ok_or_else(invalid)?;
    let byte_rate = rate
        .checked_mul(2)
        .filter(|_| rate != 0)
        .ok_or_else(invalid)?;
    Ok((data, byte_rate))
}

fn write_to(file: &mut dyn Write, samples: &[i16], sample_rate: u32) -> io::Result<()> {
    let (data_size, byte_rate) = sizes(samples.len(), sample_rate)?;
    file.write_all(b"RIFF")?;
    file.write_all(&(36 + data_size).to_le_bytes())?;
    file.write_all(b"WAVE")?;
    file.write_all(b"fmt ")?;
    file.write_all(&16u32.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&sample_rate.to_le_bytes())?;
    file.write_all(&byte_rate.to_le_bytes())?;
    file.write_all(&2u16.to_le_bytes())?;
    file.write_all(&16u16.to_le_bytes())?;
    file.write_all(b"data")?;
    file.write_all(&data_size.to_le_bytes())?;
    for sample in samples {
        file.write_all(&sample.to_le_bytes())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn invalid_rate_is_rejected_without_replacing_existing_output() {
        let path = std::env::temp_dir().join(format!(
            "engine-sim-invalid-rate-{}.wav",
            std::process::id()
        ));
        std::fs::write(&path, b"keep existing output").unwrap();
        let result = write(path.to_str().unwrap(), &[1, 2], 0);
        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert!(result.is_err());
        assert_eq!(bytes, b"keep existing output");
    }

    #[test]
    fn size_and_rate_overflow_are_rejected_without_large_allocations() {
        for count in [
            usize::MAX,
            u32::MAX as usize / 2,
            (u32::MAX as usize - 36) / 2 + 1,
        ] {
            assert!(sizes(count, 44100).is_err());
        }
        assert!(sizes(0, u32::MAX).is_err());
        assert!(sizes(0, 0).is_err());
        assert!(sizes((u32::MAX as usize - 36) / 2, 44100).is_ok());
    }

    #[test]
    fn short_writes_match_reference_and_midstream_failure_is_propagated() {
        struct Writer {
            bytes: Vec<u8>,
            fail_at: usize,
        }
        impl Write for Writer {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if self.bytes.len() >= self.fail_at {
                    return Err(io::Error::new(io::ErrorKind::Other, "injected write error"));
                }
                let count = bytes.len().min(1).min(self.fail_at - self.bytes.len());
                self.bytes.extend_from_slice(&bytes[..count]);
                Ok(count)
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let samples = [0, 1, -1, i16::MIN, i16::MAX];
        let mut expected = Vec::new();
        write_to(&mut expected, &samples, 44100).unwrap();
        let mut short = Writer {
            bytes: Vec::new(),
            fail_at: usize::MAX,
        };
        write_to(&mut short, &samples, 44100).unwrap();
        assert_eq!(short.bytes, expected);
        for limit in [0, 4, 43, 47, 53] {
            let mut failed = Writer {
                bytes: Vec::new(),
                fail_at: limit,
            };
            assert!(write_to(&mut failed, &samples, 44100).is_err());
            assert_eq!(failed.bytes, expected[..limit]);
        }
    }

    #[test]
    fn interrupted_writes_are_retried_and_zero_progress_is_an_error() {
        struct Interrupted {
            bytes: Vec<u8>,
            first: bool,
            zero: bool,
        }
        impl Write for Interrupted {
            fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
                if self.first {
                    self.first = false;
                    return Err(io::ErrorKind::Interrupted.into());
                }
                if self.zero {
                    return Ok(0);
                }
                self.bytes.extend_from_slice(bytes);
                Ok(bytes.len())
            }
            fn flush(&mut self) -> io::Result<()> {
                Ok(())
            }
        }
        let mut writer = Interrupted {
            bytes: Vec::new(),
            first: true,
            zero: false,
        };
        write_to(&mut writer, &[-123, 456], 44100).unwrap();
        let mut expected = Vec::new();
        write_to(&mut expected, &[-123, 456], 44100).unwrap();
        assert_eq!(writer.bytes, expected);
        writer.zero = true;
        assert_eq!(
            write_to(&mut writer, &[1], 44100).unwrap_err().kind(),
            io::ErrorKind::WriteZero
        );
    }

    #[test]
    fn the_header_describes_a_mono_16_bit_file() {
        let path = std::env::temp_dir().join("engine-sim-cli-writer-test.wav");
        let path = path.to_string_lossy().to_string();

        write(&path, &[0, 1, -1, i16::MIN, i16::MAX], 44100).unwrap();

        let bytes = std::fs::read(&path).unwrap();
        std::fs::remove_file(&path).unwrap();

        assert_eq!(&bytes[0..4], b"RIFF");
        assert_eq!(&bytes[8..12], b"WAVE");
        assert_eq!(&bytes[12..16], b"fmt ");
        assert_eq!(u32::from_le_bytes(bytes[16..20].try_into().unwrap()), 16);

        assert_eq!(u16::from_le_bytes(bytes[20..22].try_into().unwrap()), 1); // PCM
        assert_eq!(u16::from_le_bytes(bytes[22..24].try_into().unwrap()), 1); // mono
        assert_eq!(u32::from_le_bytes(bytes[24..28].try_into().unwrap()), 44100);
        assert_eq!(u32::from_le_bytes(bytes[28..32].try_into().unwrap()), 88200);
        assert_eq!(u16::from_le_bytes(bytes[32..34].try_into().unwrap()), 2);
        assert_eq!(u16::from_le_bytes(bytes[34..36].try_into().unwrap()), 16);

        assert_eq!(&bytes[36..40], b"data");
        let size = u32::from_le_bytes(bytes[40..44].try_into().unwrap());
        assert_eq!(size, 10);
        assert_eq!(bytes.len(), 44 + 10);

        assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), 36 + 10);
        assert_eq!(
            i16::from_le_bytes(bytes[50..52].try_into().unwrap()),
            i16::MIN
        );
        assert_eq!(
            i16::from_le_bytes(bytes[52..54].try_into().unwrap()),
            i16::MAX
        );
    }
}

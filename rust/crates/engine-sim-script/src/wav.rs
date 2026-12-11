//! `ysWindowsAudioWaveFile`, as much of it as the application uses.
//!
//! The original opens an impulse response through Delta Studio's audio-file
//! layer, which on Windows is `mmio` against a RIFF file: find `fmt `, find
//! `data`, then read the data segment as raw PCM. `EngineSimApplication` passes
//! that buffer to `Synthesizer::initializeImpulseResponse` as an `int16_t *` with
//! `GetSampleCount()` -- which the file class computes as
//! `dataSize / blockAlign`, i.e. **frames**, not samples. For a mono file the two
//! are the same, and every impulse response in `es/sound-library/` is mono
//! 16-bit 44.1 kHz; a multi-channel file would be read interleaved, which is what
//! the original does with it too.
//!
//! What is kept from the original: `bitsPerSample` is derived from
//! `blockAlign / channels * 8` (not from the `fmt ` chunk's own field), the chunk
//! list is walked rather than assumed, and a chunk's size is padded to an even
//! length. What is not: the `mmio` handle and the Windows types.

use std::fs;

/// One decoded wave file.
#[derive(Clone, Debug, Default)]
pub struct Wave {
    pub channels: u16,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    /// `ysAudioFile::GetSampleCount()`: data bytes over block alignment.
    pub frames: usize,
    /// The first `frames` little-endian `int16`s of the data segment, which is
    /// what the application hands the synthesizer.
    pub samples: Vec<i16>,
}

/// Reads the file at `path`, which the caller has already resolved.
pub fn read(path: &str) -> Result<Wave, String> {
    let data = fs::read(path).map_err(|error| format!("could not open {}: {}", path, error))?;
    parse(&data).map_err(|error| format!("{}: {}", path, error))
}

/// The references: channels, sample rate, block alignment, and the data segment.
fn parse(data: &[u8]) -> Result<Wave, String> {
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err("not a RIFF wave file".to_string());
    }

    let riff_size = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    let riff_end = 8usize
        .checked_add(riff_size)
        .filter(|&end| end >= 12 && end <= data.len())
        .ok_or("the RIFF container is truncated or too short")?;
    // Trailing bytes outside the declared container are not its chunks.
    let data = &data[..riff_end];
    let mut format: Option<(u16, u32, u16)> = None;
    let mut segment: Option<&[u8]> = None;

    let mut offset: usize = 12;
    while offset < data.len() {
        if offset.checked_add(8).is_none_or(|end| end > data.len()) {
            return Err("the chunk header is truncated".to_string());
        }
        let id = &data[offset..offset + 4];
        let size = u32::from_le_bytes([
            data[offset + 4],
            data[offset + 5],
            data[offset + 6],
            data[offset + 7],
        ]) as usize;
        let body = offset + 8;
        let end = body
            .checked_add(size)
            .filter(|&end| end <= data.len())
            .ok_or("the chunk payload is truncated")?;

        if id == b"fmt " {
            if size < 16 || end - body < 16 {
                return Err("the format chunk is too short".to_string());
            }

            let channels = u16::from_le_bytes([data[body + 2], data[body + 3]]);
            let sample_rate = u32::from_le_bytes([
                data[body + 4],
                data[body + 5],
                data[body + 6],
                data[body + 7],
            ]);
            let block_align = u16::from_le_bytes([data[body + 12], data[body + 13]]);

            format = Some((channels, sample_rate, block_align));
        } else if id == b"data" {
            segment = Some(&data[body..end]);
        }

        // A chunk's size is padded to an even boundary.
        offset = body
            .checked_add(size)
            .and_then(|end| end.checked_add(size & 1))
            .filter(|&end| end <= data.len())
            .ok_or("the chunk padding is truncated or overflows the address space")?;
    }

    let (channels, sample_rate, block_align) = format.ok_or("no format chunk")?;

    if channels == 0 {
        return Err("the format chunk has no channels".to_string());
    }
    let segment = segment.ok_or("no data chunk")?;

    if block_align == 0 {
        return Err("the format chunk has no block alignment".to_string());
    }

    if segment.is_empty() {
        return Err("the data chunk is empty".to_string());
    }

    let bits_per_sample = (block_align / channels)
        .checked_mul(8)
        .ok_or("the sample width exceeds the supported range")?;
    if bits_per_sample == 0 {
        return Err("the format chunk has zero derived sample width".to_string());
    }
    let frames = segment.len() / block_align as usize;
    if frames == 0 || frames > segment.len() / 2 {
        return Err("the data chunk cannot supply the declared int16 frames".to_string());
    }

    let samples = segment
        .chunks_exact(2)
        .take(frames)
        .map(|pair| i16::from_le_bytes([pair[0], pair[1]]))
        .collect();

    Ok(Wave {
        channels,
        sample_rate,
        bits_per_sample,
        frames,
        samples,
    })
}

/// FNV-1a over the decoded samples, which is how a gate compares two decoders
/// without printing tens of thousands of lines.
pub fn hash(wave: &Wave) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;

    for sample in &wave.samples {
        for byte in sample.to_le_bytes() {
            hash ^= byte as u64;
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    hash
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 16-bit mono wave file around four samples.
    fn wave(samples: &[i16]) -> Vec<u8> {
        let data: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
        let mut file = Vec::new();

        file.extend_from_slice(b"RIFF");
        file.extend_from_slice(&(36u32 + data.len() as u32).to_le_bytes());
        file.extend_from_slice(b"WAVE");
        file.extend_from_slice(b"fmt ");
        file.extend_from_slice(&16u32.to_le_bytes());
        file.extend_from_slice(&1u16.to_le_bytes()); // PCM
        file.extend_from_slice(&1u16.to_le_bytes()); // mono
        file.extend_from_slice(&44100u32.to_le_bytes());
        file.extend_from_slice(&88200u32.to_le_bytes());
        file.extend_from_slice(&2u16.to_le_bytes()); // block align
        file.extend_from_slice(&16u16.to_le_bytes());
        file.extend_from_slice(b"data");
        file.extend_from_slice(&(data.len() as u32).to_le_bytes());
        file.extend_from_slice(&data);

        file
    }

    #[test]
    fn a_mono_file_decodes_to_its_samples() {
        let decoded = parse(&wave(&[0, 1000, -1000, i16::MAX])).unwrap();

        assert_eq!(decoded.channels, 1);
        assert_eq!(decoded.sample_rate, 44100);
        assert_eq!(decoded.bits_per_sample, 16);
        assert_eq!(decoded.frames, 4);
        assert_eq!(decoded.samples, vec![0, 1000, -1000, i16::MAX]);
    }

    /// Where the `data` chunk's header starts.
    fn data_chunk_at(file: &[u8]) -> usize {
        let mut offset = 12;
        while offset + 8 <= file.len() {
            if &file[offset..offset + 4] == b"data" {
                return offset;
            }

            let size = u32::from_le_bytes([
                file[offset + 4],
                file[offset + 5],
                file[offset + 6],
                file[offset + 7],
            ]) as usize;
            offset += 8 + size + (size & 1);
        }

        panic!("no data chunk");
    }

    #[test]
    fn the_chunk_list_is_walked_not_assumed() {
        // An odd-sized chunk between `fmt ` and `data`, so the walk has to skip
        // both the chunk and its pad byte.
        let original = wave(&[7, 8]);
        let at = data_chunk_at(&original);

        let mut file = original[..at].to_vec();
        file.extend_from_slice(b"odd ");
        file.extend_from_slice(&3u32.to_le_bytes());
        file.extend_from_slice(b"abc\0"); // three bytes plus the pad byte
        file.extend_from_slice(&original[at..]);

        let size = (file.len() - 8) as u32;
        file[4..8].copy_from_slice(&size.to_le_bytes());

        assert_eq!(parse(&file).unwrap().samples, vec![7, 8]);
    }

    #[test]
    fn the_frame_count_is_data_over_block_align() {
        // Two stereo frames: four `int16`s, block alignment four.
        let mut file = wave(&[1, 2, 3, 4]);
        let block_align = 4u16;
        file[32..34].copy_from_slice(&block_align.to_le_bytes());

        let decoded = parse(&file).unwrap();
        assert_eq!(decoded.channels, 1);
        assert_eq!(decoded.bits_per_sample, 32);
        assert_eq!(decoded.frames, 2);
        // The synthesizer is handed `frames` values out of the interleaved run.
        assert_eq!(decoded.samples, vec![1, 2]);
    }

    #[test]
    fn a_file_that_is_not_a_wave_file_is_an_error() {
        assert!(parse(b"RIFF").is_err());
        assert!(parse(b"not a wave file at all").is_err());
    }

    #[test]
    fn a_missing_data_chunk_is_an_error() {
        let mut file = wave(&[1]);
        let at = data_chunk_at(&file);
        file[at..at + 4].copy_from_slice(b"junk");

        assert!(parse(&file).unwrap_err().contains("data"));
    }

    #[test]
    fn extreme_block_alignment_reports_an_error_instead_of_overflowing() {
        let mut file = wave(&vec![1; 32768]);
        file[32..34].copy_from_slice(&u16::MAX.to_le_bytes());
        assert!(parse(&file).unwrap_err().contains("sample width"));
    }

    #[test]
    fn sample_width_boundaries_are_checked_after_channel_division() {
        for (alignment, channels, expected) in [
            (8191u16, 1u16, Some(65528)),
            (8192, 1, None),
            (u16::MAX, 1, None),
            (u16::MAX, 8, Some(65528)),
        ] {
            let mut file = wave(&vec![1; 32768]);
            file[22..24].copy_from_slice(&channels.to_le_bytes());
            file[32..34].copy_from_slice(&alignment.to_le_bytes());
            match expected {
                Some(bits) => assert_eq!(parse(&file).unwrap().bits_per_sample, bits),
                None => assert!(parse(&file).unwrap_err().contains("sample width")),
            }
        }
    }

    #[test]
    fn bounded_header_mutations_never_panic() {
        let original = wave(&[1, 2, 3, 4]);
        for position in 0..original.len() {
            for byte in [0, 1, 127, 128, 254, 255] {
                let mut file = original.clone();
                file[position] = byte;
                let _ = parse(&file);
            }
        }
        // Adversarial format/data chunk lengths, without allocating by the
        // declared length. Arithmetic must be safe on 32-bit hosts too.
        for offset in [16, 40] {
            let mut file = original.clone();
            file[offset..offset + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            let _ = parse(&file);
        }
    }

    #[test]
    fn malformed_container_lengths_and_zero_channels_are_rejected() {
        let original = wave(&[1000, 2000]);
        let mut zero_channels = original.clone();
        zero_channels[22..24].copy_from_slice(&0u16.to_le_bytes());
        assert!(parse(&zero_channels).is_err());
        for length in 0..original.len() {
            assert!(
                parse(&original[..length]).is_err(),
                "truncation at {length}"
            );
        }
        let mut outside_riff = original.clone();
        outside_riff[4..8].copy_from_slice(&28u32.to_le_bytes());
        assert!(
            parse(&outside_riff).is_err(),
            "data outside RIFF is not a chunk"
        );
        for chunk in [16, 40] {
            let mut file = original.clone();
            file[chunk..chunk + 4].copy_from_slice(&u32::MAX.to_le_bytes());
            assert!(parse(&file).is_err());
        }
    }

    #[test]
    fn incomplete_or_unreadable_int16_frames_are_rejected() {
        for alignment in [1u16, 8] {
            let mut file = wave(&[1000, 2000]);
            file[32..34].copy_from_slice(&alignment.to_le_bytes());
            assert!(parse(&file).is_err(), "alignment {alignment}");
        }
    }

    #[test]
    fn zero_derived_width_is_rejected() {
        let mut file = wave(&[1000, 2000]);
        file[22..24].copy_from_slice(&3u16.to_le_bytes());
        assert!(parse(&file).is_err());
    }

    #[test]
    fn partial_headers_padding_and_outside_container_chunks() {
        let original = wave(&[1, 2]);
        let mut trailing = original.clone();
        trailing.extend_from_slice(b"ignored outside RIFF");
        assert_eq!(
            hash(&parse(&trailing).unwrap()),
            hash(&parse(&original).unwrap())
        );
        for suffix in [&b"abc"[..], &b"odd \x03\0\0\0abc"[..]] {
            let mut file = original.clone();
            file.extend_from_slice(suffix);
            let size = (file.len() - 8) as u32;
            file[4..8].copy_from_slice(&size.to_le_bytes());
            assert!(parse(&file).is_err());
        }
    }

    #[test]
    fn deterministic_bounded_mutation_campaign() {
        let original = wave(&[1000, -2000, 3000, -4000]);
        for seed in [0x1234_5678u32, 0xdead_beef, 1, 0xffff_ffff] {
            let mut state = seed;
            let mut next = || {
                state ^= state << 13;
                state ^= state >> 17;
                state ^= state << 5;
                state
            };
            let mut accepted = 0;
            for round in 0..12000 {
                let mut file = original.clone();
                for _ in 0..1 + next() % 8 {
                    let position = next() as usize % file.len();
                    file[position] = next() as u8;
                }
                if round % 3 == 0 {
                    let length = next() as usize % (file.len() + 1);
                    file.truncate(length);
                }
                if round % 4 == 0 && file.len() >= 12 {
                    let size = (file.len() - 8) as u32;
                    file[4..8].copy_from_slice(&size.to_le_bytes());
                }
                if let Ok(wave) = parse(&file) {
                    accepted += 1;
                    assert!(wave.channels > 0);
                    assert!(wave.bits_per_sample > 0);
                    assert!(wave.frames > 0);
                    assert_eq!(wave.frames, wave.samples.len());
                    assert!(wave.samples.len() <= file.len() / 2);
                }
            }
            assert!(accepted > 0, "exercise accepted as well as rejected input");
        }
    }

    #[test]
    fn all_shipped_impulse_responses_satisfy_decoded_invariants() {
        let library =
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../es/sound-library");
        let mut count = 0;
        let mut directories = vec![library];
        while let Some(directory) = directories.pop() {
            for entry in std::fs::read_dir(directory).unwrap() {
                let entry = entry.unwrap();
                let path = entry.path();
                if entry.file_type().unwrap().is_dir() {
                    directories.push(path);
                    continue;
                }
                if path.extension().and_then(|e| e.to_str()) != Some("wav") {
                    continue;
                }
                let decoded = read(&path.to_string_lossy()).unwrap();
                assert_eq!(decoded.frames, decoded.samples.len());
                assert!(decoded.frames > 0);
                assert_eq!(decoded.channels, 1);
                assert_eq!(decoded.bits_per_sample, 16);
                count += 1;
            }
        }
        assert_eq!(count, 10);
    }

    #[test]
    fn generated_valid_chunk_layouts_preserve_interleaved_frame_semantics() {
        fn chunk(file: &mut Vec<u8>, id: &[u8; 4], payload: &[u8]) {
            file.extend_from_slice(id);
            file.extend_from_slice(&(payload.len() as u32).to_le_bytes());
            file.extend_from_slice(payload);
            if payload.len() % 2 == 1 {
                file.push(0);
            }
        }
        for channels in 1u16..=4 {
            for frames in 1..=8 {
                let samples: Vec<i16> = (0..frames * channels as usize)
                    .map(|i| (i as i16 * 173) - 1200)
                    .collect();
                let base = wave(&samples);
                let mut format = base[20..36].to_vec();
                format[2..4].copy_from_slice(&channels.to_le_bytes());
                format[8..12].copy_from_slice(&(44100u32 * channels as u32 * 2).to_le_bytes());
                format[12..14].copy_from_slice(&(channels * 2).to_le_bytes());
                for position in 0..3 {
                    for size in [0, 1, 2, 3, 7, 32] {
                        let mut file = b"RIFF\0\0\0\0WAVE".to_vec();
                        let extra = vec![0xa5; size];
                        if position == 0 {
                            chunk(&mut file, b"JUNK", &extra);
                        }
                        chunk(&mut file, b"fmt ", &format);
                        if position == 1 {
                            chunk(&mut file, b"JUNK", &extra);
                        }
                        chunk(&mut file, b"data", &base[44..]);
                        if position == 2 {
                            chunk(&mut file, b"JUNK", &extra);
                        }
                        let length = (file.len() - 8) as u32;
                        file[4..8].copy_from_slice(&length.to_le_bytes());
                        let decoded = parse(&file).unwrap();
                        assert_eq!(decoded.channels, channels);
                        assert_eq!(decoded.bits_per_sample, 16);
                        assert_eq!(decoded.frames, frames);
                        // Reference semantics: first frames int16 values,
                        // not all interleaved samples and not a stereo mix.
                        assert_eq!(decoded.samples, samples[..frames]);
                    }
                }
            }
        }
    }

    #[test]
    fn channel_alignment_matrix_preserves_consumer_invariants() {
        let samples: Vec<i16> = (0..32).map(|i| i * 317 - 5000).collect();
        let original = wave(&samples);
        for channels in 0u16..=64 {
            for alignment in 0u16..=128 {
                let mut file = original.clone();
                file[22..24].copy_from_slice(&channels.to_le_bytes());
                file[32..34].copy_from_slice(&alignment.to_le_bytes());
                let frames = if alignment > 0 {
                    64 / alignment as usize
                } else {
                    0
                };
                let accepted =
                    channels > 0 && alignment >= channels && frames > 0 && frames <= samples.len();
                let result = parse(&file);
                assert_eq!(
                    result.is_ok(),
                    accepted,
                    "channels {channels}, alignment {alignment}"
                );
                if let Ok(decoded) = result {
                    assert_eq!(decoded.frames, frames);
                    assert_eq!(decoded.bits_per_sample, alignment / channels * 8);
                    assert_eq!(decoded.samples, samples[..frames]);
                }
            }
        }
    }

    #[test]
    fn file_read_failures_are_path_qualified_and_do_not_create_files() {
        let dir = std::env::temp_dir().join(format!("wav-read-errors-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let missing = dir.join("missing.wav");
        assert!(!missing.exists());
        for path in [&dir, &missing] {
            for _ in 0..3 {
                let error = read(&path.to_string_lossy()).unwrap_err();
                assert!(error.contains(path.to_string_lossy().as_ref()));
                assert!(error.contains("could not open"));
            }
        }
        assert!(!missing.exists());
        assert!(read("").is_err());
        assert!(read("invalid\0filename.wav").is_err());
        std::fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn the_hash_covers_every_sample() {
        let one = parse(&wave(&[1, 2, 3])).unwrap();
        let two = parse(&wave(&[1, 2, 4])).unwrap();

        assert_eq!(hash(&one), hash(&parse(&wave(&[1, 2, 3])).unwrap()));
        assert_ne!(hash(&one), hash(&two));
    }
}

//! Duration from container and frame headers, without decoding audio.
//! An unknown length leaves the duration check to the server.

use crate::media::PCM_SAMPLE_RATE;

pub(super) fn seconds(mime: &str, bytes: &[u8]) -> Option<f64> {
    let seconds = match mime {
        "audio/pcm" => bytes.len() as f64 / (PCM_SAMPLE_RATE * 2) as f64,
        "audio/wav" => super::wav_seconds(bytes)?,
        "audio/mpeg" | "audio/mp3" => mp3(skip_id3(bytes)?)?,
        "audio/mp4" | "audio/m4a" => mp4(bytes)?,
        "audio/aac" => adts(skip_id3(bytes)?)?,
        "audio/ogg" | "audio/opus" => ogg(bytes)?,
        "audio/webm" => webm(bytes)?,
        "audio/flac" => flac(bytes)?,
        _ => return None,
    };
    (seconds.is_finite() && seconds > 0.0).then_some(seconds)
}

fn word(bytes: &[u8], offset: usize) -> Option<u32> {
    Some(u32::from_be_bytes(
        bytes.get(offset..)?.first_chunk().copied()?,
    ))
}

fn long(bytes: &[u8], offset: usize) -> Option<u64> {
    Some(u64::from_be_bytes(
        bytes.get(offset..)?.first_chunk().copied()?,
    ))
}

// ID3v2 uses seven bits per byte in the tag length, excluding its header
// and optional ID3v2.4 footer.
fn skip_id3(mut bytes: &[u8]) -> Option<&[u8]> {
    while bytes.starts_with(b"ID3") {
        let mut size = 0;
        for &b in bytes.get(6..10)? {
            if b >= 128 {
                return None;
            }
            size = (size << 7) | usize::from(b);
        }
        let footer = bytes[3] == 4 && bytes[5] & 0x10 != 0;
        bytes = bytes.get(10 + size + if footer { 10 } else { 0 }..)?;
    }
    Some(bytes)
}

// MPEG Layer III. Count samples rather than estimating from file length
// and the first frame's bitrate, which changes in a variable-rate stream.
fn mp3(mut bytes: &[u8]) -> Option<f64> {
    let mut samples = 0u64;
    let mut rate = 0;
    while !bytes.is_empty() && !(bytes.len() == 128 && bytes.starts_with(b"TAG")) {
        let &[sync, flags, format, mode] = bytes.first_chunk()?;
        if sync != 0xff || flags & 0xe6 != 0xe2 {
            return None;
        }
        let version = (flags >> 3) & 3;
        let divisor = match version {
            3 => 1,
            2 => 2,
            0 => 4,
            _ => return None,
        };
        let hz = [44_100u32, 48_000, 32_000].get(((format >> 2) & 3) as usize)? / divisor;
        if rate != 0 && rate != hz {
            return None;
        }
        rate = hz;
        let rates = if version == 3 {
            [
                0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320,
            ]
        } else {
            [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160]
        };
        let kbps: u32 = *rates.get((format >> 4) as usize)?;
        if kbps == 0 {
            return None;
        }
        let per_frame = if version == 3 { 1152u32 } else { 576 };
        let size = per_frame / 8 * kbps * 1000 / rate + u32::from((format >> 1) & 1);
        let (frame, rest) = bytes.split_at_checked(size as usize)?;
        if samples == 0 {
            let side = match (version == 3, mode >> 6 == 3) {
                (true, false) => 32,
                (false, true) => 9,
                _ => 17,
            };
            let offset = 4 + side + if flags & 1 == 0 { 2 } else { 0 };
            let count = if matches!(frame.get(offset..offset + 4), Some(b"Xing" | b"Info"))
                && word(frame, offset + 4)? & 1 != 0
            {
                word(frame, offset + 8)?
            } else if frame.get(36..40) == Some(b"VBRI") {
                word(frame, 50)?
            } else {
                0
            };
            if count > 0 {
                return Some(f64::from(count) * f64::from(per_frame) / f64::from(rate));
            }
        }
        samples += u64::from(per_frame);
        bytes = rest;
    }
    Some(samples as f64 / f64::from(rate))
}

// AAC in ADTS. Each raw data block covers 1024 samples.
fn adts(mut bytes: &[u8]) -> Option<f64> {
    const RATES: [u32; 13] = [
        96000, 88200, 64000, 48000, 44100, 32000, 24000, 22050, 16000, 12000, 11025, 8000, 7350,
    ];
    let mut samples = 0u64;
    let mut rate = 0;
    while !bytes.is_empty() {
        let &[a, b, c, d, e, f, g] = bytes.first_chunk()?;
        if a != 0xff || b & 0xf6 != 0xf0 {
            return None;
        }
        let hz = *RATES.get(((c >> 2) & 15) as usize)?;
        if rate != 0 && rate != hz {
            return None;
        }
        rate = hz;
        let size = (usize::from(d & 3) << 11) | (usize::from(e) << 3) | usize::from(f >> 5);
        if size < if b & 1 == 0 { 9 } else { 7 } {
            return None;
        }
        samples += 1024 * (1 + u64::from(g & 3));
        bytes = bytes.get(size..)?;
    }
    Some(samples as f64 / f64::from(rate))
}

fn mp4_box<'a>(mut bytes: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    while !bytes.is_empty() {
        let (header, size) = match word(bytes, 0)? {
            0 => (8, bytes.len()),
            1 => (16, usize::try_from(long(bytes, 8)?).ok()?),
            n => (8, n as usize),
        };
        let payload = bytes.get(header..size)?;
        if bytes.get(4..8)? == kind {
            return Some(payload);
        }
        bytes = bytes.get(size..)?;
    }
    None
}

fn mp4(bytes: &[u8]) -> Option<f64> {
    let header = mp4_box(mp4_box(bytes, b"moov")?, b"mvhd")?;
    let (scale, length) = match header.first()? {
        0 => (word(header, 12)?, u64::from(word(header, 16)?)),
        1 => (word(header, 20)?, long(header, 24)?),
        _ => return None,
    };
    if length == u64::MAX || (header[0] == 0 && length == u64::from(u32::MAX)) {
        return None;
    }
    Some(length as f64 / f64::from(scale))
}

// An Ogg file can chain several logical streams. Count each at its own
// rate. Opus granule positions use 48 kHz and include the initial skip.
fn ogg(mut bytes: &[u8]) -> Option<f64> {
    let mut seconds = 0.0;
    let mut stream = None;
    while !bytes.is_empty() {
        if bytes.get(..5)? != b"OggS\0" {
            return None;
        }
        let header = 27 + usize::from(*bytes.get(26)?);
        let size: usize = bytes.get(27..header)?.iter().map(|&n| usize::from(n)).sum();
        let body = bytes.get(header..header + size)?;
        let serial = word(bytes, 14)?;
        if bytes[5] & 2 != 0 {
            if stream.is_some() {
                return None;
            }
            let (rate, skip) = if body.starts_with(b"OpusHead") {
                (
                    48_000,
                    u16::from_le_bytes(body.get(10..12)?.try_into().ok()?),
                )
            } else if body.starts_with(b"\x01vorbis") {
                (u32::from_le_bytes(body.get(12..16)?.try_into().ok()?), 0)
            } else {
                return None;
            };
            stream = Some((serial, rate, skip));
        }
        let (id, rate, skip) = stream?;
        if id != serial {
            return None;
        }
        if bytes[5] & 4 != 0 {
            let granule = u64::from_le_bytes(bytes[6..14].try_into().ok()?);
            if granule == u64::MAX {
                return None;
            }
            seconds += granule.checked_sub(u64::from(skip))? as f64 / f64::from(rate);
            stream = None;
        }
        bytes = &bytes[header + size..];
    }
    stream.is_none().then_some(seconds)
}

// EBML IDs keep the leading length bit. Element sizes omit that bit and
// reserve all ones for a segment that extends to the end of the stream.
fn element<'a>(bytes: &mut &'a [u8]) -> Option<(u32, &'a [u8])> {
    let id_len = bytes.first()?.leading_zeros() as usize + 1;
    if id_len > 4 {
        return None;
    }
    let id = bytes
        .get(..id_len)?
        .iter()
        .fold(0u32, |n, &b| n << 8 | u32::from(b));
    let size_len = bytes.get(id_len)?.leading_zeros() as usize + 1;
    if size_len > 8 {
        return None;
    }
    let size = bytes
        .get(id_len..id_len + size_len)?
        .iter()
        .fold(0u64, |n, &b| n << 8 | u64::from(b));
    let mask = (1u64 << (7 * size_len)) - 1;
    let rest = &bytes[id_len + size_len..];
    let len = if size & mask == mask && id == 0x18538067 {
        rest.len()
    } else {
        usize::try_from(size & mask).ok()?
    };
    let (payload, tail) = rest.split_at_checked(len)?;
    *bytes = tail;
    Some((id, payload))
}

fn webm(mut bytes: &[u8]) -> Option<f64> {
    let mut info = loop {
        let (id, body) = element(&mut bytes)?;
        match id {
            0x18538067 => bytes = body, // Segment
            0x1549a966 => break body,   // Info
            _ => {}
        }
    };
    let mut scale = 1_000_000u64;
    let mut duration = None;
    while !info.is_empty() {
        let (id, body) = element(&mut info)?;
        match id {
            0x2ad7b1 if body.len() <= 8 => {
                scale = body.iter().fold(0u64, |n, &b| n << 8 | u64::from(b))
            }
            0x4489 => {
                duration = Some(match body.len() {
                    4 => f64::from(f32::from_bits(word(body, 0)?)),
                    8 => f64::from_bits(long(body, 0)?),
                    _ => return None,
                })
            }
            _ => {}
        }
    }
    Some(duration? * scale as f64 / 1_000_000_000.0)
}

fn flac(bytes: &[u8]) -> Option<f64> {
    let metadata = bytes.strip_prefix(b"fLaC")?;
    if word(metadata, 0)? & 0x7fff_ffff != 34 || metadata.len() < 38 {
        return None;
    }
    let info = long(metadata, 14)?;
    let rate = info >> 44;
    let samples = info & ((1 << 36) - 1);
    Some(samples as f64 / rate as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn check(mime: &str, data: &[u8], expected: f64) {
        let measured = seconds(mime, data).unwrap();
        assert!((measured - expected).abs() < 1e-9, "{mime} {measured}");
        for end in 0..data.len() {
            let _ = seconds(mime, &data[..end]);
        }
    }

    #[test]
    fn mp3_counts_frames_at_different_bitrates_and_reads_both_indexes() {
        let mut frame = vec![0xff, 0xfb, 0x94, 0]; // MPEG-1 Layer III, 128 kbps, 48 kHz
        frame.resize(384, 0);
        let mut tagged = b"ID3\x04\0\0\0\0\0\x03tag".to_vec();
        tagged.extend(&frame);
        tagged.extend([0xff, 0xfb, 0x86, 0]); // 112 kbps, padded
        tagged.extend([0; 333]);
        check("audio/mpeg", &tagged, 0.048);
        for (id, offset) in [(b"Xing", 44), (b"Info", 44), (b"VBRI", 50)] {
            frame[36..40].copy_from_slice(id);
            frame[43] = 1;
            frame[offset..offset + 4].copy_from_slice(&50_001u32.to_be_bytes());
            check("audio/mpeg", &frame, 1200.024);
        }
        let mut mono = vec![0xff, 0xf3, 0x84, 0xc0]; // MPEG-2, 24 kHz
        mono.resize(192, 0);
        check("audio/mpeg", &mono, 0.024);
    }

    #[test]
    fn aac_uses_blocks_and_m4a_uses_the_movie_timescale() {
        check(
            "audio/aac",
            &[0xff, 0xf1, 0x4c, 0x80, 1, 0, 1, 0],
            2048.0 / 48000.0,
        );
        let mut movie = b"\0\0\0\x08free\0\0\0\x01moov".to_vec();
        movie.extend(56u64.to_be_bytes());
        movie.extend(b"\0\0\0(mvhd\x01");
        movie.extend([0; 19]);
        movie.extend(1_000u32.to_be_bytes());
        movie.extend(4_500_000_000u64.to_be_bytes());
        check("audio/mp4", &movie, 4_500_000.0);
        movie[16..24].fill(255);
        assert_eq!(seconds("audio/mp4", &movie), None);
    }

    #[test]
    fn ogg_counts_complete_streams_and_subtracts_opus_pre_skip() {
        fn page(flags: u8, position: u64, packet: &[u8]) -> Vec<u8> {
            let mut bytes = b"OggS\0".to_vec();
            bytes.push(flags);
            bytes.extend(position.to_le_bytes());
            bytes.extend([0; 12]);
            bytes.extend([1, packet.len() as u8]);
            bytes.extend(packet);
            bytes
        }
        let mut stream = page(2, 0, b"OpusHead\x01\x02\x38\x01");
        assert_eq!(seconds("audio/ogg", &stream), None);
        stream.extend(page(4, 48_312, b"end"));
        check("audio/ogg", &stream, 1.0);
        stream.extend(page(2, 0, b"\x01vorbis\0\0\0\0\x02\x44\xac\0\0"));
        stream.extend(page(4, 88_200, b"end"));
        check("audio/ogg", &stream, 3.0);
    }

    #[test]
    fn webm_reads_floats_and_the_optional_timestamp_scale() {
        let mut segment = b"\x18\x53\x80\x67\xff\x15\x49\xa9\x66\x87\x44\x89\x84".to_vec();
        segment.extend(2500f32.to_be_bytes());
        check("audio/webm", &segment, 2.5);
        segment.truncate(9);
        segment.extend(b"\x92\x44\x89\x88");
        segment.extend(2500f64.to_be_bytes());
        segment.extend(b"\x2a\xd7\xb1\x83\x1e\x84\x80");
        check("audio/webm", &segment, 5.0);
        segment[13..21].copy_from_slice(&f64::INFINITY.to_be_bytes());
        assert_eq!(seconds("audio/webm", &segment), None);
    }

    #[test]
    fn flac_streaminfo_has_a_36_bit_sample_count() {
        let mut stream = b"fLaC\x80\x00\x00\x22".to_vec();
        stream.extend([0; 10]);
        stream.extend(((48_000u64 << 44) | (100_000 * 48_000u64)).to_be_bytes());
        stream.extend([0; 16]);
        check("audio/flac", &stream, 100_000.0);
        stream[18..26].fill(0);
        assert_eq!(seconds("audio/flac", &stream), None);
    }
}

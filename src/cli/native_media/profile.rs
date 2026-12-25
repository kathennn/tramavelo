//! Preflight for the deliberately narrow, seekable native MP4 profile.
use super::{ensure, Settings, MAX_PACKET_BYTES, MAX_SAMPLES, R};
use rff_core::{CodecId, ColorRange, MediaType, Packet};
use rff_format::{avc, Demuxer, Stream};
use rusty_aac::BitReader;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    ops::Range,
};

const MAX_METADATA: u64 = 8 << 20;
const MAX_TRACK_SAMPLES: usize = 470_000; // Up to 10,000 s × 48 kHz / 1024 + priming.
const MAX_BOXES: usize = 256;

// The MP4 demuxer reads moov eagerly and expands sample/edit tables. Bound those
// inputs before passing the file to it; mdat remains seekable and is never copied.
pub(super) fn layout(file: &mut File, len: u64) -> R<Range<u64>> {
    let mut pos = 0;
    let mut media = None;
    let mut has_ftyp = false;
    let mut has_moov = false;
    for _ in 0..MAX_BOXES {
        if pos == len {
            break;
        }
        file.seek(SeekFrom::Start(pos))?;
        let (tag, size, header) = header(&mut *file, len - pos)?;
        let start = pos + header;
        let end = pos + size;
        match &tag {
            b"ftyp" if !has_ftyp && (8..=1024).contains(&(size-header)) => {
                let mut bytes = vec![0; (size-header) as usize];
                file.read_exact(&mut bytes)?;
                ensure(!bytes.chunks_exact(4).enumerate().any(|(i,b)| i != 1 && b == b"qt  "), "native media requires an ISO MP4, not QuickTime MOV")?;
                has_ftyp = true;
            }
            b"moov" if !has_moov && size-header <= MAX_METADATA => {
                let mut bytes = vec![0; (size-header) as usize];
                file.read_exact(&mut bytes)?;
                let mut tracks = 0;
                check_boxes(&bytes, b"moov", &mut tracks)?;
                ensure((1..=2).contains(&tracks), "native MP4 requires one video and at most one audio track")?;
                has_moov = true;
            }
            b"mdat" if media.is_none() && start < end => media = Some(start..end),
            b"free" | b"skip" | b"wide" => {},
            _ => return Err("native MP4 uses one bounded moov, one mdat and no fragments; use --media ffmpeg for other profiles".into()),
        }
        pos = end;
    }
    ensure(
        pos == len && has_ftyp && has_moov,
        "native MP4 has incomplete or oversized metadata",
    )?;
    file.rewind()?;
    Ok(media.ok_or("native MP4 is missing media data")?)
}

fn header(mut reader: impl Read, available: u64) -> R<([u8; 4], u64, u64)> {
    let mut bytes = [0u8; 8];
    reader.read_exact(&mut bytes)?;
    let tag = bytes[4..].try_into()?;
    let size = u32::from_be_bytes(bytes[..4].try_into()?);
    let (size, header) = match size {
        0 => (available, 8),
        1 => {
            reader.read_exact(&mut bytes)?;
            (u64::from_be_bytes(bytes), 16)
        }
        n => (u64::from(n), 8),
    };
    ensure(
        size >= header && size <= available,
        "native MP4 contains a truncated or invalid box",
    )?;
    Ok((tag, size, header))
}

fn word(bytes: &[u8], offset: usize) -> R<usize> {
    let value = bytes
        .get(offset..offset + 4)
        .ok_or("native MP4 box header is truncated")?;
    Ok(u32::from_be_bytes(value.try_into()?) as usize)
}

fn check_boxes(mut bytes: &[u8], at: &[u8; 4], tracks: &mut usize) -> R<()> {
    for _ in 0..MAX_BOXES {
        if bytes.is_empty() {
            return Ok(());
        }
        let (tag, size, n) = header(bytes, bytes.len() as u64)?;
        let size = size as usize;
        let data = &bytes[n as usize..size];
        match (at, &tag) {
            (b"moov", b"trak") => {
                *tracks += 1;
                ensure(*tracks <= 2, "native MP4 supports up to two tracks")?;
                check_boxes(data, &tag, tracks)?;
            }
            (b"trak", b"mdia" | b"edts") | (b"mdia", b"minf") | (b"minf", b"stbl") => {
                check_boxes(data, &tag, tracks)?
            }
            (b"moov", b"cmov" | b"mvex") => {
                return Err(
                    "native MP4 does not support fragmented media or compressed metadata".into(),
                )
            }
            (b"edts", b"elst") => ensure(
                word(data, 4)? <= 1,
                "native MP4 does not support multi-segment edits",
            )?,
            (b"stbl", b"stsd") => {
                ensure(
                    word(data, 4)? == 1,
                    "native MP4 requires one sample description per track",
                )?;
                let (entry, _, _) = header(&data[8..], (data.len() - 8) as u64)?;
                ensure(
                    matches!(&entry, b"avc1" | b"mp4a") && word(data, 20)? & 0xffff == 1,
                    "native MP4 requires local avc1/mp4a media",
                )?;
            }
            (b"stbl", b"stsz") => {
                let count = word(data, 8)?;
                ensure(
                    (1..=MAX_TRACK_SAMPLES).contains(&count)
                        && (word(data, 4)? != 0 || data.len() - 12 == count * 4),
                    "native MP4 sample table exceeds its budget or is truncated",
                )?;
            }
            (b"stbl", b"stsc") => ensure(
                word(data, 4)? <= 4096,
                "native MP4 chunk mapping exceeds its budget",
            )?,
            (b"stbl", b"stco" | b"co64") => ensure(
                word(data, 4)? <= 16_384,
                "native MP4 chunk index exceeds its budget",
            )?,
            _ => {}
        }
        bytes = &bytes[size..];
    }
    ensure(bytes.is_empty(), "native MP4 box count exceeds its budget")
}

pub(super) fn check_index(d: &mut dyn Demuxer, streams: &[Stream], mdat: Range<u64>) -> R<()> {
    ensure(
        streams
            .iter()
            .filter(|t| t.media_type == MediaType::Video && t.codec_id == CodecId::H264)
            .count()
            == 1
            && streams
                .iter()
                .filter(|t| t.media_type == MediaType::Audio && t.codec_id == CodecId::Aac)
                .count()
                == streams.len() - 1,
        "native MP4 requires one H.264 track and optionally one AAC track",
    )?;
    let idx = d.sample_index().ok_or("native MP4 has no sample index")?;
    for t in streams {
        let (max_count, max_size) = if t.media_type == MediaType::Video {
            (MAX_SAMPLES, MAX_PACKET_BYTES)
        } else {
            (MAX_TRACK_SAMPLES, 64 << 10)
        };
        let count = usize::try_from(idx.raw_sample_count(t.index))?;
        ensure(
            (1..=max_count).contains(&count),
            "native MP4 track sample count exceeds its budget",
        )?;
        let mut previous_end = mdat.start;
        for i in 0..count {
            let sample = idx
                .raw_sample_info(t.index, i as u64)
                .ok_or("native MP4 is missing an indexed sample")?;
            let end = sample
                .offset
                .checked_add(u64::from(sample.size))
                .ok_or("native MP4 sample offset overflows")?;
            ensure(
                (1..=max_size).contains(&sample.size)
                    && sample.offset >= previous_end
                    && end <= mdat.end,
                "native MP4 sample lies outside media data or exceeds its budget",
            )?;
            previous_end = end;
        }
    }
    Ok(())
}

const SPS_ERROR: &str = "native MP4 requires progressive 8-bit Constrained Baseline H.264 with bounded reference frames and matching dimensions; use --media ffmpeg for other profiles";
const COLOR_ERROR: &str = "native MP4 requires limited-range BT.709 matrix/primaries and sRGB transfer in the MP4 colour metadata, with no conflicting H.264 colour metadata or non-square pixels";

#[derive(Debug)]
pub(super) struct Avc {
    headers: Vec<u8>,
    sps: Vec<u8>,
    pps: Vec<u8>,
}

impl Avc {
    pub(super) fn parse(t: &Stream, s: Settings) -> R<Self> {
        ensure(
            t.codec_tag == Some(*b"avc1")
                && (7..=8192).contains(&t.extradata.len())
                && t.extradata[0] == 1
                && t.extradata[1] == 66
                && t.extradata[2] & 0x40 != 0,
            SPS_ERROR,
        )?;
        ensure(
            t.color_range == ColorRange::Limited
                && (t.color.primaries, t.color.transfer, t.color.matrix) == (1, 13, 1),
            COLOR_ERROR,
        )?;
        let cfg = avc::parse_avcc(&t.extradata).ok_or(SPS_ERROR)?;
        let sets = avc::split_annexb(&cfg.headers_annexb);
        ensure(
            cfg.nal_len == 4 && sets.len() == 2 && sets[1][0] & 31 == 8,
            SPS_ERROR,
        )?;
        check_sps(sets[0], s)?;
        Ok(Self {
            sps: sets[0].to_vec(),
            pps: sets[1].to_vec(),
            headers: cfg.headers_annexb,
        })
    }

    pub(super) fn annexb(&self, packet: &mut Packet, sync: bool) -> R<()> {
        let mut data = &packet.data[..];
        let mut idr = false;
        let mut has_picture = false;
        let mut units = 0;
        while !data.is_empty() {
            units += 1;
            ensure(
                units <= 256,
                "native MP4 has too many H.264 NAL units in one sample",
            )?;
            let len = word(data, 0)?;
            let nal = data
                .get(4..)
                .and_then(|tail| tail.get(..len))
                .filter(|p| !p.is_empty())
                .ok_or("native MP4 has a truncated H.264 NAL unit")?;
            ensure(nal[0] & 0x80 == 0, SPS_ERROR)?;
            match nal[0] & 31 {
                1 | 5 => {
                    // first_mb_in_slice, then slice_type. Only I and P slices are in this profile.
                    let prefix = rbsp_prefix(nal, 16);
                    let mut bits = BitReader::new(&prefix);
                    ue(&mut bits)?;
                    ensure(matches!(ue(&mut bits)?, 0 | 2 | 5 | 7), SPS_ERROR)?;
                    has_picture = true;
                    idr |= nal[0] & 31 == 5;
                }
                7 => ensure(
                    nal == self.sps,
                    "native MP4 does not support changing H.264 parameter sets",
                )?,
                8 => ensure(
                    nal == self.pps,
                    "native MP4 does not support changing H.264 parameter sets",
                )?,
                6 | 9 | 12 => {}
                _ => return Err(SPS_ERROR.into()),
            }
            data = &data[4 + len..];
        }
        ensure(
            has_picture && idr == sync,
            "native MP4 sync table disagrees with the H.264 IDR samples",
        )?;
        let mut bytes = Vec::with_capacity(packet.data.len() + self.headers.len());
        if sync {
            bytes.extend_from_slice(&self.headers);
        }
        avc::avcc_to_annexb(&packet.data, 4, &mut bytes);
        packet.data = bytes;
        Ok(())
    }
}

fn ue(bits: &mut BitReader<'_>) -> R<u32> {
    let mut zeros = 0;
    while bits.read_bit()? == 0 {
        zeros += 1;
        ensure(zeros <= 31, SPS_ERROR)?;
    }
    Ok((1u32 << zeros) - 1 + bits.read_bits(zeros)?)
}

fn rbsp_prefix(nal: &[u8], limit: usize) -> Vec<u8> {
    let mut rbsp = Vec::with_capacity(nal.len().min(limit));
    let mut zeros = 0;
    for &b in &nal[1..] {
        if zeros == 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { (zeros + 1).min(2) } else { 0 };
        rbsp.push(b);
        if rbsp.len() == limit {
            break;
        }
    }
    rbsp
}

// Annex A frame scan and coding-rate limits, distinct from bitrate/VBV. The
// experimental encoder picks the level from dimensions/DPB, not the CLI FPS.
fn check_level(level: u8, constraints: u8, w: u32, h: u32, fps: u32) -> R<()> {
    let (fs, mbps) = match level {
        9 => (99, 1485),
        10 => (99, 1485),
        11 if constraints & 0x10 != 0 => (99, 1485),
        11 => (396, 3000),
        12 => (396, 6000),
        13 | 20 => (396, 11880),
        21 => (792, 19800),
        22 => (1620, 20250),
        30 => (1620, 40500),
        31 => (3600, 108000),
        32 => (5120, 216000),
        40 | 41 => (8192, 245760),
        42 => (8704, 522240),
        50 => (22080, 589824),
        51 => (36864, 983040),
        52 => (36864, 2073600),
        60 => (139264, 4177920),
        61 => (139264, 8355840),
        62 => (139264, 16711680),
        _ => return Err("native MP4 has an unsupported H.264 level".into()),
    };
    ensure(w*h <= fs && w*w <= 8*fs && h*h <= 8*fs && w*h*fps <= mbps,
        "native MP4 dimensions or FPS exceed the signalled H.264 level; use a lower FPS, smaller canvas or --media ffmpeg")
}

pub(super) fn check_sps(nal: &[u8], s: Settings) -> R<()> {
    ensure(
        (5..=4096).contains(&nal.len()) && nal[0] & 31 == 7 && nal[1] == 66 && nal[2] & 0x40 != 0,
        SPS_ERROR,
    )?;
    let rbsp = rbsp_prefix(nal, 4096);
    let mut r = BitReader::new(&rbsp);
    r.read_bits(24)?;
    ensure(ue(&mut r)? <= 31 && ue(&mut r)? <= 12, SPS_ERROR)?;
    match ue(&mut r)? {
        0 => ensure(ue(&mut r)? <= 12, SPS_ERROR)?,
        2 => {}
        _ => return Err(SPS_ERROR.into()),
    }
    ensure(ue(&mut r)? <= 4 && r.read_bit()? == 0, SPS_ERROR)?;
    let width = ue(&mut r)?;
    let height = ue(&mut r)?;
    // Limit the coded macroblock grid, not only the crop advertised by the SPS.
    ensure(
        width == s.width.div_ceil(16) - 1
            && height == s.height.div_ceil(16) - 1
            && r.read_bit()? == 1,
        SPS_ERROR,
    )?;
    check_level(nal[3], nal[2], width + 1, height + 1, s.fps)?;
    r.read_bit()?; // direct_8x8_inference_flag
    if r.read_bit()? == 1 {
        let (left, right, top, bottom) = (ue(&mut r)?, ue(&mut r)?, ue(&mut r)?, ue(&mut r)?);
        ensure(
            left == 0
                && top == 0
                && right == (16 * (width + 1) - s.width) / 2
                && bottom == (16 * (height + 1) - s.height) / 2,
            SPS_ERROR,
        )?;
    } else {
        ensure(
            16 * (width + 1) == s.width && 16 * (height + 1) == s.height,
            SPS_ERROR,
        )?;
    }
    if r.read_bit()? == 1 {
        // vui_parameters_present_flag
        if r.read_bit()? == 1 {
            // aspect_ratio_info_present_flag
            match r.read_bits(8)? {
                0 | 1 => {}
                255 => {
                    let (w, h) = (r.read_bits(16)?, r.read_bits(16)?);
                    ensure(w > 0 && w == h, COLOR_ERROR)?;
                }
                _ => return Err(COLOR_ERROR.into()),
            }
        }
        if r.read_bit()? == 1 {
            r.read_bit()?;
        } // overscan_info_present_flag
        if r.read_bit()? == 1 {
            // video_signal_type_present_flag
            r.read_bits(3)?;
            ensure(r.read_bit()? == 0, COLOR_ERROR)?;
            if r.read_bit()? == 1 {
                let colour = (r.read_bits(8)?, r.read_bits(8)?, r.read_bits(8)?);
                ensure(
                    matches!(colour.0, 1 | 2)
                        && matches!(colour.1, 13 | 2)
                        && matches!(colour.2, 1 | 2),
                    COLOR_ERROR,
                )?;
            }
        }
    }
    Ok(())
}

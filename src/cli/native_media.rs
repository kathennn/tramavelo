//! Experimental native H.264/AAC/MP4 backend. No external media processes.
mod profile;

use super::{ms, R};
use rff_codec::{CodecParams, CodecRegistry, Decoder, Encoder};
use rff_core::{
    CodecId, ColorInfo, ColorRange, Dictionary, Error as MediaError, Frame, MediaType, Packet,
    PixelFormat, Rational, VideoFrame,
};
use rff_format::{avc, Demuxer, EditEntry, FormatRegistry, Muxer, Stream};
use rusty_aac::{audio_specific_config_bytes, AacDecoder, AacEncoder, AacEncoderConfig};
use std::{
    fs::{self, File},
    io::{self, BufReader, BufWriter, Seek, SeekFrom, Write},
    path::Path,
    time::Instant,
};

const MAX_PIXELS: u64 = 8_294_400;
const MAX_SAMPLES: usize = 10_000;
const MAX_INPUT_BYTES: u64 = 1 << 30;
const MAX_PACKET_BYTES: u32 = 16 << 20;
const MAX_WAV_BYTES: u64 = 256 << 20;

fn ensure(ok: bool, msg: &'static str) -> R<()> {
    if ok {
        Ok(())
    } else {
        Err(msg.into())
    }
}
fn formats() -> FormatRegistry {
    let mut formats = FormatRegistry::new();
    rff_format_mp4::register(&mut formats);
    formats
}
fn codecs() -> CodecRegistry {
    let mut codecs = CodecRegistry::new();
    rff_codec_h264::register(&mut codecs);
    codecs
}
fn open(path: &Path) -> R<(Box<dyn Demuxer>, Vec<Stream>)> {
    let metadata = fs::metadata(path)?;
    ensure(
        metadata.is_file(),
        "native MP4 input must be a regular file",
    )?;
    let mut file = File::open(path)?;
    let meta = file.metadata()?;
    ensure(
        meta.is_file() && meta.len() <= MAX_INPUT_BYTES,
        "native MP4 input must be a regular file at most 1 GiB",
    )?;
    let mdat = profile::layout(&mut file, meta.len())?;
    let mut d = formats().open_demuxer_seekable("mp4", Box::new(BufReader::new(file)))?;
    let streams = d.read_header()?;
    profile::check_index(&mut *d, &streams, mdat)?;
    ensure(
        d.set_raw_samples(true),
        "native MP4 raw sample mode unavailable",
    )?;
    Ok((d, streams))
}
#[derive(Clone, Copy, Debug)]
pub(super) struct Settings {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub count: usize,
}
impl Settings {
    fn check(self) -> R<()> {
        ensure(
            (2..=4096).contains(&self.width)
                && (2..=4096).contains(&self.height)
                && self.width % 2 == 0
                && self.height % 2 == 0
                && u64::from(self.width) * u64::from(self.height) <= MAX_PIXELS
                && (1..=120).contains(&self.fps)
                && (1..=MAX_SAMPLES).contains(&self.count),
            "native MP4 requires even dimensions, integer FPS 1..=120 and at most 10000 frames",
        )
    }
}
pub(super) fn inspect_audio(path: &Path, s: Settings) -> R<()> {
    s.check()?;
    Audio::load(path, s)?;
    Ok(())
}
struct Audio {
    path: std::path::PathBuf,
    rate: u32,
    channels: u16,
    bits: u16,
    samples: u32,
}
impl Audio {
    fn load(path: &Path, s: Settings) -> R<Self> {
        let path = fs::canonicalize(path)?;
        ensure(
            fs::metadata(&path)?.is_file(),
            "native PCM input must be a regular WAV file",
        )?;
        let file = File::open(&path)?;
        let meta = file.metadata()?;
        ensure(
            meta.is_file() && meta.len() <= MAX_WAV_BYTES,
            "native PCM input must be a regular WAV file at most 256 MiB",
        )?;
        let reader = hound::WavReader::new(BufReader::new(file))?;
        let input = reader.spec();
        let samples = reader.duration();
        ensure(
            input.sample_format == hound::SampleFormat::Int
                && matches!(input.bits_per_sample, 16 | 24 | 32)
                && matches!(input.channels, 1 | 2)
                && matches!(input.sample_rate, 44_100 | 48_000),
            "native MP4 audio needs mono/stereo 16/24/32-bit PCM WAV at 44.1/48 kHz",
        )?;
        ensure(
            samples > 0
                && reader.len() == samples * u32::from(input.channels)
                && (i128::from(samples) * i128::from(s.fps)
                    - s.count as i128 * i128::from(input.sample_rate))
                .abs()
                    <= i128::from(s.fps),
            "native WAV must match the video length to within one PCM sample",
        )?;
        Ok(Self {
            path,
            rate: input.sample_rate,
            channels: input.channels,
            bits: input.bits_per_sample,
            samples,
        })
    }
    fn stream(&self) -> R<Stream> {
        let mut t = Stream::new(1, CodecId::Aac);
        t.time_base = Rational::new(1, self.rate as i32);
        t.sample_rate = self.rate;
        t.channels = self.channels;
        t.extradata = audio_specific_config_bytes(self.rate, self.channels);
        Ok(t)
    }
    fn write(&self, mux: &mut dyn Muxer, movie_timescale: u32) -> R<()> {
        let mut reader = hound::WavReader::open(&self.path)?;
        let current = reader.spec();
        ensure(
            reader.duration() == self.samples
                && current.sample_rate == self.rate
                && current.channels == self.channels
                && current.bits_per_sample == self.bits
                && current.sample_format == hound::SampleFormat::Int,
            "native WAV changed since probing",
        )?;
        let mut encoder = AacEncoder::new(AacEncoderConfig {
            bitrate_bps: if self.channels == 1 { 96_000 } else { 160_000 },
            ..Default::default()
        });
        encoder.set_streaming(true);
        let mut input = reader.samples::<i32>();
        let mut remaining = self.samples as usize * usize::from(self.channels);
        let batch = 1024 * usize::from(self.channels);
        while remaining > 0 {
            let n = batch.min(remaining);
            let pcm = input
                .by_ref()
                .take(n)
                .map(|v| Ok(v? as f32 / (1u64 << (self.bits - 1)) as f32))
                .collect::<Result<Vec<_>, hound::Error>>()?;
            ensure(pcm.len() == n, "native WAV ended early")?;
            encoder.push_pcm(&pcm, self.channels, self.rate)?;
            remaining -= n;
            drain_aac(&mut encoder, mux, self.rate)?;
        }
        encoder.finish();
        drain_aac(&mut encoder, mux, self.rate)?;
        let priming = i64::from(encoder.priming_samples());
        // Movie scale is a common multiple of the audio sample rate and FPS.
        let duration = i64::from(self.samples) * i64::from(movie_timescale / self.rate);
        ensure(
            mux.set_edit_list(
                1,
                &[EditEntry {
                    segment_duration: duration,
                    media_time: priming,
                    media_rate: 0x10000,
                }],
            ),
            "native MP4 muxer did not accept the AAC priming edit",
        )
    }
}
fn drain_aac(enc: &mut AacEncoder, mux: &mut dyn Muxer, rate: u32) -> R<()> {
    loop {
        let packet = match enc.next_packet() {
            Ok(v) => v,
            Err(rusty_aac::Error::Again | rusty_aac::Error::Eof) => break,
            Err(e) => return Err(e.into()),
        };
        let mut out = Packet::from_data(1, packet.data);
        out.time_base = Rational::new(1, rate as i32);
        out.dts = Some(packet.pts);
        out.pts = out.dts;
        out.duration = i64::from(packet.duration);
        out.flags.keyframe = true;
        mux.write_packet(&out)?;
    }
    Ok(())
}

// Stop growth at the same cap we enforce when we reopen the staged MP4.
struct LimitedWriter<W> {
    file: W,
    cursor: u64,
    length: u64,
}
impl<W: Write> Write for LimitedWriter<W> {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.len() as u64 > MAX_INPUT_BYTES - self.cursor {
            return Err(io::Error::other("native MP4 output exceeds 1 GiB"));
        }
        let n = self.file.write(bytes)?;
        self.cursor += n as u64;
        self.length = self.length.max(self.cursor);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        self.file.flush()
    }
}
impl<W: Seek> Seek for LimitedWriter<W> {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        let offset = match pos {
            SeekFrom::Start(i) => Some(i),
            SeekFrom::Current(i) => self.cursor.checked_add_signed(i),
            SeekFrom::End(i) => self.length.checked_add_signed(i),
        }
        .filter(|&p| p <= MAX_INPUT_BYTES)
        .ok_or_else(|| io::Error::other("native MP4 seek exceeds its output budget"))?;
        self.cursor = self.file.seek(SeekFrom::Start(offset))?;
        Ok(self.cursor)
    }
}

pub(super) struct Verified {
    pub(super) encode_ms: f64,
    pub(super) verify_ms: f64,
    pub(super) duration: f64,
}

// The caller owns atomic publication. This only writes to a staging path.
pub(super) fn write_mp4(
    path: &Path,
    s: Settings,
    audio: Option<&Path>,
    rgb: impl FnMut(usize) -> R<Vec<u8>>,
) -> R<Verified> {
    write_mp4_with_progress(path, s, audio, rgb, |_| {})
}

pub(super) fn write_mp4_with_progress(
    path: &Path,
    s: Settings,
    audio: Option<&Path>,
    mut rgb: impl FnMut(usize) -> R<Vec<u8>>,
    mut progress: impl FnMut(usize),
) -> R<Verified> {
    let started = Instant::now();
    s.check()?;
    let audio = audio.map(|p| Audio::load(p, s)).transpose()?;
    let scale = audio.as_ref().map_or(s.fps, |a| a.rate * s.fps);
    let file = LimitedWriter {
        file: BufWriter::new(File::create(path)?),
        cursor: 0,
        length: 0,
    };
    let mut mux = formats().open_muxer_seekable("mp4", Box::new(file))?;
    ensure(
        mux.set_option("movie_timescale", &scale.to_string()),
        "native MP4 muxer did not accept the movie time scale",
    )?;
    let mut t = Stream::new(0, CodecId::H264);
    t.time_base = Rational::new(1, s.fps as i32);
    t.width = s.width;
    t.height = s.height;
    t.pixel_format = Some(PixelFormat::Yuv420p);
    t.color_range = ColorRange::Limited;
    t.color = ColorInfo {
        primaries: 1,
        transfer: 13,
        matrix: 1,
    };
    let mut tracks = vec![t];
    if let Some(a) = &audio {
        tracks.push(a.stream()?);
    }
    mux.write_header(&tracks)?;
    let mut enc = codecs().find_encoder(CodecId::H264)?;
    let mut options = Dictionary::new();
    options.set("preset", "fast");
    options.set("profile", "baseline");
    options.set("qp", "19");
    options.set("g", (s.fps * 2).to_string());
    enc.configure(&options)?;
    ensure(
        enc.set_color_range(ColorRange::Limited),
        "native H.264 encoder refused limited range",
    )?;
    let mut emitted = 0;
    for i in 0..s.count {
        let picture = rgb(i)?;
        enc.send_frame(&Frame::Video(rgb_to_yuv(s, i, &picture)?))?;
        drain_h264(&mut *enc, &mut *mux, s, &mut emitted)?;
        progress(i + 1);
    }
    enc.flush();
    drain_h264(&mut *enc, &mut *mux, s, &mut emitted)?;
    ensure(
        emitted == s.count,
        "native H.264 encoder emitted the wrong frame count",
    )?;
    if let Some(audio) = &audio {
        audio.write(&mut *mux, scale)?;
    }
    mux.write_trailer()?;
    drop(mux);
    let encode_ms = ms(started);
    let checking = Instant::now();
    verify(path, s, audio.as_ref())?;
    Ok(Verified {
        encode_ms,
        verify_ms: ms(checking),
        duration: s.count as f64 / f64::from(s.fps),
    })
}
fn drain_h264(
    enc: &mut dyn Encoder,
    mux: &mut dyn Muxer,
    s: Settings,
    emitted: &mut usize,
) -> R<()> {
    loop {
        let mut pkt = match enc.receive_packet() {
            Ok(v) => v,
            Err(MediaError::Again | MediaError::Eof) => break,
            Err(e) => return Err(e.into()),
        };
        ensure(
            pkt.pts == Some(*emitted as i64) && *emitted < s.count,
            "native H.264 codec returned an unexpected timestamp",
        )?;
        if *emitted == 0 {
            let sps =
                avc::find_sps_annexb(&pkt.data).ok_or("native H.264 encoder omitted the SPS")?;
            profile::check_sps(sps, s)?;
        }
        pkt.dts = pkt.pts;
        pkt.time_base = Rational::new(1, s.fps as i32);
        pkt.duration = 1;
        mux.write_packet(&pkt)?;
        *emitted += 1;
    }
    Ok(())
}
fn rgb_to_yuv(s: Settings, i: usize, rgb: &[u8]) -> R<VideoFrame> {
    let (w, h) = (s.width as usize, s.height as usize);
    ensure(
        rgb.len() == w * h * 3,
        "native MP4 encoder got a mismatched RGB frame",
    )?;
    let mut planes = vec![vec![0; w * h], vec![0; w * h / 4], vec![0; w * h / 4]];
    for y in (0..h).step_by(2) {
        for x in (0..w).step_by(2) {
            let (mut cb, mut cr) = (0.0, 0.0);
            for q in [
                y * w + x,
                y * w + x + 1,
                (y + 1) * w + x,
                (y + 1) * w + x + 1,
            ] {
                let [r, g, b] =
                    [rgb[q * 3], rgb[q * 3 + 1], rgb[q * 3 + 2]].map(|v| f32::from(v) / 255.);
                let l = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                planes[0][q] = (16. + 219. * l).round() as u8;
                cb += (b - l) / 1.8556;
                cr += (r - l) / 1.5748;
            }
            let q = y / 2 * (w / 2) + x / 2;
            planes[1][q] = (128. + 56. * cb).round() as u8;
            planes[2][q] = (128. + 56. * cr).round() as u8;
        }
    }
    Ok(VideoFrame {
        width: s.width,
        height: s.height,
        format: PixelFormat::Yuv420p,
        planes,
        strides: vec![w, w / 2, w / 2],
        pts: Some(i as i64),
    })
}

fn video_index(d: &mut dyn Demuxer, t: &Stream, s: Settings) -> R<(usize, i64)> {
    ensure(
        t.codec_id == CodecId::H264
            && t.width == s.width
            && t.height == s.height
            && t.time_base.num > 0
            && t.time_base.den > 0,
        "native MP4 requires H.264 video matching the project dimensions",
    )?;
    ensure(
        t.display_matrix.is_none()
            && t.pixel_aspect.is_none_or(|(a, b)| a > 0 && a == b)
            && t.clean_aperture.is_none()
            && t.mastering_display.is_none()
            && t.content_light.is_none()
            && t.field_order.is_none_or(|v| v <= 1),
        "native MP4 import does not support transformed, interlaced or HDR video",
    )?;
    let idx = d.sample_index().ok_or("native MP4 has no sample index")?;
    ensure(
        idx.edit_list(t.index).is_empty(),
        "native MP4 video does not support edit lists; use --media ffmpeg",
    )?;
    profile::Avc::parse(t, s)?;
    let count = usize::try_from(idx.sample_count(t.index))?;
    ensure(
        (1..=MAX_SAMPLES).contains(&count),
        "native MP4 video has an unsupported frame count",
    )?;
    let denominator = i64::from(t.time_base.num) * i64::from(s.fps);
    ensure(
        i64::from(t.time_base.den) % denominator == 0,
        "native MP4 timebase does not match project FPS",
    )?;
    let step = i64::from(t.time_base.den) / denominator;
    let first = idx
        .sample_info(t.index, 0)
        .ok_or("native MP4 has no first sample")?;
    ensure(
        first.pts == 0 && first.sync && step > 0,
        "native MP4 needs a zero-based stream beginning on a sync frame",
    )?;
    for i in 0..count {
        let item = idx
            .sample_info(t.index, i as u64)
            .ok_or("native MP4 is missing a sample")?;
        ensure(item.pts==i as i64*step && item.pts==item.dts && item.duration==step && (1..=MAX_PACKET_BYTES).contains(&item.size),
            "native MP4 import supports CFR with no reordered frames; use the FFmpeg backend for other profiles")?;
    }
    ensure(
        t.duration == Some(count as i64 * step),
        "native MP4 video duration disagrees with its frame grid",
    )?;
    Ok((count, step))
}
fn verify(path: &Path, s: Settings, audio: Option<&Audio>) -> R<()> {
    let (mut d, streams) = open(path)?;
    ensure(
        streams.len() == 1 + usize::from(audio.is_some()),
        "staged native MP4 has unexpected tracks",
    )?;
    let t = streams.first().ok_or("staged native MP4 lacks video")?;
    let (count, step) = video_index(&mut *d, t, s)?;
    ensure(
        count == s.count && t.duration == Some(step * count as i64),
        "staged native MP4 frame count or duration disagrees",
    )?;
    // Decode every sample in-process, checking the same presentation grid.
    decode_yuv(&mut *d, t, s, 0, count, step, |_, _| Ok(()))?;
    if let Some(audio) = audio {
        check_aac(&mut *d, &streams[1], audio, |_, _| Ok(()))?;
    }
    Ok(())
}
fn check_aac(
    d: &mut dyn Demuxer,
    t: &Stream,
    audio: &Audio,
    mut visit: impl FnMut(u64, &[f32]) -> R<()>,
) -> R<()> {
    const BLOCK: u64 = 1024;
    const MAX_AAC_PACKET: u32 = 64 << 10;
    let channels = usize::from(audio.channels);
    ensure(
        t.codec_id == CodecId::Aac
            && t.channels == audio.channels
            && t.sample_rate == audio.rate
            && t.time_base == Rational::new(1, audio.rate as i32)
            && t.extradata == audio_specific_config_bytes(audio.rate, audio.channels),
        "staged native MP4 audio metadata or AAC-LC configuration disagrees",
    )?;
    let idx = d
        .sample_index()
        .ok_or("staged native MP4 lacks an audio sample index")?;
    let edits = idx.edit_list(t.index);
    let scale = i64::from(
        idx.movie_timescale()
            .ok_or("staged native MP4 lacks a movie time scale")?,
    );
    let wanted = u64::from(audio.samples);
    ensure(
        edits.len() == 1
            && edits[0].media_time == BLOCK as i64
            && edits[0].media_rate == 0x10000
            && scale > 0
            && i128::from(edits[0].segment_duration) * i128::from(audio.rate)
                == i128::from(scale) * i128::from(wanted),
        "staged native MP4 AAC trim or duration disagrees",
    )?;
    let start = edits[0].media_time as u64;
    let end = start + wanted;
    let count = idx.raw_sample_count(t.index);
    ensure(
        count == wanted.div_ceil(BLOCK) + 1,
        "staged native MP4 AAC packet count disagrees",
    )?;
    let mut decoder = AacDecoder::with_config_bytes(&t.extradata)?;
    let mut presented = 0;
    for i in 0..count {
        let p = idx
            .raw_sample_info(t.index, i)
            .ok_or("native MP4 missing an indexed AAC sample")?;
        let clock = i * BLOCK;
        ensure(
            p.dts == clock as i64
                && p.pts == p.dts
                && p.duration == BLOCK as i64
                && (1..=MAX_AAC_PACKET).contains(&p.size),
            "staged native MP4 AAC packet timing or size disagrees",
        )?;
        let packet = idx.read_raw_sample(t.index, i)?;
        let pcm = decoder.decode(&packet.data, packet.pts)?;
        ensure(
            pcm.pts == Some(p.pts)
                && pcm.channels == audio.channels
                && pcm.sample_rate == audio.rate
                && pcm.samples.len() == BLOCK as usize * channels
                && pcm.samples.iter().all(|sample| sample.is_finite()),
            "staged native MP4 decoded AAC does not match its sample grid",
        )?;
        // Intersect the decoded block with the presentation edit. The first block
        // is decoded for its overlap state but not presented; tail padding is cut.
        let from = clock.max(start);
        let to = (clock + BLOCK).min(end);
        if from < to {
            ensure(
                from - start == presented,
                "native AAC presentation has a gap",
            )?;
            visit(
                presented,
                &pcm.samples[(from - clock) as usize * channels..(to - clock) as usize * channels],
            )?;
            presented += to - from;
        }
    }
    ensure(
        presented == wanted,
        "staged native MP4 decoded AAC duration disagrees",
    )
}

fn decode_yuv(
    d: &mut dyn Demuxer,
    t: &Stream,
    s: Settings,
    first: usize,
    end: usize,
    step: i64,
    mut visit: impl FnMut(usize, VideoFrame) -> R<()>,
) -> R<()> {
    let idx = d
        .sample_index()
        .ok_or("native MP4 video index unavailable")?;
    let start = idx
        .sync_at_or_before(t.index, first as i64 * step)
        .ok_or("native MP4 has no keyframe at or before the selected range")?;
    let mut decoder = codecs().find_decoder(CodecId::H264)?;
    let config = profile::Avc::parse(t, s)?;
    // Validate AVCC packet framing and prepend SPS/PPS on each sync sample.
    decoder.configure(&CodecParams {
        codec_id: t.codec_id,
        width: t.width,
        height: t.height,
        ..Default::default()
    })?;
    let mut next = start as usize;
    let mut pictures = |dec: &mut dyn Decoder| -> R<()> {
        loop {
            let f = match dec.receive_frame() {
                Ok(v) => v,
                Err(MediaError::Again | MediaError::Eof) => break,
                Err(e) => return Err(e.into()),
            };
            let Frame::Video(f) = f else {
                return Err("native H.264 decoder returned audio".into());
            };
            ensure(
                f.pts == Some(next as i64 * step)
                    && f.width == s.width
                    && f.height == s.height
                    && f.format == PixelFormat::Yuv420p,
                "native H.264 decoder returned an unsupported picture or frame time",
            )?;
            if (first..end).contains(&next) {
                visit(next, f)?;
            }
            next += 1;
        }
        Ok(())
    };
    for i in start..end as u64 {
        let sync = idx
            .sample_info(t.index, i)
            .ok_or("native MP4 sample disappeared")?
            .sync;
        let mut pkt = idx.read_sample(t.index, i)?;
        config.annexb(&mut pkt, sync)?;
        decoder.send_packet(&pkt)?;
        pictures(&mut *decoder)?;
    }
    decoder.flush();
    pictures(&mut *decoder)?;
    ensure(
        next == end,
        "native H.264 decoder did not return all selected frames",
    )
}

pub(super) fn inspect_clip(path: &Path, width: u32, height: u32, fps: u32) -> R<usize> {
    let s = Settings {
        width,
        height,
        fps,
        count: 1,
    };
    s.check()?;
    let (mut d, streams) = open(path)?;
    let t = streams
        .iter()
        .find(|s| s.media_type == MediaType::Video)
        .ok_or("native MP4 does not contain video")?;
    Ok(video_index(&mut *d, t, s)?.0)
}
pub(super) fn decode_clip(
    path: &Path,
    out: &Path,
    width: u32,
    height: u32,
    fps: u32,
    start: usize,
    count: usize,
) -> R<()> {
    let s = Settings {
        width,
        height,
        fps,
        count,
    };
    s.check()?;
    let (mut d, streams) = open(path)?;
    let t = streams
        .iter()
        .find(|s| s.media_type == MediaType::Video)
        .ok_or("native MP4 does not contain video")?;
    let (total, step) = video_index(&mut *d, t, s)?;
    let end = start
        .checked_add(count)
        .ok_or("native MP4 trim overflows")?;
    ensure(
        end <= total,
        "native MP4 selected range is outside the stream",
    )?;
    let mut out = BufWriter::new(
        fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(out)?,
    );
    decode_yuv(&mut *d, t, s, start, end, step, |_, picture| {
        out.write_all(&yuv_to_rgb(&picture)?).map_err(Into::into)
    })?;
    Ok(out.flush()?)
}
fn yuv_to_rgb(f: &VideoFrame) -> R<Vec<u8>> {
    let (kr, kb) = (0.2126, 0.0722);
    let (w, h) = (f.width as usize, f.height as usize);
    ensure(
        f.planes.len() == 3
            && f.strides.len() == 3
            && (0..3).all(|i| {
                let divisor = if i == 0 { 1 } else { 2 };
                f.strides[i] >= w / divisor
                    && f.strides[i]
                        .checked_mul(h / divisor)
                        .is_some_and(|n| n <= f.planes[i].len())
            }),
        "native H.264 decoder returned invalid plane storage",
    )?;
    let encoder = |v: f32| (v * 255.).round().clamp(0., 255.) as u8;
    let mut rgb = Vec::with_capacity(w * h * 3);
    for i in 0..h {
        for j in 0..w {
            let val = f32::from(f.planes[0][i * f.strides[0] + j]);
            let cb = f32::from(f.planes[1][i / 2 * f.strides[1] + j / 2]) - 128.;
            let cr = f32::from(f.planes[2][i / 2 * f.strides[2] + j / 2]) - 128.;
            let (y, u, v) = ((val - 16.) / 219., cb / 224., cr / 224.);
            let r = y + 2. * (1. - kr) * v;
            let b = y + 2. * (1. - kb) * u;
            let g = (y - kr * r - kb * b) / (1. - kr - kb);
            rgb.extend([encoder(r), encoder(g), encoder(b)]);
        }
    }
    Ok(rgb)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn aac_edits_keep_cues_and_stereo_separate() -> R<()> {
        use std::f32::consts::TAU;
        let dir = crate::cli::Scratch::new(&std::env::temp_dir(), "native-media")?;
        for (rate, channels, frames, bits) in [
            (48_000, 2, 16, 24),
            (44_100, 2, 30, 32),
            (44_100, 1, 12, 16),
        ] {
            let s = Settings {
                width: 32,
                height: 32,
                fps: 30,
                count: frames,
            };
            let count = frames * rate as usize / 30;
            let cue = count / 2;
            let wav = dir.0.join("score.wav");
            let mut writer = hound::WavWriter::create(
                &wav,
                hound::WavSpec {
                    channels,
                    sample_rate: rate,
                    bits_per_sample: bits,
                    sample_format: hound::SampleFormat::Int,
                },
            )?;
            for i in 0..count {
                for ch in 0..channels {
                    let active = if ch == 0 {
                        cue..cue + count / 8
                    } else {
                        cue + count / 8..cue + count / 4
                    };
                    let amp = if active.contains(&i) {
                        0.4 * (TAU * 1000. * i as f32 / rate as f32).sin()
                    } else {
                        0.
                    };
                    writer.write_sample((amp * (1u64 << (bits - 1)) as f32) as i32)?;
                }
            }
            writer.finalize()?;
            let mp4 = dir.0.join("encoded.mp4");
            write_mp4(&mp4, s, Some(&wav), |i| {
                Ok(vec![if i < frames / 2 { 24 } else { 230 }; 32 * 32 * 3])
            })?;
            let (mut d, streams) = open(&mp4)?;
            let mut decoded = Vec::new();
            let audio = Audio::load(&wav, s)?;
            check_aac(&mut *d, &streams[1], &audio, |first, samples| {
                assert_eq!(first as usize * usize::from(channels), decoded.len());
                decoded.extend_from_slice(samples);
                Ok(())
            })?;
            let channels = usize::from(channels);
            assert_eq!(decoded.len(), count * channels);
            for c in 0..channels {
                let size = (rate as usize) / 1000;
                let onset = decoded[c..]
                    .iter()
                    .step_by(channels)
                    .copied()
                    .collect::<Vec<_>>()
                    .chunks_exact(size)
                    .position(|x| x.iter().map(|v| v * v).sum::<f32>() / size as f32 > 0.01)
                    .expect("decoded channel must contain its cue")
                    * size;
                assert!(
                    onset.abs_diff(cue + c * count / 8) <= 3 * size,
                    "wrong AAC onset: {onset}"
                );
            }
        }
        Ok(())
    }

    #[test]
    fn portrait_av_fixture() -> R<()> {
        let dir = crate::cli::Scratch::new(&std::env::temp_dir(), "native-media")?;
        let dir = std::env::var_os("TRAMAVELO_MEDIA_FIXTURE_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| dir.0.clone());
        fs::create_dir_all(&dir)?;
        let wave = dir.join("fixture.wav");
        let mut wav = hound::WavWriter::create(
            &wave,
            hound::WavSpec {
                channels: 1,
                sample_rate: 48_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )?;
        for j in 0..48_000 {
            let sample = if (24_000..28_800).contains(&j) {
                (16_000.0 * (2.0 * std::f64::consts::PI * 1000.0 * (j as f64) / 48_000.0).sin())
                    as i16
            } else {
                0
            };
            wav.write_sample(sample)?;
        }
        wav.finalize()?;
        let s = Settings {
            width: 720,
            height: 1280,
            fps: 30,
            count: 30,
        };
        let rgb = |i| {
            let mut res = vec![0; s.width as usize * s.height as usize * 3];
            for (j, pixel) in res.chunks_exact_mut(3).enumerate() {
                let x = j % s.width as usize;
                let y = j / s.width as usize;
                let shift = i * 12;
                if x >= 100 + shift && x < 260 + shift && (450..650).contains(&y) {
                    pixel.copy_from_slice(&[221, 188, 74]);
                } else if (y < 200) && i >= 15 {
                    pixel.copy_from_slice(&[230, 230, 230]);
                } else {
                    pixel.copy_from_slice(&[24, 44, 68]);
                }
            }
            Ok(res)
        };
        let silent = dir.join("silent.mp4");
        write_mp4(&silent, s, None, rgb)?;
        let with_audio = dir.join("with-aac.mp4");
        write_mp4(&with_audio, s, Some(&wave), rgb)?;
        let clip = dir.join("selected.rgb");
        assert_eq!(inspect_clip(&with_audio, s.width, s.height, s.fps)?, 30);
        decode_clip(&with_audio, &clip, s.width, s.height, s.fps, 15, 2)?;
        let pixels = fs::read(&clip)?;
        assert_eq!(pixels.len(), s.width as usize * s.height as usize * 3 * 2);
        assert!(pixels[..3].iter().all(|&p| p > 220));
        Ok(())
    }
}

use super::{ensure, R};
use hound::{SampleFormat, WavReader, WavWriter};
use serde_json::{json, Value};
use std::{fs, path::Path};

pub(super) fn excerpt(
    input: &Path,
    output: &Path,
    first: usize,
    end: usize,
    source_fps: u32,
) -> R<Value> {
    let metadata = fs::metadata(input)?;
    ensure(
        metadata.is_file() && metadata.len() <= 512 * 1024 * 1024,
        "draft audio must be a regular WAV under 512 MiB",
    )?;
    let mut r = WavReader::open(input)?;
    let format = r.spec();
    ensure(
        matches!(format.channels, 1 | 2)
            && matches!(format.sample_rate, 44_100 | 48_000)
            && format.sample_format == SampleFormat::Int
            && matches!(format.bits_per_sample, 16 | 24 | 32),
        "draft audio needs mono/stereo 16/24/32-bit integer PCM WAV at 44.1/48 kHz",
    )?;
    let sample_at =
        |frame| ((frame as u64) * u64::from(format.sample_rate) / u64::from(source_fps)) as u32;
    let (start, last) = (sample_at(first), sample_at(end));
    let duration = r.duration();
    let usable = duration.min(last).saturating_sub(start);
    let pad = (last - start).saturating_sub(usable);
    ensure(pad <= 1, "draft audio does not reach the selected interval")?;
    r.seek(start.min(duration))?;
    let mut w = WavWriter::create(output, format)?;
    let count = usable as usize * usize::from(format.channels);
    let zeroes = pad as usize * usize::from(format.channels);
    let mut data = r.samples::<i32>();
    for _ in 0..count {
        w.write_sample(data.next().ok_or("truncated PCM draft audio")??)?;
    }
    for _ in 0..zeroes {
        w.write_sample(0i32)?;
    }
    w.finalize()?;
    Ok(
        json!({"file":"draft-audio.wav","sample_rate":format.sample_rate,"channels":format.channels,"source_start_sample":start,"source_end_sample_exclusive":last,"samples":last-start,"padded_samples":pad}),
    )
}

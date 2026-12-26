//! Temporary external media backend, separate from deterministic timeline composition.
use super::{ensure, video, R};
use serde_json::Value;
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
    process::{Command, Stdio},
};

fn checked(cmd: &mut Command, context: &str) -> R<()> {
    let status = cmd.status().map_err(|e| format!("{context}: {e}"))?;
    ensure(status.success(), format!("{context}: {status}"))
}

fn probe(path: &Path, format: &str, args: &[&str]) -> R<Value> {
    let mut cmd = video::media_command("ffprobe")?;
    cmd.args(["-v", "error", "-protocol_whitelist", "file", "-f", format]);
    if format == "mov" {
        cmd.args(["-enable_drefs", "0", "-use_absolute_path", "0"]);
    }
    let mut child = cmd
        .args(args)
        .args(["-of", "json", "-i"])
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| format!("timeline media requires ffprobe on PATH: {e}"))?;
    let mut bytes = Vec::new();
    let result = child
        .stdout
        .take()
        .unwrap()
        .take((2 << 20) + 1)
        .read_to_end(&mut bytes);
    if result.is_err() || bytes.len() > 2 << 20 {
        let _ = child.kill();
        let _ = child.wait();
        result?;
        return Err("timeline media metadata exceeds its byte budget".into());
    }
    ensure(
        child.wait()?.success(),
        format!("could not inspect {}", path.display()),
    )?;
    Ok(serde_json::from_slice(&bytes)?)
}

fn rational(v: &Value) -> Option<(i64, i64)> {
    let (a, b) = v.as_str()?.split_once('/')?;
    let (a, b): (i64, i64) = (a.parse().ok()?, b.parse().ok()?);
    (a > 0 && b > 0).then_some((a, b))
}

pub(super) fn video_frames(path: &Path, width: u32, height: u32, fps: u32) -> R<usize> {
    let value = probe(path, "mov", &[
        "-select_streams", "v:0", "-read_intervals", "%+#10001", "-show_packets",
        "-show_entries", "stream=codec_name,width,height,time_base,nb_frames:stream_side_data=rotation:packet=pts,duration",
    ])?;
    let s = &value["streams"][0];
    ensure(
        s["codec_name"] == "h264" && s["width"] == width && s["height"] == height,
        format!(
            "{}: expected an H.264 MP4 at {width}x{height}",
            path.display()
        ),
    )?;
    ensure(
        !s["side_data_list"].as_array().is_some_and(|data| {
            data.iter()
                .any(|v| v["rotation"].as_i64().is_some_and(|r| r != 0))
        }),
        "rotated MP4 inputs are not supported",
    )?;
    let count: usize = s["nb_frames"]
        .as_str()
        .ok_or("MP4 frame count unavailable")?
        .parse()?;
    ensure(
        (1..=10_000).contains(&count),
        "MP4 frame count must be 1..=10000",
    )?;
    let (n, d) = rational(&s["time_base"]).ok_or("MP4 time base unavailable")?;
    let mut pts = value["packets"]
        .as_array()
        .ok_or("MP4 timestamps unavailable")?
        .iter()
        .map(|p| {
            let pts = p["pts"].as_i64().ok_or("MP4 packet missing PTS")?;
            let duration = p["duration"]
                .as_i64()
                .ok_or("MP4 packet missing duration")?;
            if i128::from(duration) * i128::from(n) * i128::from(fps) != i128::from(d) {
                return Err("MP4 packet duration disagrees with the project FPS");
            }
            Ok(pts)
        })
        .collect::<Result<Vec<_>, _>>()?;
    pts.sort_unstable();
    ensure(
        pts.len() == count
            && pts.windows(2).all(|v| {
                (i128::from(v[1]) - i128::from(v[0])) * i128::from(n) * i128::from(fps)
                    == i128::from(d)
            }),
        "MP4 must have consecutive constant-frame-rate timestamps matching project FPS",
    )?;
    Ok(count)
}

pub(super) fn decode(
    path: &Path,
    out: &Path,
    start: usize,
    count: usize,
    frame_bytes: u64,
) -> R<()> {
    let mut cmd = video::media_command("ffmpeg")?;
    checked(
        cmd.args([
            "-nostdin",
            "-v",
            "error",
            "-xerror",
            "-n",
            "-protocol_whitelist",
            "file",
            "-f",
            "mov",
            "-enable_drefs",
            "0",
            "-use_absolute_path",
            "0",
            "-noautorotate",
            "-i",
        ])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-an",
            "-sn",
            "-dn",
            "-vf",
            &format!("trim=start_frame={start}:end_frame={}", start + count),
            "-frames:v",
            &count.to_string(),
            "-fps_mode",
            "passthrough",
            "-pix_fmt",
            "rgb24",
            "-threads:v",
            "1",
            "-f",
            "rawvideo",
        ])
        .arg(out),
        "timeline MP4 decode requires FFmpeg on PATH",
    )?;
    ensure(
        out.metadata()?.len() == count as u64 * frame_bytes,
        "decoded MP4 frame sizes/count do not match the timeline",
    )
}

pub(super) fn read_rgb(path: &Path, index: usize, frame_bytes: usize) -> R<Vec<u8>> {
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(index as u64 * frame_bytes as u64))?;
    let mut bytes = vec![0; frame_bytes];
    file.read_exact(&mut bytes)?;
    Ok(bytes)
}

pub(super) fn audio(path: &Path, frames: usize, fps: u32) -> R<()> {
    let file = File::open(path)?;
    let meta = file.metadata()?;
    ensure(
        meta.is_file() && meta.len() <= 256 << 20,
        "timeline requires a regular PCM WAV up to 256 MiB",
    )?;
    let mut reader = hound::WavReader::new(std::io::BufReader::new(file))?;
    let spec = reader.spec();
    let n = reader.duration();
    ensure(
        spec.sample_format == hound::SampleFormat::Int
            && matches!(spec.bits_per_sample, 16 | 24 | 32)
            && matches!(spec.channels, 1 | 2)
            && matches!(spec.sample_rate, 44_100 | 48_000),
        "timeline audio must be mono/stereo PCM WAV at 44100/48000 Hz",
    )?;
    ensure(
        n > 0 && reader.len() == n * u32::from(spec.channels)
            && (i128::from(n) * i128::from(fps) - frames as i128 * i128::from(spec.sample_rate)).abs() <= i128::from(fps),
        "timeline audio duration must match the project within one PCM sample; supply a prepared mix",
    )?;
    reader.seek(n - 1)?;
    let mut samples = reader.samples::<i32>();
    for _ in 0..spec.channels {
        samples.next().ok_or("truncated timeline WAV")??;
    }
    Ok(())
}

pub(super) fn verify_export(path: &Path, frames: usize, fps: u32, audio: bool) -> R<()> {
    let info = probe(
        path,
        "mov",
        &[
            "-select_streams",
            "a:0",
            "-show_entries",
            "stream=codec_name,start_time,duration",
        ],
    )?;
    let streams = info["streams"]
        .as_array()
        .ok_or("export audio stream metadata unavailable")?;
    ensure(
        streams.len() == usize::from(audio),
        "export audio stream does not match the timeline",
    )?;
    if audio {
        let s = &streams[0];
        let read = |key: &str| {
            s[key]
                .as_str()
                .and_then(|v| v.parse::<f64>().ok())
                .filter(|v| v.is_finite())
        };
        let tolerance = (1. / f64::from(fps)).min(0.05);
        ensure(
            s["codec_name"] == "aac"
                && read("start_time").is_some_and(|v| v.abs() <= tolerance)
                && read("duration")
                    .is_some_and(|v| (v - frames as f64 / f64::from(fps)).abs() <= tolerance),
            "export AAC start/duration disagrees with the timeline",
        )?;
    }
    checked(
        video::media_command("ffmpeg")?
            .args([
                "-nostdin",
                "-v",
                "error",
                "-xerror",
                "-protocol_whitelist",
                "file",
                "-f",
                "mov",
                "-enable_drefs",
                "0",
                "-i",
            ])
            .arg(path)
            .args(["-map", "0:v:0", "-map", "0:a:0?", "-f", "null", "-"]),
        "timeline MP4 full decode failed",
    )
}

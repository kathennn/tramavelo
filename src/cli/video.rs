//! Validate a frame sequence before FFmpeg, then verify the staged MP4 before publishing it.
use super::{atomic, ms, sequence, size, MediaBackend, Opt, R};
use serde_json::{json, Value};
use std::{
    fs,
    io::{self, BufRead, BufReader},
    path::Path,
    process::{Command, Stdio},
    time::Instant,
};

fn last_number(dir: &Path, start: usize) -> R<usize> {
    let mut last = None;
    for entry in fs::read_dir(dir)? {
        let name = entry?.file_name();
        let Some(digits) = name
            .to_str()
            .and_then(|s| s.strip_prefix("frame-"))
            .and_then(|s| s.strip_suffix(".png"))
        else {
            continue;
        };
        if digits.len() != 6 || !digits.bytes().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let i: usize = digits.parse()?;
        if i >= start {
            last = Some(last.map_or(i, |j: usize| j.max(i)));
        }
    }
    last.ok_or_else(|| format!("no input PNGs at or after frame-{start:06}.png").into())
}

fn progress(on: bool, stage: &str, done: usize, total: usize) {
    if on {
        eprintln!(
            "{}",
            json!({"stage":stage,"frames_done":done,"frames_total":total})
        );
    }
}

/// Filter chain that turns the full-range sRGB PNG sequence into limited-range
/// BT.709 yuv420p, keeping any earlier filter (burned-in subtitles) first.
///
/// `setparams` carries the tags on the frames themselves; without it the MP4
/// muxer writes the matrix and range but leaves primaries and transfer as
/// unknown, and a player then guesses a matrix and shifts every colour.
fn colour_chain(filter: Option<&str>) -> String {
    let colour = "scale=in_range=full:out_range=tv:in_color_matrix=bt709:out_color_matrix=bt709,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv";
    match filter {
        Some(filter) => format!("{filter},{colour}"),
        None => colour.to_owned(),
    }
}

pub(super) fn media_command(name: &str) -> R<Command> {
    if std::env::var_os("TRAMAVELO_DESKTOP_MEDIA").is_some() {
        let key = if name == "ffmpeg" {
            "TRAMAVELO_DESKTOP_FFMPEG"
        } else {
            "TRAMAVELO_DESKTOP_FFPROBE"
        };
        let bin = std::env::var_os(key)
            .ok_or_else(|| system_error(name, io::ErrorKind::NotFound.into()))?;
        if !Path::new(&bin).is_absolute() {
            return Err(format!("desktop requires an absolute path for {name}").into());
        }
        return Ok(Command::new(bin));
    }
    Ok(Command::new(name))
}

fn system_error(bin: &str, e: io::Error) -> Box<dyn std::error::Error> {
    if e.kind() == io::ErrorKind::NotFound {
        format!("{bin} not found on PATH; install FFmpeg with ffprobe for MP4 export (PNG frames are unchanged)").into()
    } else {
        e.into()
    }
}

fn rate(s: &str) -> Option<f64> {
    let (a, b) = s.split_once('/')?;
    let f = a.parse::<f64>().ok()? / b.parse::<f64>().ok()?;
    f.is_finite().then_some(f)
}

fn verify_mp4(path: &Path, width: usize, height: usize, fps: f32, count: usize) -> R<f64> {
    let out = media_command("ffprobe")?
        .args([
            "-v",
            "error",
            "-select_streams",
            "v:0",
            "-show_entries",
            "stream=codec_name,pix_fmt,width,height,avg_frame_rate,nb_frames,duration",
            "-of",
            "json",
        ])
        .arg(path)
        .output()
        .map_err(|e| system_error("ffprobe", e))?;
    if !out.status.success() {
        return Err(format!(
            "ffprobe could not verify staged MP4: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        )
        .into());
    }
    let info: Value = serde_json::from_slice(&out.stdout)?;
    let video = &info["streams"][0];
    let actual_fps = video["avg_frame_rate"].as_str().and_then(rate);
    let actual_count = video["nb_frames"]
        .as_str()
        .and_then(|v| v.parse::<usize>().ok());
    let duration = video["duration"]
        .as_str()
        .and_then(|v| v.parse::<f64>().ok())
        .filter(|v| v.is_finite() && *v > 0.);
    let expected_duration = count as f64 / f64::from(fps);
    if video["codec_name"] != "h264"
        || video["pix_fmt"] != "yuv420p"
        || video["width"].as_u64() != Some(width as u64)
        || video["height"].as_u64() != Some(height as u64)
        || actual_count != Some(count)
        || !actual_fps.is_some_and(|v| (v - f64::from(fps)).abs() < 0.001)
        || !duration.is_some_and(|v| (v - expected_duration).abs() < 0.5 / f64::from(fps))
    {
        return Err(format!("staged MP4 does not match {width}x{height}, {count} frames at {fps} fps, H.264/yuv420p: {video}").into());
    }
    Ok(duration.unwrap())
}

fn encode(c: &mut Command, show: bool, total: usize, cancel: Option<&Path>) -> R<()> {
    if let Some(marker) = cancel {
        let mut child = c.spawn().map_err(|e| system_error("ffmpeg", e))?;
        loop {
            if marker.exists() {
                let _ = child.kill();
                child.wait()?;
                return Err("timeline export cancelled".into());
            }
            if let Some(status) = child.try_wait()? {
                return if status.success() {
                    Ok(())
                } else {
                    Err(format!("FFmpeg failed with {status}").into())
                };
            }
            std::thread::sleep(std::time::Duration::from_millis(30));
        }
    }
    if !show {
        let status = c.status().map_err(|e| system_error("ffmpeg", e))?;
        return if status.success() {
            Ok(())
        } else {
            Err(format!("FFmpeg failed with {status}; check the error above for the encoder or input that failed").into())
        };
    }
    let mut child = c
        .args(["-progress", "pipe:1", "-nostats"])
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|e| system_error("ffmpeg", e))?;
    let mut frames = 0;
    let stream: io::Result<()> = (|| {
        for line in BufReader::new(child.stdout.take().expect("requested progress pipe")).lines() {
            let line = line?;
            if let Some(value) = line.strip_prefix("frame=") {
                frames = value.trim().parse::<usize>().unwrap_or(frames).min(total);
            } else if line.starts_with("progress=") {
                progress(true, "encode", frames, total);
            }
        }
        Ok(())
    })();
    if stream.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    stream?;
    if !status.success() {
        return Err(format!("FFmpeg failed with {status}; check the error above for the encoder or input that failed").into());
    }
    Ok(())
}

fn reject_alias(output: &Path, input: &Path) -> R<()> {
    if let Ok(current) = fs::canonicalize(output) {
        let same = current == input;
        #[cfg(unix)]
        let same = {
            use std::os::unix::fs::MetadataExt;
            let a = fs::metadata(&current)?;
            let b = fs::metadata(input)?;
            same || (a.dev() == b.dev() && a.ino() == b.ino())
        };
        if same {
            return Err(format!("MP4 output aliases input {}", input.display()).into());
        }
    }
    Ok(())
}

pub(super) fn run(root: &Path, o: &Opt<'_>) -> R<()> {
    run_inner(root, o, true, None)
}

pub(super) fn run_silent(root: &Path, o: &Opt<'_>, cancel: Option<&Path>) -> R<()> {
    run_inner(root, o, false, cancel)
}

fn run_inner(root: &Path, o: &Opt<'_>, report: bool, cancel: Option<&Path>) -> R<()> {
    let total_time = Instant::now();
    let json = o.json()?;
    let backend = MediaBackend::parse(o)?;
    if backend != MediaBackend::Ffmpeg && o.has("subtitles") {
        return Err(
            "--subtitles is not supported with experimental --media native; use --media ffmpeg"
                .into(),
        );
    }
    let show = match o.get("progress") {
        None => false,
        Some("jsonl") => true,
        _ => return Err("--progress must be jsonl".into()),
    };
    let out = Path::new(o.get("output").ok_or("video requires --output FILE.mp4")?);
    if out.extension().and_then(|s| s.to_str()) != Some("mp4") {
        return Err("output must use .mp4".into());
    }
    if o.get("codec").unwrap_or("h264") != "h264" {
        return Err("unsupported --codec; use h264".into());
    }
    if !o.has("overwrite") && sequence::exists(out)? {
        return Err("MP4 output exists (use --overwrite)".into());
    }
    let dir = fs::canonicalize(root)?;
    if !dir.is_dir() {
        return Err("video input must be a frame directory".into());
    }
    let manifest = if o.has("manifest") || sequence::exists(&dir.join(sequence::MANIFEST))? {
        Some(sequence::Sequence::open(&dir)?)
    } else {
        None
    };
    let manifest_range = manifest.as_ref().map(|m| m.spec.range()).transpose()?;
    let expected_fps = manifest.as_ref().map(|m| m.spec.settings.fps);
    let fps = o.val("fps", expected_fps.unwrap_or(24.0))?;
    if !fps.is_finite() || !(1.0..=240.0).contains(&fps) {
        return Err("video --fps must be 1..240".into());
    }
    if expected_fps.is_some_and(|f| f != fps) {
        return Err("video FPS disagrees with render manifest; use its recorded FPS".into());
    }
    let start = o.val("start", manifest_range.map_or(0, |r| r[0]))?;
    if start > 999_999 {
        return Err("invalid video start (max 999999)".into());
    }
    let count = if let Some(x) = o.get("count") {
        let n = x.parse::<usize>().map_err(|_| "invalid video --count")?;
        if n == 0 {
            return Err("video --count must be positive".into());
        }
        n
    } else {
        let last = match manifest_range {
            Some([_, b]) => b,
            None => last_number(&dir, start)?,
        };
        if last < start {
            return Err("video start is outside the recorded frame range".into());
        }
        last - start + 1
    };
    if count > 10_000 || count > 1_000_000 - start {
        return Err("invalid video frame range (max 10,000 frames; index <= 999999)".into());
    }
    let last = start + count - 1;
    if let Some([a, b]) = manifest_range {
        if start < a || last > b {
            return Err("video range is outside the render manifest; render those frames in a matching directory first".into());
        }
    }
    let requested = o.get("size").map(size).transpose()?;
    let manifest_size = manifest
        .as_ref()
        .map(|m| (m.spec.settings.width, m.spec.settings.height));
    if let (Some(a), Some(b)) = (requested, manifest_size) {
        if a != b {
            return Err(
                "video --size disagrees with render manifest; it verifies dimensions, not rescales"
                    .into(),
            );
        }
    }
    let mut dimensions = manifest_size.or(requested);
    progress(show, "preflight", 0, count);
    for i in start..=last {
        let path = sequence::frame_path(&dir, i);
        let name = path.file_name().unwrap().to_string_lossy();
        if !sequence::exists(&path)? {
            return Err(format!(
                "missing input PNG {name}; finish the render or select a complete frame range"
            )
            .into());
        }
        if let Some(s) = &manifest {
            if !s.verified(i)? {
                return Err(format!("missing input PNG {name}; resume the render").into());
            }
        }
        let (w, h) = sequence::validate_png(&path, manifest.is_none()).map_err(|e| {
            format!("invalid input PNG {name}: {e}; regenerate the frame before encoding")
        })?;
        let wanted = dimensions.get_or_insert((w, h));
        if *wanted != (w, h) {
            return Err(format!("input PNG {name} is {w}x{h}, expected {}x{}; render the whole range at the same size",wanted.0,wanted.1).into());
        }
        if (i - start + 1) % 100 == 0 || i == last {
            progress(show, "preflight", i - start + 1, count);
        }
    }
    let (w, h) = dimensions.expect("nonempty checked range");
    if w % 2 != 0 || h % 2 != 0 {
        return Err(format!(
            "H.264/yuv420p requires even dimensions; render even-sized PNGs instead of {w}x{h}"
        )
        .into());
    }
    let audio = o.get("audio").map(fs::canonicalize).transpose()?;
    let subtitles = o.get("subtitles").map(fs::canonicalize).transpose()?;
    if o.has("overwrite") && sequence::exists(out)? {
        for input in audio.iter().chain(subtitles.iter()) {
            reject_alias(out, input)?;
        }
        if let Some(target) = fs::canonicalize(out)
            .ok()
            .filter(|path| path.starts_with(&dir))
        {
            for i in start..=last {
                if sequence::frame_path(&dir, i) == target {
                    return Err("MP4 output aliases an input PNG".into());
                }
            }
        }
    }
    let filter = subtitles
        .as_ref()
        .map(|s| -> R<String> {
            let text = s.to_str().ok_or("subtitle filename must be UTF-8")?;
            if text.contains(['\'', ':', ',', '[', ']', '\\', ';']) {
                return Err(
                    "subtitle filename contains a filter control character; rename it first".into(),
                );
            }
            Ok(format!("subtitles='{text}'"))
        })
        .transpose()?;
    let preflight_ms = ms(total_time);
    if let Some(p) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(p)?;
    }
    let (mut encode_ms, mut verify_ms, mut duration) = (0., 0., 0.);
    atomic(out, o.has("overwrite"), |tmp| {
        let tmp = fs::canonicalize(tmp)?;
        #[cfg(feature = "native-media")]
        if backend == MediaBackend::Native {
            if fps.fract() != 0. || fps > 120. {
                return Err("experimental --media native requires integer FPS in 1..=120".into());
            }
            progress(show, "encode", 0, count);
            let result = super::native_media::write_mp4(
                &tmp,
                super::native_media::Settings {
                    width: u32::try_from(w)?,
                    height: u32::try_from(h)?,
                    fps: fps as u32,
                    count,
                },
                audio.as_deref(),
                |i| {
                    let data = super::timeline::png_rgb(
                        &sequence::frame_path(&dir, start + i),
                        w as u32,
                        h as u32,
                    )?;
                    if (i + 1) % 100 == 0 || i + 1 == count {
                        progress(show, "encode", i + 1, count);
                    }
                    Ok(data)
                },
            )?;
            (encode_ms, verify_ms, duration) =
                (result.encode_ms, result.verify_ms, result.duration);
            return Ok(());
        }
        let mut c = media_command("ffmpeg")?;
        // Only the known basename is an FFmpeg image-sequence pattern. User paths
        // with percent signs or spaces stay literal as the working directory.
        c.current_dir(&dir).args([
            "-nostdin",
            "-xerror",
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-framerate",
            &fps.to_string(),
            "-start_number",
            &start.to_string(),
            "-start_number_range",
            "1",
            "-i",
            "frame-%06d.png",
        ]);
        if let Some(path) = &audio {
            c.arg("-i")
                .arg(path)
                .args(["-map", "0:v:0", "-map", "1:a:0", "-c:a", "aac"]);
        } else {
            c.arg("-an");
        }
        // The PNG sequence is full-range sRGB. Convert it to limited-range
        // BT.709 explicitly and tag the stream, so a player does not guess a
        // matrix: an untagged yuv420p stream decodes with the wrong colours.
        let chain = colour_chain(filter.as_deref());
        c.args(["-vf", &chain]);
        c.args([
            "-colorspace",
            "bt709",
            "-color_primaries",
            "bt709",
            "-color_trc",
            "bt709",
            "-color_range",
            "tv",
        ]);
        c.args([
            "-frames:v",
            &count.to_string(),
            "-t",
            &format!("{:.9}", count as f64 / f64::from(fps)),
            "-c:v",
            "libx264",
            "-preset",
            "veryfast",
            "-crf",
            "18",
            "-pix_fmt",
            "yuv420p",
            "-movflags",
            "+faststart",
            "-f",
            "mp4",
        ])
        .arg(&tmp);
        progress(show, "encode", 0, count);
        let started = Instant::now();
        encode(&mut c, show, count, cancel)?;
        encode_ms = ms(started);
        let check = Instant::now();
        duration = verify_mp4(&tmp, w, h, fps, count)?;
        verify_ms = ms(check);
        Ok(())
    })?;
    progress(show, "verified", count, count);
    if !report {
        return Ok(());
    }
    if json {
        println!(
            "{}",
            json!({"command":"video","media_backend":backend.name(),"output":out,"manifest_verified":manifest.is_some(),"preflight_ms":preflight_ms,
            "encode_ms":encode_ms,"verify_ms":verify_ms,"total_ms":ms(total_time),"fps":fps,"count":count,"frame_first":start,"frame_last":last,
            "width":w,"height":h,"codec":"h264","pixel_format":"yuv420p","duration_seconds":duration})
        );
    } else {
        println!("{}: {count} frames, {w}x{h}, {fps} fps, H.264, {duration:.3} s ({}; verified; {:.3} s encode)",out.display(),backend.name(),encode_ms*0.001);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::colour_chain;

    #[test]
    fn the_colour_chain_converts_and_tags_the_stream() {
        let chain = colour_chain(None);
        for part in [
            "in_range=full",
            "out_range=tv",
            "out_color_matrix=bt709",
            "format=yuv420p",
            "color_primaries=bt709",
            "color_trc=bt709",
        ] {
            assert!(chain.contains(part), "{part} missing from {chain}");
        }
    }

    #[test]
    fn burned_in_subtitles_run_before_the_colour_conversion() {
        let chain = colour_chain(Some("subtitles='captions.srt'"));
        assert!(chain.starts_with("subtitles='captions.srt',"), "{chain}");
        assert!(chain.ends_with("range=tv"), "{chain}");
    }
}

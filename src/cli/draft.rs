//! Review-only frames sampled from the unmodified project clock.
mod audio;
use super::{atomic, sequence, Opt, R};
use imgdec::{imageops, RgbImage};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::BTreeSet,
    fs,
    io::Read,
    path::{Path, PathBuf},
    time::Instant,
};
use tramavelo::render;

pub(super) const OPTIONS: &[&str] = &[
    "output",
    "size",
    "fps",
    "start",
    "count",
    "safe-area",
    "checkpoints",
    "format",
    "progress",
    "media",
];
pub(super) const HELP:&str="  --output NEW_DIR --size WxH and/or --fps N
  [--start PROJECT_FRAME] [--count PROJECT_FRAMES]
  [--safe-area LEFT,TOP,RIGHT,BOTTOM] [--checkpoints REVIEW.json]
  [--format json] [--progress jsonl]
The safe areas are percentage insets, not pixels. Drafts are PNG frames with optional aligned PCM audio.
";
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Checkpoint {
    name: String,
    frame: usize,
}
pub(super) struct Plan {
    source: [u32; 2],
    dims: [u32; 2],
    fps: u32,
    source_fps: u32,
    pub first: usize,
    pub end: usize,
    pub samples: Vec<usize>,
    safe: Option<[f32; 4]>,
    points: Vec<Checkpoint>,
    output: PathBuf,
    json: bool,
    progress: bool,
}
fn ensure(ok: bool, e: impl Into<String>) -> R<()> {
    if ok {
        Ok(())
    } else {
        Err(e.into().into())
    }
}
impl Plan {
    pub fn new(opt: &Opt<'_>, source: [u32; 2], source_fps: u32, total: usize) -> R<Self> {
        let output = PathBuf::from(opt.get("output").ok_or("draft requires --output NEW_DIR")?);
        ensure(
            !sequence::exists(&output)?,
            "draft output already exists; choose a new directory",
        )?;
        let dims = if let Some(size) = opt.get("size") {
            let (w, h) = size.split_once('x').ok_or("draft size must be WxH")?;
            [w.parse::<u32>()?, h.parse::<u32>()?]
        } else {
            source
        };
        let fps = opt.val("fps", source_fps)?;
        ensure(
            (1..=source_fps).contains(&fps),
            "draft FPS must be 1..=project FPS",
        )?;
        ensure(dims.iter().zip(source).all(|(&d,s)|(2..=s).contains(&d))&&u64::from(dims[0])*u64::from(source[1])==u64::from(dims[1])*u64::from(source[0]),"draft dimensions must be at least 2 pixels, no larger than the source, and retain the exact aspect ratio")?;
        ensure(
            dims != source || fps < source_fps,
            "draft requires a lower resolution or FPS than the project",
        )?;
        let first = opt.val("start", 0usize)?;
        let count = opt.val("count", total.saturating_sub(first))?;
        let end = first.checked_add(count).ok_or("draft range overflow")?;
        ensure(
            first < end && end <= total,
            "draft range is empty or outside the project",
        )?;
        let n = ((count as u64) * u64::from(fps)).div_ceil(u64::from(source_fps)) as usize;
        let samples = (0..n)
            .map(|i| first + (i as u64 * u64::from(source_fps) / u64::from(fps)) as usize)
            .collect();
        let safe = opt
            .get("safe-area")
            .map(|s| -> R<[f32; 4]> {
                let vals = s
                    .split(',')
                    .map(str::parse::<f32>)
                    .collect::<Result<Vec<_>, _>>()?;
                let sides: [f32; 4] = vals
                    .try_into()
                    .map_err(|_| "safe area needs four comma-separated percentage insets")?;
                ensure(
                    sides.iter().all(|&n| (0. ..=45.).contains(&n))
                        && sides[0] + sides[2] < 90.
                        && sides[1] + sides[3] < 90.,
                    "safe-area insets must be 0..45 percent and leave a visible interior",
                )?;
                Ok(sides)
            })
            .transpose()?;
        let points = opt
            .get("checkpoints")
            .map(|x| checkpoints(Path::new(x), first, end))
            .transpose()?
            .unwrap_or_default();
        let progress = match opt.get("progress") {
            None => false,
            Some("jsonl") => true,
            _ => return Err("draft --progress must be jsonl".into()),
        };
        Ok(Self {
            source,
            dims,
            fps,
            source_fps,
            first,
            end,
            samples,
            safe,
            points,
            output,
            json: opt.json()?,
            progress,
        })
    }
    pub fn default_safe_area(&mut self, safe: Option<[f32; 4]>) {
        if self.safe.is_none() {
            self.safe = safe;
        }
    }
    pub fn checkpoint_frames(&self) -> impl Iterator<Item = usize> + '_ {
        self.points.iter().map(|p| p.frame)
    }
    pub fn begin(&self, project_kind: &str) -> R<Value> {
        fs::create_dir(&self.output)
            .map_err(|e| format!("draft requires a new output directory: {e}"))?;
        let record = json!({"schema":1,"kind":"tramavelo-draft-review","status":"incomplete","project_kind":project_kind,"output":self.output,"frames_directory":"draft-frames","frame_pattern":"draft-%06d.png","project_fps":self.source_fps,"fps":self.fps,"source_size":self.source,"size":self.dims,"start_project_frame":self.first,"end_project_frame_exclusive":self.end,"duration_seconds":(self.end-self.first) as f64/f64::from(self.source_fps),"nominal_picture_duration_seconds":self.samples.len() as f64/f64::from(self.fps),"exact_duration":{"frames":self.end-self.first,"fps":self.source_fps},"experimental":true,"sampled_project_frames":self.samples,"safe_area_percent_ltrb":self.safe,"checkpoints":[],"audio":null});
        self.write_record(&record, false)?;
        fs::create_dir(self.output.join("draft-frames"))?;
        if !self.points.is_empty() {
            fs::create_dir(self.output.join("draft-checkpoints"))?;
        }
        Ok(record)
    }
    fn write_record(&self, record: &Value, overwrite: bool) -> R<()> {
        atomic(
            &self.output.join("draft-preview.json"),
            overwrite,
            |stage| {
                let mut bytes = serde_json::to_vec_pretty(record)?;
                bytes.push(b'\n');
                fs::write(stage, bytes)?;
                Ok(())
            },
        )
    }
    fn image(&self, rgb: Vec<u8>, out: &Path) -> R<()> {
        let pixels = if self.source == self.dims {
            rgb
        } else {
            let image = RgbImage::from_raw(self.source[0], self.source[1], rgb)
                .ok_or("invalid draft source pixels")?;
            imageops::resize(
                &image,
                self.dims[0],
                self.dims[1],
                imageops::FilterType::Triangle,
            )
            .into_raw()
        };
        let mut pixels = pixels;
        if let Some(safe) = self.safe {
            guide(&mut pixels, self.dims, safe);
        }
        atomic(out, false, |staged| {
            render::save(
                staged,
                self.dims[0] as usize,
                self.dims[1] as usize,
                &pixels,
            )
        })
    }
    pub fn first(&self, pixels: Vec<u8>, started: Instant) -> R<f64> {
        self.image(
            pixels,
            &draft_frame_path(&self.output.join("draft-frames"), 0),
        )?;
        let elapsed = started.elapsed().as_secs_f64() * 1000.;
        if self.progress {
            eprintln!(
                "{}",
                json!({"stage":"draft_first_frame","project_frame":self.first,"elapsed_ms":elapsed,"path":draft_frame_path(&self.output.join("draft-frames"),0)})
            );
        }
        Ok(elapsed)
    }
    pub fn finish(
        &self,
        mut record: Value,
        source: impl Fn(usize) -> R<Vec<u8>>,
        audio: Option<&Path>,
        first_ms: f64,
        started: Instant,
    ) -> R<()> {
        let path = self.output.join("draft-frames");
        for (index, &frame) in self.samples.iter().enumerate().skip(1) {
            self.image(source(frame)?, &draft_frame_path(&path, index))?;
        }
        let mut points = Vec::new();
        for (ordinal, point) in self.points.iter().enumerate() {
            let file = format!("draft-checkpoints/checkpoint-{:02}.png", ordinal + 1);
            self.image(source(point.frame)?, &self.output.join(&file))?;
            points.push(json!({"name":point.name,"project_frame":point.frame,"time_seconds":point.frame as f64/f64::from(self.source_fps),"file":file}));
        }
        if let Some(audio) = audio {
            record["audio"] = self.audio(audio)?;
        }
        record["status"] = json!("complete");
        record["checkpoints"] = json!(points);
        record["time_to_first_frame_ms"] = json!(first_ms);
        record["complete_ms"] = json!(started.elapsed().as_secs_f64() * 1000.);
        self.write_record(&record, true)?;
        if self.json {
            println!("{record}");
        } else {
            println!(
                "Draft review: {} frames at {} fps in {} (not a final render)",
                self.samples.len(),
                self.fps,
                self.output.display()
            );
        }
        Ok(())
    }
    fn audio(&self, path: &Path) -> R<Value> {
        let mut report = Value::Null;
        atomic(&self.output.join("draft-audio.wav"), false, |temp| {
            report = audio::excerpt(path, temp, self.first, self.end, self.source_fps)?;
            Ok(())
        })?;
        Ok(report)
    }
}
fn checkpoints(path: &Path, first: usize, end: usize) -> R<Vec<Checkpoint>> {
    let meta = fs::metadata(path)?;
    ensure(
        meta.is_file() && meta.len() <= 32 * 1024,
        "draft checkpoint JSON must be a regular file within 32 KiB",
    )?;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(32 * 1024 + 1)
        .read_to_end(&mut bytes)?;
    ensure(bytes.len() <= 32 * 1024, "draft checkpoints exceed 32 KiB")?;
    let points: Vec<Checkpoint> = serde_json::from_slice(&bytes)?;
    ensure(points.len() <= 32, "draft supports at most 32 checkpoints")?;
    let mut names = BTreeSet::new();
    for p in &points {
        ensure(
            !p.name.trim().is_empty()
                && p.name.chars().count() <= 72
                && !p.name.chars().any(char::is_control)
                && names.insert(&p.name),
            "checkpoint names must be short, readable and unique",
        )?;
        ensure(
            (first..end).contains(&p.frame),
            format!(
                "checkpoint {:?} is outside the selected draft range",
                p.name
            ),
        )?;
    }
    Ok(points)
}
fn draft_frame_path(dir: &Path, frame: usize) -> PathBuf {
    dir.join(format!("draft-{frame:06}.png"))
}

pub(super) fn guide(rgb: &mut [u8], dims: [u32; 2], safe: [f32; 4]) {
    let [w, h] = dims.map(|n| n as usize);
    let edge = |p: f32, axis: usize| (p * (axis - 1) as f32 / 100.).round() as usize;
    let [left, top, right, bottom] = [
        edge(safe[0], w),
        edge(safe[1], h),
        w - 1 - edge(safe[2], w),
        h - 1 - edge(safe[3], h),
    ];
    let mut draw = |x: usize, y: usize| {
        let color = if ((x + y) / 3) % 2 == 0 {
            &[113, 243, 212]
        } else {
            &[11, 18, 35]
        };
        rgb[(y * w + x) * 3..(y * w + x) * 3 + 3].copy_from_slice(color);
    };
    for x in left..=right {
        if (x - left) % 10 < 6 {
            draw(x, top);
            draw(x, bottom);
        }
    }
    for y in top..=bottom {
        if (y - top) % 10 < 6 {
            draw(left, y);
            draw(right, y);
        }
    }
}

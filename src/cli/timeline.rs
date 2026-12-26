//! Experimental, non-destructive editing on a single integer frame timebase.
#[cfg(feature = "local-bridge")]
pub(super) mod bridge_ops;
mod layers;
mod media;

use super::{atomic, sequence, video, MediaBackend, Opt, Scratch, WorkerResult, R};
use fontdue::{
    layout::{CoordinateSystem, Layout, LayoutSettings, TextStyle},
    Font, FontSettings,
};
use rayon::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::{BufReader, Read},
    path::{Component, Path, PathBuf},
};
use tramavelo::{
    motion::{CaptionOverlay, CaptionSpec},
    presets::{Direction, ShotPreset, Transition, TransitionName},
    render,
};

const MAX_FRAMES: usize = 10_000;
const MAX_FRAME_PIXELS: u64 = 8_294_400;
const MAX_TEMP_RGB: u64 = 2 << 30;
const HELP: &str = "Experimental timeline editor
  timeline inspect PROJECT.json [--format json] [--media ffmpeg|native]
  timeline preview PROJECT.json --frame N --output still.png [--guides] [--media ffmpeg|native]
  timeline preview-range PROJECT.json --start N --count N --step N --output NEW_DIR [--media ffmpeg|native]
  timeline draft PROJECT.json --output NEW_DIR [--size WxH] [--fps N] [--media ffmpeg|native]
  timeline render PROJECT.json --output NEW_FRAME_DIR [--threads N] [--media ffmpeg|native]
  timeline export PROJECT.json --output NEW_FILE.mp4 [--threads N] [--media ffmpeg|native]
  timeline trim PROJECT.json --clip I --start SOURCE_FRAME --count N --output NEW_PROJECT.json [--media ffmpeg|native] [--drop-audio]
  timeline split PROJECT.json --clip I --at CLIP_OFFSET --output NEW_PROJECT.json [--media ffmpeg|native]
  timeline move PROJECT.json --clip I --to NEW_INDEX --output NEW_PROJECT.json [--media ffmpeg|native]
Frame and clip indices start at zero. See docs/timeline.md.
";

pub(super) fn run(args: &[String]) -> R<()> {
    let started = std::time::Instant::now();
    let action = args.first().map(String::as_str).unwrap_or("help");
    if matches!(action, "help" | "--help" | "-h") {
        print!("{HELP}");
        return Ok(());
    }
    if action == "draft"
        && args
            .get(1)
            .is_some_and(|s| matches!(s.as_str(), "help" | "--help" | "-h"))
    {
        print!("timeline draft PROJECT.json\n{}", super::draft::HELP);
        return Ok(());
    }
    let input = Path::new(
        args.get(1)
            .ok_or("timeline expects an input project JSON")?,
    );
    let (names, switches): (&[&str], &[&str]) = match action {
        "inspect" => (&["format", "media"], &[]),
        "preview" => (&["output", "frame", "media"], &["guides"]),
        "preview-range" => (&["output", "start", "count", "step", "media"], &[]),
        "draft" => (super::draft::OPTIONS, &[]),
        "render" => (&["output", "media", "threads"], &[]),
        "export" => (
            &["output", "media", "threads", "progress", "cancel-file"],
            &[],
        ),
        "trim" => (
            &["output", "clip", "start", "count", "media"],
            &["drop-audio"],
        ),
        "split" => (&["output", "clip", "at", "media"], &[]),
        "move" => (&["output", "clip", "to", "media"], &[]),
        _ => return Err(format!("unknown timeline action {action}; run timeline help").into()),
    };
    let opt = Opt::parse(&args[2..], names, switches)?;
    let backend = MediaBackend::parse(&opt)?;
    // Draft accepts its own backend-independent progress option. Export emits
    // frame progress for either the native encoder or the PNG staging pass.
    let progress = match (action, opt.get("progress")) {
        ("export", Some("jsonl")) => true,
        ("export", Some(_)) => {
            return Err("timeline export progress requires --progress jsonl".into())
        }
        _ => false,
    };
    let threads = opt.val("threads", 1usize)?;
    ensure(
        (1..=4).contains(&threads),
        "timeline --threads must be 1..4",
    )?;
    #[cfg(feature = "native-media")]
    if action == "export" && backend == MediaBackend::Native {
        ensure(threads == 1, "native timeline export requires --threads 1")?;
    }
    let path = fs::canonicalize(input)?;
    let root = path
        .parent()
        .ok_or("timeline project has no containing directory")?;
    let mut spec: Spec = serde_json::from_slice(&read_bounded(&path, 1 << 20)?)?;
    if matches!(action, "trim" | "split" | "move") {
        let i = number(&opt, "clip")?;
        edit(&mut spec, action, i, &opt)?;
        let out = output(&opt, "json")?;
        ensure(
            fs::canonicalize(parent(out))? == root,
            "edited project must stay next to the original so asset paths stay relative",
        )?;
        Project::compile(&spec, root, backend)?;
        atomic(out, false, |tmp| {
            let mut bytes = serde_json::to_vec_pretty(&spec)?;
            bytes.push(b'\n');
            Ok(fs::write(tmp, bytes)?)
        })?;
        println!("Saved edited timeline to {}", out.display());
        return Ok(());
    }
    let project = Project::compile(&spec, root, backend)?;
    match action {
        "draft" => draft(&project, &opt, started)?,
        "inspect" => {
            if opt.json()? {
                println!(
                    "{}",
                    json!({"command":"timeline","experimental":true,"media_backend":backend.name(),"schema":spec.schema,"width":spec.width,"height":spec.height,"fps":spec.fps,"frames":project.total,"audio":project.audio.is_some(),"captions":project.captions.is_some(),"layers":spec.layers.len(),"safe_area_percent":spec.safe_area_percent,"clips":project.clips.iter().map(|c| json!({"source":c.spec.source,"source_start":c.spec.start,"count":c.spec.count,"timeline_start":c.at,"dissolve":c.spec.dissolve,"transition":c.spec.transition,"motion":c.spec.motion})).collect::<Vec<_>>()})
                );
            } else {
                println!(
                    "Experimental timeline: {}x{}, {} fps, {} frames",
                    spec.width, spec.height, spec.fps, project.total
                );
                for (i, clip) in project.clips.iter().enumerate() {
                    println!(
                        "{i}: {} source {}..{}, timeline {}..{}, dissolve {}",
                        clip.spec.source,
                        clip.spec.start,
                        clip.spec.start + clip.spec.count,
                        clip.at,
                        clip.at + clip.spec.count,
                        clip.spec.dissolve
                    );
                    if let Some(transition) = &clip.spec.transition {
                        println!(
                            "   incoming {:?}: {} frames (reduced motion: {})",
                            transition.name, transition.frames, transition.reduced_motion
                        );
                    }
                }
            }
        }
        "preview" => {
            let out = output(&opt, "png")?;
            let frame = number(&opt, "frame")?;
            ensure(frame < project.total, "preview frame is out of bounds")?;
            let scratch = Scratch::new(&std::env::temp_dir(), "timeline")?;
            let renderer = project.prepare(&scratch.0, frame, frame + 1)?;
            if opt.has("guides") {
                let mut rgb = renderer.rgb(frame)?;
                let safe = spec
                    .safe_area_percent
                    .unwrap_or(layers::Safe([8., 10., 8., 15.]));
                super::draft::guide(&mut rgb, [spec.width, spec.height], safe.0);
                atomic(out, false, |tmp| {
                    render::save(tmp, spec.width as usize, spec.height as usize, &rgb)
                })?;
            } else {
                renderer.save(out, frame)?;
            }
            println!("Saved timeline frame {frame} to {}", out.display());
        }
        "preview-range" => {
            let first = number(&opt, "start")?;
            let count = number(&opt, "count")?;
            let step = number(&opt, "step")?;
            let end = first.checked_add(count).ok_or("preview range overflow")?;
            ensure(
                (1..=count).contains(&step)
                    && end <= project.total
                    && count <= 4 * spec.fps as usize
                    && count.div_ceil(step) <= 48,
                "preview needs an in-bounds range of at most four seconds and 48 sampled frames",
            )?;
            let out = Path::new(
                opt.get("output")
                    .ok_or("preview-range requires --output NEW_DIR")?,
            );
            let scratch = Scratch::new(&std::env::temp_dir(), "timeline-preview-range")?;
            let renderer = project.prepare(&scratch.0, first, end)?;
            fs::create_dir(out)
                .map_err(|e| format!("preview-range requires a new output directory: {e}"))?;
            let width = spec.width as usize;
            let height = spec.height as usize;
            let largest = width.max(height);
            let scale = |side: usize| {
                if largest <= 384 {
                    side
                } else {
                    (side * 384usize).div_ceil(largest).max(1)
                }
            };
            let w = scale(width);
            let h = scale(height);
            for (index, frame) in (first..end).step_by(step).enumerate() {
                let pixels = renderer.rgb(frame)?;
                let rgb = if w == width && h == height {
                    pixels
                } else {
                    let image = imgdec::RgbImage::from_raw(spec.width, spec.height, pixels)
                        .ok_or("invalid preview source pixels")?;
                    imgdec::imageops::resize(
                        &image,
                        w as u32,
                        h as u32,
                        imgdec::imageops::FilterType::Triangle,
                    )
                    .into_raw()
                };
                atomic(&sequence::frame_path(out, index), false, |tmp| {
                    render::save(tmp, w, h, &rgb)
                })?;
            }
            println!(
                "{}",
                json!({"command":"preview-range","first":first,"end":end,"step":step,"samples":count.div_ceil(step)})
            );
        }
        "render" => {
            let out = Path::new(
                opt.get("output")
                    .ok_or("timeline render requires --output NEW_FRAME_DIR")?,
            );
            let scratch = Scratch::new(&std::env::temp_dir(), "timeline")?;
            let renderer = project.prepare(&scratch.0, 0, project.total)?;
            renderer.save_all(out, threads)?;
            println!(
                "Rendered {} timeline frames to {}",
                project.total,
                out.display()
            );
        }
        "export" => {
            let out = output(&opt, "mp4")?;
            let cancel = opt.get("cancel-file").map(Path::new);
            let check_cancelled = || {
                ensure(
                    !cancel.is_some_and(Path::exists),
                    "timeline export cancelled",
                )
            };
            check_cancelled()?;
            ensure(
                !sequence::exists(out)?,
                "timeline export output already exists; choose a new file",
            )?;
            let scratch = Scratch::new(&std::env::temp_dir(), "timeline")?;
            let renderer = project.prepare(&scratch.0, 0, project.total)?;
            #[cfg(feature = "native-media")]
            if backend == MediaBackend::Native {
                atomic(out, false, |tmp| {
                    super::native_media::write_mp4_with_progress(
                        tmp,
                        project.media_settings(),
                        project.audio.as_deref(),
                        |i| {
                            check_cancelled()?;
                            renderer.rgb(i)
                        },
                        |done| {
                            if progress {
                                eprintln!(
                                    "{}",
                                    json!({"event":"encode","frames":done,"total":project.total})
                                );
                            }
                        },
                    )?;
                    check_cancelled()?;
                    Ok(())
                })?;
                println!(
                    "Exported verified timeline to {} (experimental native media)",
                    out.display()
                );
                return Ok(());
            }
            let frames = scratch.0.join("frames");
            renderer.save_all_with_progress(&frames, threads, |done| {
                check_cancelled()?;
                if progress {
                    eprintln!(
                        "{}",
                        json!({"event":"encode","frames":done,"total":project.total})
                    );
                }
                Ok(())
            })?;
            let staged = scratch.0.join("staged.mp4");
            let fps = spec.fps.to_string();
            let count = project.total.to_string();
            let dims = format!("{}x{}", spec.width, spec.height);
            let staged_str = staged
                .to_str()
                .ok_or("timeline temporary location must be UTF-8 for video")?;
            let mut flags = BTreeMap::from([
                ("output", Some(staged_str)),
                ("fps", Some(fps.as_str())),
                ("count", Some(count.as_str())),
                ("size", Some(dims.as_str())),
            ]);
            if let Some(audio) = &project.audio {
                flags.insert(
                    "audio",
                    Some(
                        audio
                            .to_str()
                            .ok_or("timeline audio path must be UTF-8 for video")?,
                    ),
                );
            }
            check_cancelled()?;
            video::run_silent(&frames, &Opt { flags }, cancel)?;
            media::verify_export(&staged, project.total, spec.fps, project.audio.is_some())?;
            check_cancelled()?;
            atomic(out, false, |tmp| {
                fs::copy(&staged, tmp)?;
                check_cancelled()?;
                Ok(())
            })?;
            println!("Exported verified timeline to {}", out.display());
        }
        _ => unreachable!(),
    }
    Ok(())
}

fn draft(project: &Project<'_>, opt: &Opt<'_>, started: std::time::Instant) -> R<()> {
    let mut plan = super::draft::Plan::new(
        opt,
        [project.width, project.height],
        project.fps,
        project.total,
    )?;
    plan.default_safe_area(project.safe_area.map(|v| v.0));
    let scratch = Scratch::new(&std::env::temp_dir(), "timeline-draft-first")?;
    let source = project.prepare(&scratch.0, plan.first, plan.first + 1)?;
    let record = plan.begin("timeline")?;
    let elapsed = plan.first(source.rgb(plan.first)?, started)?;
    drop(source);
    drop(scratch);
    // Decode only the range that review frames or named checkpoints will use.
    let mut remaining = plan
        .samples
        .iter()
        .skip(1)
        .copied()
        .chain(plan.checkpoint_frames());
    let next = remaining.next();
    let [first, end] = next
        .map(|head| {
            let (lo, hi) = remaining.fold((head, head), |(lo, hi), n| (lo.min(n), hi.max(n)));
            [lo, hi + 1]
        })
        .unwrap_or([plan.first, plan.first]);
    let scratch = Scratch::new(&std::env::temp_dir(), "timeline-draft")?;
    let renderer = project.prepare(&scratch.0, first, end)?;
    plan.finish(
        record,
        |frame| renderer.rgb(frame),
        project.audio.as_deref(),
        elapsed,
        started,
    )
}

/// Validate the no-subprocess subset that can be instantiated by catalog templates.
pub(super) fn check_template(path: &Path) -> R<()> {
    let project: Spec = serde_json::from_slice(&read_bounded(path, 1 << 20)?)?;
    ensure(project.audio.is_none() && project.sources.values().all(|s| !matches!(s, SourceSpec::Mp4 { .. })),
        "timeline templates accept local PNG picture sources only; add MP4 or audio to the created project")?;
    let root = fs::canonicalize(parent(path))?;
    Project::compile(&project, &root, MediaBackend::Ffmpeg)?;
    Ok(())
}

fn number(opt: &Opt<'_>, key: &str) -> R<usize> {
    Ok(opt
        .get(key)
        .ok_or_else(|| format!("timeline requires --{key}"))?
        .parse()
        .map_err(|_| format!("--{key} must be an unsigned integer"))?)
}
fn output<'a>(opt: &Opt<'a>, ext: &str) -> R<&'a Path> {
    let out = Path::new(opt.get("output").ok_or("timeline requires --output")?);
    ensure(
        out.extension().and_then(|x| x.to_str()) == Some(ext),
        format!("timeline output must use .{ext}"),
    )?;
    ensure(
        !sequence::exists(out)?,
        "timeline output already exists; choose a new path",
    )?;
    Ok(out)
}
fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
fn ensure(ok: bool, error: impl Into<String>) -> R<()> {
    if ok {
        Ok(())
    } else {
        Err(error.into().into())
    }
}
fn asset(root: &Path, relative: &Path, is_dir: bool) -> R<PathBuf> {
    ensure(
        relative.components().next().is_some()
            && relative
                .components()
                .all(|c| matches!(c, Component::Normal(_) | Component::CurDir)),
        "timeline assets must use relative paths without '..'",
    )?;
    let canonical = fs::canonicalize(root.join(relative))
        .map_err(|e| format!("timeline asset {}: {e}", relative.display()))?;
    ensure(
        canonical.starts_with(root)
            && if is_dir {
                canonical.is_dir()
            } else {
                canonical.is_file()
            },
        format!(
            "timeline asset {} must stay within the project and have the expected file type",
            relative.display()
        ),
    )?;
    Ok(canonical)
}
fn read_bounded(path: &Path, max: u64) -> R<Vec<u8>> {
    let file = File::open(path)?;
    let meta = file.metadata()?;
    ensure(
        meta.is_file() && meta.len() <= max,
        "timeline input must be a regular file within its byte budget",
    )?;
    let mut bytes = Vec::new();
    file.take(max + 1).read_to_end(&mut bytes)?;
    ensure(
        bytes.len() as u64 <= max,
        "timeline input exceeds its byte budget",
    )?;
    Ok(bytes)
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    schema: u32,
    width: u32,
    height: u32,
    fps: u32,
    sources: BTreeMap<String, SourceSpec>,
    clips: Vec<Clip>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    audio: Option<PathBuf>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    titles: Vec<Title>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    layers: Vec<layers::Layer>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    safe_area_percent: Option<layers::Safe>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    fonts: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    captions: Option<CaptionPlacement>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CaptionPlacement {
    x: f32,
    y: f32,
    track: CaptionSpec,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum SourceSpec {
    PngSequence { path: PathBuf, fps: u32 },
    Still { path: PathBuf },
    Mp4 { path: PathBuf },
}
#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Clip {
    source: String,
    #[serde(default)]
    start: usize,
    count: usize,
    #[serde(default)]
    dissolve: usize,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transition: Option<Transition>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    motion: Option<ShotPreset>,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Title {
    at: usize,
    count: usize,
    text: String,
    font: PathBuf,
    px: u32,
    x: u32,
    y: u32,
    color: [u8; 3],
}

fn edit(spec: &mut Spec, action: &str, i: usize, opt: &Opt<'_>) -> R<()> {
    let clip = spec.clips.get(i).ok_or("clip index out of bounds")?.clone();
    match action {
        "trim" => {
            let start = number(opt, "start")?;
            let count = number(opt, "count")?;
            ensure(
                clip.motion.is_none() || (start == clip.start && count == clip.count),
                "trim a clip before applying a named shot preset, or remove and reapply the preset",
            )?;
            ensure(
                count > 0
                    && start >= clip.start
                    && start.checked_add(count).is_some_and(|end| {
                        clip.start
                            .checked_add(clip.count)
                            .is_some_and(|old_end| end <= old_end)
                    }),
                "trim range must stay within the selected clip",
            )?;
            spec.clips[i].start = start;
            spec.clips[i].count = count;
            if opt.has("drop-audio") {
                spec.audio = None;
            }
        }
        "split" => {
            let at = number(opt, "at")?;
            ensure(clip.motion.is_none(),"split a clip before applying a named shot preset, or remove and reapply the preset")?;
            let outgoing = spec.clips.get(i + 1).map_or(0, |c| c.dissolve);
            ensure(
                at > clip.dissolve && at < clip.count.saturating_sub(outgoing) && clip.transition.as_ref().is_none_or(|t| at>=t.frames),
                "split must leave at least one frame outside each dissolve and preserve the complete named transition",
            )?;
            spec.clips[i].count = at;
            spec.clips.insert(
                i + 1,
                Clip {
                    start: clip.start.checked_add(at).ok_or("source index overflow")?,
                    count: clip.count - at,
                    dissolve: 0,
                    transition: None,
                    motion: None,
                    ..clip
                },
            );
        }
        "move" => {
            let to = number(opt, "to")?;
            ensure(to < spec.clips.len(), "destination index out of bounds")?;
            let clip = spec.clips.remove(i);
            spec.clips.insert(to, clip);
        }
        _ => unreachable!(),
    }
    Ok(())
}

struct Placed<'a> {
    spec: &'a Clip,
    at: usize,
}
enum Source {
    Pngs(BTreeMap<usize, PathBuf>),
    Still(PathBuf),
    Mp4(PathBuf),
}
struct Project<'a> {
    backend: MediaBackend,
    fps: u32,
    width: u32,
    height: u32,
    total: usize,
    clips: Vec<Placed<'a>>,
    sources: BTreeMap<&'a str, Source>,
    overlays: Vec<Overlay>,
    stack: layers::Stack,
    safe_area: Option<layers::Safe>,
    captions: Option<CaptionOverlay>,
    audio: Option<PathBuf>,
}
struct Overlay {
    start: usize,
    end: usize,
    color: [u8; 3],
    pixels: Vec<(usize, u8)>,
}

impl<'a> Project<'a> {
    fn compile(s: &'a Spec, root: &Path, backend: MediaBackend) -> R<Self> {
        ensure(s.schema == 1, "unsupported timeline schema; expected 1")?;
        ensure((2..=4096).contains(&s.width) && (2..=4096).contains(&s.height)
            && s.width % 2 == 0 && s.height % 2 == 0 && u64::from(s.width)*u64::from(s.height) <= MAX_FRAME_PIXELS
            && (1..=120).contains(&s.fps), "timeline requires even dimensions in 2..=4096 within its pixel budget, and integer FPS in 1..=120")?;
        ensure(
            (1..=256).contains(&s.clips.len())
                && (1..=128).contains(&s.sources.len())
                && s.titles.len() <= 32,
            "timeline supports 1..=256 clips, 1..=128 sources and at most 32 titles",
        )?;
        let mut total = 0usize;
        let mut clips = Vec::new();
        let mut needed = BTreeMap::<&str, BTreeSet<usize>>::new();
        for (i, c) in s.clips.iter().enumerate() {
            ensure(
                (1..=MAX_FRAMES).contains(&c.count)
                    && c.start <= 999_999
                    && c.count <= 1_000_000 - c.start,
                format!("clip {i}: invalid frame range"),
            )?;
            let out = s.clips.get(i + 1).map_or(0, |next| next.dissolve);
            ensure(
                c.dissolve < c.count
                    && out < c.count
                    && c.dissolve + out <= c.count
                    && (i > 0 || c.dissolve == 0),
                format!("clip {i}: invalid dissolve (no first-clip or three-way overlap)"),
            )?;
            if let Some(preset) = &c.transition {
                preset.validate().map_err(|e| format!("clip {i}: {e}"))?;
                ensure(i>0 && c.dissolve==0 && preset.frames<=c.count-out,
                    format!("clip {i}: named transition needs a preceding clip, cannot share an incoming dissolve, and must fit before any outgoing dissolve"))?;
            }
            if let Some(preset) = &c.motion {
                preset
                    .validate(c.count)
                    .map_err(|e| format!("clip {i}: {e}"))?;
            }
            let at = total - c.dissolve;
            total = at + c.count;
            ensure(total <= MAX_FRAMES, "timeline exceeds 10000 output frames")?;
            clips.push(Placed { spec: c, at });
            needed
                .entry(&c.source)
                .or_default()
                .extend(c.start..c.start + c.count);
        }
        let mut sources = BTreeMap::new();
        for (id, indices) in needed {
            let src = s
                .sources
                .get(id)
                .ok_or_else(|| format!("unknown timeline source {id}"))?;
            let source = match src {
                SourceSpec::Still { path } => {
                    let path = asset(root, path, false)?;
                    png_header(&path, s.width, s.height)?;
                    Source::Still(path)
                }
                SourceSpec::PngSequence { path, fps } => {
                    ensure(
                        *fps == s.fps,
                        format!("PNG source {id} FPS disagrees with timeline"),
                    )?;
                    asset(root, path, true)?;
                    let mut paths = BTreeMap::new();
                    for i in indices {
                        let file = asset(root, &path.join(format!("frame-{i:06}.png")), false)?;
                        png_header(&file, s.width, s.height)?;
                        paths.insert(i, file);
                    }
                    Source::Pngs(paths)
                }
                SourceSpec::Mp4 { path } => {
                    ensure(
                        path.extension().and_then(|x| x.to_str()) == Some("mp4"),
                        "timeline MP4 sources must use .mp4",
                    )?;
                    let path = asset(root, path, false)?;
                    let count = match backend {
                        MediaBackend::Ffmpeg => {
                            media::video_frames(&path, s.width, s.height, s.fps)
                        }
                        #[cfg(all(feature = "local-bridge", not(feature = "native-media")))]
                        MediaBackend::Scoped => Err(
                            "this local bridge build accepts PNG pictures, not MP4 sources".into(),
                        ),
                        #[cfg(feature = "native-media")]
                        MediaBackend::Native => {
                            super::native_media::inspect_clip(&path, s.width, s.height, s.fps)
                        }
                    }
                    .map_err(|e| format!("MP4 source {id} ({}): {e}", path.display()))?;
                    ensure(
                        indices.last().is_some_and(|&last| last < count),
                        format!("MP4 source {id} range exceeds its {count} frames"),
                    )?;
                    Source::Mp4(path)
                }
            };
            sources.insert(id, source);
        }
        let dims = [s.width, s.height];
        let safe = s
            .safe_area_percent
            .unwrap_or(layers::Safe([0.; 4]))
            .area(dims)?;
        let stack = layers::Stack::compile(&s.layers, root, dims, total, safe)?;
        let mut pixels = 0usize;
        let overlays = s
            .titles
            .iter()
            .map(|t| {
                let overlay = Overlay::compile(t, root, s.width, s.height, total)?;
                ensure(
                    s.safe_area_percent.is_none()
                        || overlay
                            .pixels
                            .iter()
                            .all(|(at, _)| safe.has_pixel(*at / 3, s.width as usize)),
                    "timeline title leaves the configured safe area",
                )?;
                pixels += overlay.pixels.len();
                ensure(
                    pixels <= 1_000_000,
                    "timeline titles exceed their pixel budget",
                )?;
                Ok(overlay)
            })
            .collect::<R<_>>()?;
        let captions = s
            .captions
            .as_ref()
            .map(|c| -> R<CaptionOverlay> {
                ensure(
                    (0. ..s.width as f32).contains(&c.x) && (0. ..s.height as f32).contains(&c.y),
                    "caption baseline must be inside the timeline canvas",
                )?;
                let track =
                    CaptionOverlay::load_for_canvas(root, &s.fonts, &c.track, [c.x, c.y], dims)
                        .map_err(|e| format!("timeline captions: {e}"))?;
                ensure(
                    s.safe_area_percent.is_none() || track.fits_in(safe.edges()),
                    "timeline captions leave the configured safe area",
                )?;
                Ok(track)
            })
            .transpose()?;
        let audio = s
            .audio
            .as_ref()
            .map(|p| -> R<PathBuf> {
                ensure(
                    p.extension().and_then(|x| x.to_str()) == Some("wav"),
                    "timeline audio must use .wav",
                )?;
                let p = asset(root, p, false)?;
                match backend {
                    MediaBackend::Ffmpeg => media::audio(&p, total, s.fps)?,
                    #[cfg(all(feature = "local-bridge", not(feature = "native-media")))]
                    MediaBackend::Scoped => media::audio(&p, total, s.fps)?,
                    #[cfg(feature = "native-media")]
                    MediaBackend::Native => super::native_media::inspect_audio(
                        &p,
                        super::native_media::Settings {
                            width: s.width,
                            height: s.height,
                            fps: s.fps,
                            count: total,
                        },
                    )?,
                }
                Ok(p)
            })
            .transpose()?;
        Ok(Self {
            backend,
            fps: s.fps,
            width: s.width,
            height: s.height,
            total,
            clips,
            sources,
            overlays,
            stack,
            safe_area: s.safe_area_percent,
            captions,
            audio,
        })
    }

    #[cfg(feature = "native-media")]
    fn media_settings(&self) -> super::native_media::Settings {
        super::native_media::Settings {
            width: self.width,
            height: self.height,
            fps: self.fps,
            count: self.total,
        }
    }

    fn prepare(&self, scratch: &Path, first: usize, end: usize) -> R<Renderer<'_, 'a>> {
        let size = self.width as u64 * self.height as u64 * 3;
        let mut spans = BTreeMap::<&str, (usize, usize)>::new();
        for c in &self.clips {
            if !matches!(self.sources[c.spec.source.as_str()], Source::Mp4(_)) {
                continue;
            }
            let lo = c.at.max(first);
            let hi = (c.at + c.spec.count).min(end);
            if lo >= hi {
                continue;
            }
            let start = lo - c.at + c.spec.start;
            let end = hi - c.at + c.spec.start;
            let span = spans.entry(&c.spec.source).or_insert((start, end));
            *span = (span.0.min(start), span.1.max(end));
        }
        for pair in self.clips.windows(2) {
            let [prev, now] = pair else { unreachable!() };
            let Some(preset) = &now.spec.transition else {
                continue;
            };
            if preset.reduced_motion
                || now.at >= end
                || now.at + preset.frames <= first
                || !matches!(self.sources[prev.spec.source.as_str()], Source::Mp4(_))
            {
                continue;
            }
            let tail = prev.spec.start + prev.spec.count - 1;
            let span = spans.entry(&prev.spec.source).or_insert((tail, tail + 1));
            *span = (span.0.min(tail), span.1.max(tail + 1));
        }
        let bytes: u64 = spans.values().map(|&(a, b)| (b - a) as u64 * size).sum();
        ensure(bytes <= MAX_TEMP_RGB, "timeline MP4 decode scratch would exceed 2 GiB; use shorter sources, PNG renders or preview one frame")?;
        let mut videos = BTreeMap::new();
        for (i, (id, (start, end))) in spans.into_iter().enumerate() {
            let Source::Mp4(path) = &self.sources[id] else {
                unreachable!()
            };
            let out = scratch.join(format!("clip-{i}.rgb"));
            match self.backend {
                MediaBackend::Ffmpeg => media::decode(path, &out, start, end - start, size)?,
                #[cfg(all(feature = "local-bridge", not(feature = "native-media")))]
                MediaBackend::Scoped => {
                    return Err(
                        "external media decoding is not available in this local bridge".into(),
                    )
                }
                #[cfg(feature = "native-media")]
                MediaBackend::Native => super::native_media::decode_clip(
                    path,
                    &out,
                    self.width,
                    self.height,
                    self.fps,
                    start,
                    end - start,
                )?,
            }
            videos.insert(id, (start, out));
        }
        Ok(Renderer {
            project: self,
            videos,
        })
    }
}

fn png_header(path: &Path, width: u32, height: u32) -> R<()> {
    let file = File::open(path)?;
    let meta = file.metadata()?;
    ensure(
        meta.is_file() && meta.len() <= 64 << 20,
        format!("{}: oversized or non-regular PNG", path.display()),
    )?;
    let mut decoder = png::Decoder::new(BufReader::new(file));
    let info = decoder.read_header_info()?;
    ensure(
        info.width == width && info.height == height,
        format!(
            "{}: source PNG dimensions do not match {width}x{height}",
            path.display()
        ),
    )
}
pub(super) fn png_rgb(path: &Path, width: u32, height: u32) -> R<Vec<u8>> {
    png_header(path, width, height)?;
    let mut decoder = png::Decoder::new(BufReader::new(File::open(path)?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    ensure(
        reader.info().width == width && reader.info().height == height,
        "timeline PNG dimensions changed after preflight",
    )?;
    let n = reader
        .output_buffer_size()
        .ok_or("timeline PNG output is too large")?;
    ensure(
        n <= width as usize * height as usize * 4,
        "timeline PNG decode exceeds the expected frame size",
    )?;
    let mut buf = vec![0; n];
    let result = reader.next_frame(&mut buf)?;
    let data = &buf[..result.buffer_size()];
    let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
    let black = |x: u8, a: u8| ((u16::from(x) * u16::from(a) + 127) / 255) as u8;
    match result.color_type {
        png::ColorType::Rgb => rgb.extend_from_slice(data),
        png::ColorType::Rgba => data
            .chunks_exact(4)
            .for_each(|p| rgb.extend(p[..3].iter().map(|&x| black(x, p[3])))),
        png::ColorType::Grayscale => data.iter().for_each(|&x| rgb.extend([x; 3])),
        png::ColorType::GrayscaleAlpha => data
            .chunks_exact(2)
            .for_each(|p| rgb.extend([black(p[0], p[1]); 3])),
        _ => return Err("unsupported timeline PNG color type after decode".into()),
    }
    Ok(rgb)
}

impl Overlay {
    fn compile(t: &Title, root: &Path, width: u32, height: u32, total: usize) -> R<Self> {
        let end = t.at.checked_add(t.count).ok_or("title range overflow")?;
        ensure(
            t.count > 0
                && end <= total
                && (4..=128).contains(&t.px)
                && t.x < width
                && t.y < height
                && !t.text.trim().is_empty()
                && t.text.chars().count() <= 160
                && !t.text.chars().any(char::is_control),
            "invalid timeline title text, placement, font size or frame range",
        )?;
        let font = Font::from_bytes(
            read_bounded(&asset(root, &t.font, false)?, 4 << 20)?,
            FontSettings::default(),
        )?;
        ensure(
            t.text.chars().all(|c| c == ' ' || font.has_glyph(c)),
            "timeline title font lacks a requested glyph",
        )?;
        let mut layout = Layout::new(CoordinateSystem::PositiveYDown);
        layout.reset(&LayoutSettings {
            x: t.x as f32,
            y: t.y as f32,
            ..Default::default()
        });
        layout.append(&[&font], &TextStyle::new(&t.text, t.px as f32, 0));
        let mut pixels = Vec::new();
        for glyph in layout.glyphs() {
            if glyph.width == 0 || glyph.height == 0 {
                continue;
            }
            let x = glyph.x as i32;
            let y = glyph.y as i32;
            ensure(
                x >= 0
                    && y >= 0
                    && x as usize + glyph.width <= width as usize
                    && y as usize + glyph.height <= height as usize,
                "timeline title does not fit the canvas",
            )?;
            let (_, bitmap) = font.rasterize_config(glyph.key);
            for (k, a) in bitmap.into_iter().enumerate().filter(|&(_, a)| a > 0) {
                let offset = ((y as usize + k / glyph.width) * width as usize
                    + x as usize
                    + k % glyph.width)
                    * 3;
                pixels.push((offset, a));
                ensure(
                    pixels.len() <= 1_000_000,
                    "timeline title exceeds its pixel budget",
                )?;
            }
        }
        Ok(Self {
            start: t.at,
            end,
            color: t.color,
            pixels,
        })
    }
}

struct Renderer<'p, 's> {
    project: &'p Project<'s>,
    videos: BTreeMap<&'s str, (usize, PathBuf)>,
}
impl Renderer<'_, '_> {
    fn source(&self, c: &Placed<'_>, frame: usize) -> R<Vec<u8>> {
        let p = self.project;
        let id = c.spec.source.as_str();
        let index = c.spec.start + frame - c.at;
        match &p.sources[id] {
            Source::Still(path) => png_rgb(path, p.width, p.height),
            Source::Pngs(paths) => png_rgb(&paths[&index], p.width, p.height),
            Source::Mp4(_) => {
                let (start, path) = &self.videos[id];
                media::read_rgb(
                    path,
                    index - start,
                    p.width as usize * p.height as usize * 3,
                )
            }
        }
    }
    fn picture(&self, c: &Placed<'_>, frame: usize) -> R<Vec<u8>> {
        let mut rgb = self.source(c, frame)?;
        if let Some(preset) = &c.spec.motion {
            let pose = preset.transform(frame - c.at);
            if pose != [0., 0., 1.] {
                let p = self.project;
                apply_shot(&mut rgb, [p.width as usize, p.height as usize], pose);
            }
        }
        Ok(rgb)
    }
    fn rgb(&self, frame: usize) -> R<Vec<u8>> {
        let p = self.project;
        let i = p.clips.partition_point(|c| c.at <= frame) - 1;
        let c = &p.clips[i];
        let mut pixels = self.picture(c, frame)?;
        let offset = frame - c.at;
        if offset < c.spec.dissolve {
            let old = self.picture(&p.clips[i - 1], frame)?;
            let n = c.spec.dissolve + 1;
            let k = offset + 1;
            for (a, b) in pixels.iter_mut().zip(old) {
                *a = ((usize::from(b) * (n - k) + usize::from(*a) * k + n / 2) / n) as u8;
            }
        }
        if let Some(preset) = c
            .spec
            .transition
            .as_ref()
            .filter(|t| !t.reduced_motion && offset < t.frames)
        {
            if offset + 1 != preset.frames {
                let from = self.picture(&p.clips[i - 1], c.at - 1)?;
                apply_transition(
                    &mut pixels,
                    &from,
                    [p.width as usize, p.height as usize],
                    preset,
                    offset,
                );
            }
        }
        p.stack.draw(frame, &mut pixels);
        for title in &p.overlays {
            if (title.start..title.end).contains(&frame) {
                for &(at, a) in &title.pixels {
                    for (x, c) in pixels[at..at + 3].iter_mut().zip(title.color) {
                        *x = ((u32::from(*x) * (255 - u32::from(a))
                            + u32::from(c) * u32::from(a)
                            + 127)
                            / 255) as u8;
                    }
                }
            }
        }
        if let Some(captions) = &p.captions {
            captions
                .apply(frame, p.fps, p.width, p.height, &mut pixels)
                .map_err(|e| format!("timeline captions: {e}"))?;
        }
        Ok(pixels)
    }
    fn save(&self, out: &Path, frame: usize) -> R<()> {
        let pixels = self.rgb(frame)?;
        let p = self.project;
        atomic(out, false, |tmp| {
            render::save(tmp, p.width as usize, p.height as usize, &pixels)
        })
    }
    fn save_all(&self, out: &Path, requested_threads: usize) -> R<()> {
        self.save_all_with_progress(out, requested_threads, |_| Ok(()))
    }
    fn save_all_with_progress(
        &self,
        out: &Path,
        requested_threads: usize,
        progress: impl Fn(usize) -> R<()>,
    ) -> R<()> {
        // A transition, shot transform and PNG codec can each hold a full frame.
        // Cap the estimated concurrent frame-buffer budget at 96 MiB. One
        // worker remains available at any supported resolution.
        let pixels = self.project.width as usize * self.project.height as usize;
        let max_workers = ((96 << 20) / (pixels * 12)).max(1);
        let threads = requested_threads.min(max_workers);
        let pool = (threads > 1)
            .then(|| rayon::ThreadPoolBuilder::new().num_threads(threads).build())
            .transpose()?;
        fs::create_dir(out)
            .map_err(|e| format!("timeline render requires a new output directory: {e}"))?;
        if let Some(pool) = pool {
            // Stop before the next batch on error. Collect in frame order for
            // repeatable error selection; writes in the failed batch may finish.
            for first in (0..self.project.total).step_by(threads) {
                let end = (first + threads).min(self.project.total);
                let results: Vec<WorkerResult<()>> = pool.install(|| {
                    (first..end)
                        .into_par_iter()
                        .map(|i| {
                            self.save(&sequence::frame_path(out, i), i)
                                .map_err(|e| format!("timeline frame {i}: {e}"))
                        })
                        .collect()
                });
                for (i, result) in results.into_iter().enumerate() {
                    result?;
                    progress(first + i + 1)?;
                }
            }
        } else {
            for i in 0..self.project.total {
                self.save(&sequence::frame_path(out, i), i)?;
                progress(i + 1)?;
            }
        }
        Ok(())
    }
}

fn apply_transition(
    to: &mut Vec<u8>,
    from: &[u8],
    dims: [usize; 2],
    preset: &Transition,
    offset: usize,
) {
    let t = preset.phase(offset);
    match preset.name {
        TransitionName::Dissolve => {
            let k = (t * 65535.).round() as u32;
            for (x, &prev) in to.iter_mut().zip(from) {
                *x = ((u32::from(prev) * (65535 - k) + u32::from(*x) * k + 32767) / 65535) as u8;
            }
        }
        TransitionName::DipToBlack => {
            if t < 0.5 {
                to.copy_from_slice(from);
            }
            let gain = (2. * (t - 0.5).abs() * 65535.).round() as u32;
            for x in to {
                *x = ((u32::from(*x) * gain + 32767) / 65535) as u8;
            }
        }
        TransitionName::Slide => {
            let [w, h] = dims;
            let [dx, dy] = preset.direction.unwrap_or(Direction::Left).vector();
            let shift_x = (dx * w as f32 * (1. - t)).round() as isize;
            let shift_y = (dy * h as f32 * (1. - t)).round() as isize;
            let incoming = std::mem::replace(to, from.to_vec());
            for y in 0..h {
                let sy = y as isize - shift_y;
                if !(0..h as isize).contains(&sy) {
                    continue;
                }
                let x = shift_x.max(0) as usize;
                let sx = (-shift_x).max(0) as usize;
                let width = w - x - sx;
                let src = (sy as usize * w + sx) * 3;
                let dst = (y * w + x) * 3;
                to[dst..dst + width * 3].copy_from_slice(&incoming[src..src + width * 3]);
            }
        }
    }
}

// Inverse-mapped bilinear sampling; edge extension preserves the original canvas.
fn apply_shot(rgb: &mut [u8], [w, h]: [usize; 2], [dx, dy, scale]: [f32; 3]) {
    let from = rgb.to_vec();
    let axis = |dst: usize, n: usize, delta: f32| {
        let center = (n - 1) as f32 / 2.;
        let u = ((dst as f32 - center - delta) / scale + center).clamp(0., (n - 1) as f32);
        let a = u.floor() as usize;
        (a, (a + 1).min(n - 1), u - a as f32)
    };
    let cols: Vec<_> = (0..w).map(|x| axis(x, w, dx)).collect();
    for y in 0..h {
        let (ya, yb, ky) = axis(y, h, dy);
        for (x, &(xa, xb, kx)) in cols.iter().enumerate() {
            for c in 0..3 {
                let value = |row, col| from[(row * w + col) * 3 + c] as f32;
                let a = value(ya, xa) * (1. - kx) + value(ya, xb) * kx;
                let b = value(yb, xa) * (1. - kx) + value(yb, xb) * kx;
                rgb[(y * w + x) * 3 + c] = (a * (1. - ky) + b * ky).round() as u8;
            }
        }
    }
}

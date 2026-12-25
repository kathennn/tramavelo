use rayon::prelude::*;
use serde_json::{json, Value};
use std::{
    collections::BTreeMap,
    error::Error,
    fs, io,
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicU64, Ordering},
    time::Instant,
};
use tramavelo::{compatibility::Report, render, Asset, Pose, Projection};
type R<T> = Result<T, Box<dyn Error>>;
type WorkerResult<T> = std::result::Result<T, String>;
const HELP: &str = "Tramavelo, a CPU GLB renderer

Commands:
  inspect SCENE.glb [--format json]
  validate SCENE.glb [--asset-only] [--camera NAME] [--clip NAME] [--rest]
  render SCENE.glb --output PATH [--frame 0 | --frames 0..=719]
  bench SCENE.glb [--frames 0..=23] [--warmup 2] [--repeat 3]
  video FRAME_DIR --output clip.mp4 [--fps 24] [--start 0] [--count 720]

Render/bench options:
  --camera NAME or numeric index | --clip NAME or index | --rest
  --size 720x1280 | --fps 24 | --quality preview|balanced|max|custom
  --lighting manifest.json | --reference-settings exact.json --lut display.lut
  --coverage-samples 4|9|25 | --shadows 0..4 | --backend auto|reference|avx2|avx512|neon
  --exposure FACTOR (default 1.15, or 1.0 with --reference-settings)
  --threads auto|N | --jobs N | --timeline sample-times.json
  --format text|json | --progress jsonl | --profile | --overwrite

Quality defaults to max (25 coverage samples). preview is 4; balanced is 9.
All presets default to shadow setting 2; --shadows overrides it.
--coverage-samples overrides the named preset and is required for custom.
SIMD backends currently require 25 coverage samples.

Without --lighting, the renderer uses supported glTF punctual lights plus its
ambient term. A backend request may use the scalar shading fallback for an
unsupported material/light combination. The render defaults to reference.
Use --backend auto to select a supported accelerator at runtime.
Video output uses a separate, optional FFmpeg installation.
";

pub fn is_command(a: &[String]) -> bool {
    a.first().is_none_or(|x| {
        matches!(
            x.as_str(),
            "inspect" | "validate" | "bench" | "video" | "--help" | "-h" | "--version" | "help"
        ) || (x == "render" && !a.get(4).is_some_and(|x| x.parse::<usize>().is_ok()))
    })
}

struct Opt<'a> {
    flags: BTreeMap<&'a str, Option<&'a str>>,
}
impl<'a> Opt<'a> {
    fn parse(args: &'a [String], names: &[&str], switches: &[&str]) -> R<Self> {
        let mut flags = BTreeMap::new();
        let mut parts = args.iter().map(String::as_str);
        while let Some(f) = parts.next() {
            let key = f
                .strip_prefix("--")
                .ok_or_else(|| format!("expected option, got {f}"))?;
            if flags.contains_key(key) {
                return Err(format!("duplicate option --{key}").into());
            }
            if switches.contains(&key) {
                flags.insert(key, None);
            } else if names.contains(&key) {
                let v = parts
                    .next()
                    .filter(|v| !v.starts_with("--"))
                    .ok_or_else(|| format!("--{key} needs a value"))?;
                flags.insert(key, Some(v));
            } else {
                return Err(format!("unknown option --{key}").into());
            }
        }
        Ok(Self { flags })
    }
    fn get(&self, k: &str) -> Option<&'a str> {
        self.flags.get(k).copied().flatten()
    }
    fn has(&self, k: &str) -> bool {
        self.flags.contains_key(k)
    }
    fn val<T: std::str::FromStr>(&self, k: &str, default: T) -> R<T> {
        self.get(k)
            .map(|x| x.parse().map_err(|_| format!("invalid --{k}: {x}").into()))
            .unwrap_or(Ok(default))
    }
    fn json(&self) -> R<bool> {
        match self.get("format").unwrap_or("text") {
            "json" => Ok(true),
            "text" => Ok(false),
            _ => Err("--format must be text or json".into()),
        }
    }
}

pub fn run(a: &[String]) -> R<()> {
    let cmd = a.first().map(String::as_str).unwrap_or("help");
    if matches!(cmd, "help" | "-h" | "--help")
        || a.get(1).is_some_and(|x| x == "--help" || x == "-h")
    {
        print!("{HELP}");
        return Ok(());
    }
    if cmd == "--version" {
        println!(
            "{} {}",
            env!("CARGO_PKG_NAME"),
            env!("CARGO_PKG_VERSION")
        );
        return Ok(());
    }
    let path = Path::new(a.get(1).ok_or("expected input path")?);
    let args = &a[2..];
    if cmd == "video" {
        return video(
            path,
            &Opt::parse(
                args,
                &[
                    "output",
                    "fps",
                    "start",
                    "count",
                    "audio",
                    "subtitles",
                    "format",
                ],
                &["overwrite"],
            )?,
        );
    }
    let o = Opt::parse(
        args,
        &[
            "format",
            "camera",
            "clip",
            "frame",
            "frames",
            "fps",
            "size",
            "quality",
            "coverage-samples",
            "lighting",
            "reference-settings",
            "lut",
            "shadows",
            "exposure",
            "backend",
            "threads",
            "jobs",
            "timeline",
            "output",
            "progress",
            "warmup",
            "repeat",
        ],
        &["overwrite", "profile", "asset-only", "rest"],
    )?;
    for key in o.flags.keys().copied() {
        let valid = match cmd {
            "inspect" => key == "format",
            "validate" => matches!(
                key,
                "format"
                    | "camera"
                    | "clip"
                    | "rest"
                    | "lighting"
                    | "reference-settings"
                    | "lut"
                    | "asset-only"
            ),
            "bench" => !matches!(key, "asset-only" | "output" | "overwrite"),
            "render" => !matches!(key, "asset-only" | "warmup" | "repeat"),
            _ => false,
        };
        if !valid {
            return Err(format!("--{key} does not apply to {cmd}").into());
        }
    }
    let is_json = o.json()?;
    if matches!(cmd, "inspect" | "validate") {
        return report_compatibility(cmd, path, &o, is_json);
    }
    let start = Instant::now();
    let asset = Asset::read(path)?;
    let decode_ms = ms(start);
    let eps = asset.pose(None, 0.)?;
    let clips: Vec<_> = asset.clips().collect();
    let cam = select_camera(&eps, o.get("camera"))?;
    let camera = eps.cameras[cam].0.clone();
    let clip = choose_clip(&clips, &o)?;
    let (lo, hi) = clip.map(|i| (clips[i].1, clips[i].2)).unwrap_or((0., 0.));
    drop(eps);
    let (w, h) = size(o.get("size").unwrap_or("720x1280"))?;
    let fps = o.val("fps", 24f32)?;
    if !fps.is_finite() || !(1.0..=240.).contains(&fps) {
        return Err("--fps must be 1..240".into());
    }
    let quality = o.get("quality").unwrap_or("max");
    let preset_spp = match quality {
        "preview" => 4,
        "balanced" => 9,
        "max" => 25,
        "custom" if o.has("coverage-samples") => 25,
        "custom" => return Err("--quality custom requires --coverage-samples 4, 9 or 25".into()),
        _ => return Err("--quality must be preview, balanced, max or custom".into()),
    };
    let spp = o.val("coverage-samples", preset_spp)?;
    if !matches!(spp, 4 | 9 | 25) {
        return Err("--coverage-samples must be 4, 9 or 25".into());
    }
    let backend_requested = o.get("backend").unwrap_or("reference");
    let backend = select_backend(backend_requested, spp, CpuFeatures::detect())?;
    let shadows = o.val("shadows", 2usize)?;
    if shadows > 4 {
        return Err("--shadows must be 0..4".into());
    }
    let exposure = o.val(
        "exposure",
        if o.has("reference-settings") {
            1.0f32
        } else {
            1.15
        },
    )?;
    if !exposure.is_finite() || exposure <= 0. || exposure > 100. {
        return Err("invalid exposure".into());
    }
    let warmup = o.val("warmup", if cmd == "bench" { 2usize } else { 0 })?;
    let repeats = o.val("repeat", if cmd == "bench" { 3usize } else { 1 })?;
    if warmup > 100
        || !(1..=20).contains(&repeats)
        || (cmd == "render" && (warmup != 0 || repeats != 1))
    {
        return Err("invalid repeat/warmup; render writes each output once".into());
    }
    let (areas, look) = prepare_lights(&o)?;
    let (first, last) = frame_range(&o, cmd)?;
    let timeline: Option<Vec<f32>> = o
        .get("timeline")
        .map(|f| -> R<Vec<f32>> {
            if fs::metadata(f)?.len() > 2_000_000 {
                return Err("timeline file exceeds 2 MB".into());
            }
            Ok(serde_json::from_slice(&fs::read(f)?)?)
        })
        .transpose()?;
    let jobs = o.val("jobs", 1usize)?;
    let default_threads = std::thread::available_parallelism()
        .map(usize::from)
        .unwrap_or(1);
    let threads = if o.get("threads").is_none_or(|s| s == "auto") {
        default_threads
    } else {
        o.val("threads", default_threads)?
    };
    if !(1..=64).contains(&threads) || !(1..=4).contains(&jobs) {
        return Err("--threads must be 1..64; --jobs 1..4".into());
    }
    let index: Vec<_> = (first..=last)
        .map(|i| {
            let time = if let Some(ts) = &timeline {
                *ts.get(i).ok_or("frame outside timeline")?
            } else if clip.is_some() {
                lo + i as f32 / fps
            } else {
                0.
            };
            if !time.is_finite() || time < lo - 0.0001 || time > hi + 0.0001 {
                return Err(format!(
                    "frame {i} sample {time} exceeds selected clip [{lo}, {hi}]"
                ));
            }
            Ok((i, time))
        })
        .collect::<std::result::Result<_, String>>()?;
    // This process-only CLI applies setup before creating any Rayon workers.
    for (k, v) in [
        ("AXIOM_SPP", spp.to_string()),
        (
            "AXIOM_EXACT_FAST",
            u8::from(matches!(backend, "avx2" | "avx512")).to_string(),
        ),
        ("AXIOM_PACKET", u8::from(backend != "reference").to_string()),
        ("AXIOM_BATCH16", u8::from(backend == "avx512").to_string()),
        (
            "AXIOM_SHADE_PACKET",
            u8::from(matches!(backend, "avx2" | "avx512")).to_string(),
        ),
        (
            "AXIOM_BATCH_TILE",
            u8::from(matches!(backend, "avx2" | "avx512")).to_string(),
        ),
    ] {
        std::env::set_var(k, v);
    }
    if o.has("profile") {
        std::env::set_var("AXIOM_PROFILE", "1");
    }
    let output = if cmd == "render" {
        Some(PathBuf::from(
            o.get("output").ok_or("render requires --output")?,
        ))
    } else {
        None
    };
    let single = output.as_ref().is_some_and(|p| {
        index.len() == 1
            && p.extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("png"))
    });
    let name_for = |i: usize| {
        output.as_ref().map(|p| {
            if single {
                p.clone()
            } else {
                p.join(format!("frame-{i:06}.png"))
            }
        })
    };
    if let Some(root) = output.as_ref() {
        if single {
            let p = root
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new("."));
            fs::create_dir_all(p)?;
        } else {
            fs::create_dir_all(root)?;
        }
        if !o.has("overwrite") {
            for (i, _) in &index {
                let p = name_for(*i).unwrap();
                if p.symlink_metadata().is_ok() {
                    return Err(format!("output exists: {} (use --overwrite)", p.display()).into());
                }
            }
        }
    }
    let prog = o.get("progress");
    if prog.is_some_and(|x| x != "jsonl") {
        return Err("--progress must be jsonl".into());
    }
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()?;
    let render_one = |(i, t): (usize, f32), write: bool| -> WorkerResult<Value> {
        let initial = Instant::now();
        let mut pose = asset.pose(clip, t).map_err(|e| e.to_string())?;
        if cam >= pose.cameras.len() {
            return Err("selected camera missing in pose".into());
        }
        pose.cameras.swap(0, cam);
        let pose_ms = ms(initial);
        let rt = Instant::now();
        let (rgb, paths) = render::frame_with_paths(
            &asset,
            &pose,
            &areas,
            w,
            h,
            shadows,
            exposure,
            look.as_ref(),
        )
        .map_err(|e| e.to_string())?;
        let render_ms = ms(rt);
        let save_time = Instant::now();
        if write {
            if let Some(path) = name_for(i) {
                atomic(&path, o.has("overwrite"), |tmp| {
                    render::save(tmp, w, h, &rgb)
                })
                .map_err(|e| e.to_string())?;
            }
        }
        let png_ms = ms(save_time);
        let row = json!({"frame":i,"sample_time":t,"pose_ms":pose_ms,"render_ms":render_ms,"png_ms":png_ms,"frame_ms":ms(initial),
                         "visibility_backend":paths.visibility,"shading_backend":paths.shading,"transparency_backend":paths.transparency});
        if prog.is_some() && write { eprintln!("{row}"); }
        Ok(row)
    };
    for i in 0..warmup {
        pool.install(|| render_one(index[i % index.len()], false))?;
    }
    let real = Instant::now();
    let mut rows = Vec::new();
    for _ in 0..repeats {
        for chunk in index.chunks(jobs) {
            let result: WorkerResult<Vec<_>> = pool.install(|| {
                chunk
                    .par_iter()
                    .map(|x| render_one(*x, cmd == "render"))
                    .collect()
            });
            rows.extend(result?);
        }
    }
    let working = ms(real);
    let mut durations: Vec<_> = rows
        .iter()
        .map(|r| r["frame_ms"].as_f64().unwrap())
        .collect();
    durations.sort_by(f64::total_cmp);
    let avg = durations.iter().sum::<f64>() / durations.len() as f64;
    let p95 = durations[((durations.len() as f64 * 0.95).ceil() as usize).saturating_sub(1)];
    let paths_for = |key: &str| {
        rows.iter().filter_map(|v| v[key].as_str()).collect::<std::collections::BTreeSet<_>>()
    };
    let visibility = paths_for("visibility_backend");
    let shading = paths_for("shading_backend");
    let transparency = paths_for("transparency_backend");
    let report = json!({"command":cmd,"asset":path,"camera":camera,"clip":clip.map(|n|clips[n].0),"frames":index.len(),"frame_first":first,"frame_last":last,"fps":fps,"width":w,"height":h,"quality":quality,"coverage_samples":spp,"shadow_setting":shadows,"backend_requested":backend_requested,"backend_selected":backend,"visibility_backends":visibility,"shading_backends":shading,"transparency_backends":transparency,"threads":threads,"jobs":jobs,"warmup":warmup,"repeats":repeats,"decode_ms":decode_ms,"measured_work_ms":working,"total_ms":ms(start),"mean_frame_ms":avg,"p95_frame_ms":p95,"timings":rows});
    if is_json {
        println!("{report}");
    } else {
        println!("{cmd}: {} frames at {w}x{h}, {fps} fps, mean {avg:.2} ms, p95 {p95:.2} ms, measured work {:.3} s",index.len(),working*0.001);
        println!("quality={quality} coverage_samples={spp} shadow_setting={shadows} backend_requested={backend_requested} backend_selected={backend}");
        println!("visibility={} shading={} transparency={}",
            visibility.into_iter().collect::<Vec<_>>().join(","),
            shading.into_iter().collect::<Vec<_>>().join(","),
            if transparency.is_empty() { "none".to_owned() } else { transparency.into_iter().collect::<Vec<_>>().join(",") });
    }
    Ok(())
}

fn ms(t: Instant) -> f64 {
    t.elapsed().as_secs_f64() * 1000.
}
fn report_compatibility(cmd: &str, path: &Path, o: &Opt<'_>, is_json: bool) -> R<()> {
    let start = Instant::now();
    let mut report = Report::inspect(path, !o.has("asset-only"));
    let (mut cameras, mut clips) = (Vec::new(), Vec::new());
    let mut triangles = None;
    let mut summary = None;
    let mut decode_ms = None;
    if report.blocking_message().is_none() {
        let decode_start = Instant::now();
        match report.read_asset() {
            Err(error) => report.block("import_failed", "", None, &error.to_string(),
                "Check exporter settings and the loader message; export embedded triangle meshes with supported materials."),
            Ok(asset) => {
                decode_ms = Some(ms(decode_start));
                summary = Some(asset.summary());
                let tracks: Vec<_> = asset.clips().collect();
                clips = tracks.iter().enumerate().map(|(index,(name,lo,hi))|
                    json!({"index":index,"name":name,"start":lo,"end":hi})).collect();
                match asset.pose(None,0.) {
                    Err(error) => report.block("rest_pose_failed", "/nodes", None, &error.to_string(),
                        "Check node transforms and skin binds in the exported rest pose."),
                    Ok(rest) => {
                        cameras = rest.cameras.iter().enumerate().map(|(index,(name,projection,_))|
                            json!({"index":index,"name":name,"projection":match projection {
                                Projection::Perspective{..}=>"perspective",Projection::Orthographic{..}=>"orthographic"
                            }})).collect();
                        triangles = Some(rest.instances.iter().flat_map(|m|m.primitives.iter())
                            .map(|p|p.indices.len()/3).sum::<usize>());
                        if cmd == "validate" {
                            if !o.has("asset-only") {
                                if let Err(error) = select_camera(&rest,o.get("camera")) {
                                    report.block("camera_selection", "/cameras", o.get("camera"), &error.to_string(),
                                        "Choose one exported perspective camera with --camera NAME or an index from inspect.");
                                }
                            }
                            if let Err(error) = prepare_lights(o) {
                                report.block("lighting_settings", "", None, &error.to_string(),
                                    "Check the area-light manifest, matching reference settings and LUT flags.");
                            }
                            match validation_times(&tracks,o) {
                                Err(error) => report.block("clip_selection", "/animations", o.get("clip"), &error.to_string(),
                                    "Use a clip name or index from inspect, or use --rest by itself."),
                                Ok(samples) => for (clip,t) in samples {
                                    if let Err(error) = asset.pose(clip,t) {
                                        let location = clip.map(|i| format!("/animations/{i}")).unwrap_or_else(||"/nodes".into());
                                        report.block("pose_failed", &location, clip.map(|i|tracks[i].0), &format!("Pose at {t}s: {error}"),
                                            "Check the rig and transforms at this time, then bake or re-export the relevant clip.");
                                    }
                                },
                            }
                        }
                    }
                }
            }
        }
    }
    let ok = report.blocking_message().is_none();
    if is_json {
        println!(
            "{}",
            json!({"command":cmd,"asset":path,"ok":ok,"decode_ms":decode_ms,"triangles":triangles,
            "summary":summary,"cameras":cameras,"clips":clips,"inventory":report.inventory,
            "diagnostics":report.notes,"omitted_diagnostics":report.omitted_notes,
            "compatibility_schema":1,"report_ms":ms(start)})
        );
    } else {
        println!(
            "{cmd}: {}",
            if ok {
                "checks passed"
            } else {
                "blocking checks failed"
            }
        );
        if let Some(summary) = &summary {
            println!("{summary}");
        }
        if let Some(count) = triangles {
            println!("{count} rendered-scene triangles (rest pose)");
        }
        for group in [
            "scenes",
            "nodes",
            "meshes",
            "materials",
            "textures",
            "images",
            "lights",
            "cameras",
            "animations",
            "skins",
        ] {
            let data = &report.inventory[group];
            if let Some(count) = data["count"].as_u64() {
                println!(
                    "{group}: {count}{}",
                    if data["entries_truncated"] == true {
                        " (first 128 shown)"
                    } else {
                        ""
                    }
                );
                if let Some(entries) = data["entries"].as_array() {
                    for e in entries {
                        println!("  {e}");
                    }
                }
            }
        }
        if let Some(ext) = report.inventory["extensions"].as_array() {
            println!("extensions: {}", report.inventory["extension_count"]);
            for e in ext {
                println!("  {e}");
            }
        }
        for d in &report.notes {
            let text = |k| d[k].as_str().unwrap_or("");
            let name = if text("name").is_empty() {
                String::new()
            } else {
                format!(" ({})", text("name"))
            };
            println!(
                "{} [{}] {}{}: {}. {}",
                text("severity"),
                text("code"),
                text("path"),
                name,
                text("message"),
                text("hint")
            );
        }
        if report.omitted_notes > 0 {
            println!("{} further diagnostics omitted", report.omitted_notes);
        }
        println!("No frames written. These checks do not certify lighting or every animated pose.");
    }
    match report.blocking_message() {
        Some(e) => Err(e.to_owned().into()),
        None => Ok(()),
    }
}

fn validation_times(tracks: &[(&str, f32, f32)], o: &Opt<'_>) -> R<Vec<(Option<usize>, f32)>> {
    if o.has("clip") || o.has("rest") {
        let selected = choose_clip(tracks, o)?;
        return Ok(vec![(
            selected,
            selected.map(|i| tracks[i].1).unwrap_or(0.),
        )]);
    }
    Ok(tracks
        .iter()
        .enumerate()
        .flat_map(|(i, (_, lo, hi))| [*lo, lo + (hi - lo) * 0.5, *hi].map(|time| (Some(i), time)))
        .collect())
}

#[derive(Clone, Copy, Default)]
struct CpuFeatures {
    avx2: bool,
    avx512f_dq: bool,
    neon: bool,
}
impl CpuFeatures {
    fn detect() -> Self {
        #[cfg(target_arch = "x86_64")]
        return Self {
            avx2: std::arch::is_x86_feature_detected!("avx2"),
            avx512f_dq: std::arch::is_x86_feature_detected!("avx512f")
                && std::arch::is_x86_feature_detected!("avx512dq"),
            ..Self::default()
        };
        #[cfg(target_arch = "aarch64")]
        return Self { neon: std::arch::is_aarch64_feature_detected!("neon"), ..Self::default() };
        #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
        Self::default()
    }
}

fn select_backend(request: &str, coverage: usize, cpu: CpuFeatures) -> R<&'static str> {
    match (request, coverage) {
        ("reference", _) | ("auto", 4 | 9) => Ok("reference"),
        ("auto", 25) if cpu.avx512f_dq && cpu.avx2 => Ok("avx512"),
        ("auto", 25) if cpu.avx2 => Ok("avx2"),
        ("auto", 25) if cpu.neon => Ok("neon"),
        ("auto", 25) => Ok("reference"),
        ("avx2", 25) if cpu.avx2 => Ok("avx2"),
        ("avx512", 25) if cpu.avx512f_dq && cpu.avx2 => Ok("avx512"),
        ("neon", 25) if cpu.neon => Ok("neon"),
        ("avx2" | "avx512" | "neon", 25) => Err(format!("requested backend {request} unavailable on this CPU; use --backend auto or reference").into()),
        ("avx2" | "avx512" | "neon", _) => Err("SIMD backends require 25 coverage samples (for example, --quality max)".into()),
        _ => Err("--backend must be auto, reference, avx2, avx512 or neon".into()),
    }
}

#[cfg(test)]
mod backend_selection_tests {
    use super::*;

    #[test]
    fn portable_auto_and_explicit_rejection() {
        for (avx2, avx512f_dq, expected) in [(false, false, "reference"), (true, false, "avx2"),
            (true, true, "avx512"), (false, true, "reference")] {
            let cpu = CpuFeatures { avx2, avx512f_dq, ..CpuFeatures::default() };
            assert_eq!(select_backend("auto", 25, cpu).unwrap(), expected);
            for n in [4, 9] { assert_eq!(select_backend("auto", n, cpu).unwrap(), "reference"); }
            assert_eq!(select_backend("avx2", 25, cpu).is_ok(), avx2);
            assert_eq!(select_backend("avx512", 25, cpu).is_ok(), avx2 && avx512f_dq);
            assert!(select_backend("avx2", 9, cpu).is_err());
            assert!(select_backend("avx512", 9, cpu).is_err());
        }
        let arm = CpuFeatures { neon: true, ..CpuFeatures::default() };
        assert_eq!(select_backend("auto", 25, arm).unwrap(), "neon");
        assert_eq!(select_backend("neon", 25, arm).unwrap(), "neon");
        assert!(select_backend("neon", 25, CpuFeatures::default()).is_err());
    }
}

fn prepare_lights(o: &Opt<'_>) -> R<(Vec<render::Area>, Option<render::ReferenceLook>)> {
    let mut a = o
        .get("lighting")
        .map(|m| render::Area::from_manifest(Path::new(m)))
        .transpose()?
        .unwrap_or_default();
    let l = o
        .get("lut")
        .map(|m| render::DisplayLut::read(Path::new(m)))
        .transpose()?;
    let r = if let Some(p) = o.get("reference-settings") {
        if !o.has("lighting") {
            return Err("reference settings require a lighting manifest".into());
        }
        Some(render::ReferenceLook::apply(Path::new(p), &mut a, l)?)
    } else {
        if l.is_some() {
            return Err("--lut requires --reference-settings".into());
        }
        None
    };
    Ok((a, r))
}
fn find_index<'a>(
    names: impl Iterator<Item = &'a str>,
    selector: Option<&str>,
    what: &str,
) -> R<usize> {
    let names: Vec<_> = names.collect();
    let index = if let Some(s) = selector {
        if let Ok(i) = s.parse::<usize>() {
            if i >= names.len() {
                return Err(format!("{what} index out of range: {i}").into());
            }
            i
        } else {
            let found: Vec<_> = names.iter().enumerate().filter(|x| *x.1 == s).collect();
            if found.len() != 1 {
                return Err(format!(
                    "expected one {what} named {s:?}, found {}; use the numeric index",
                    found.len()
                )
                .into());
            }
            found[0].0
        }
    } else {
        if names.len() != 1 {
            return Err(format!(
                "expected exactly one {what}; found {}. Choose explicitly by name or index",
                names.len()
            )
            .into());
        }
        0
    };
    Ok(index)
}
fn select_camera(p: &Pose, s: Option<&str>) -> R<usize> {
    let i = find_index(p.cameras.iter().map(|p| p.0.as_str()), s, "camera")?;
    if !matches!(p.cameras[i].1, Projection::Perspective { .. }) {
        return Err("only perspective cameras are supported".into());
    }
    Ok(i)
}
fn choose_clip(a: &[(&str, f32, f32)], o: &Opt<'_>) -> R<Option<usize>> {
    if o.has("rest") {
        if o.has("clip") {
            return Err("--rest and --clip conflict".into());
        }
        return Ok(None);
    }
    if a.is_empty() && !o.has("clip") {
        return Ok(None);
    }
    Ok(Some(find_index(
        a.iter().map(|p| p.0),
        o.get("clip"),
        "clip",
    )?))
}
fn size(s: &str) -> R<(usize, usize)> {
    let (w, h) = s.split_once('x').ok_or("use --size WIDTHxHEIGHT")?;
    let (w, h) = (w.parse::<usize>()?, h.parse::<usize>()?);
    if !(16..=3840).contains(&w) || !(16..=3840).contains(&h) || w * h > 8_300_000 {
        return Err("resolution outside size/pixel limit".into());
    }
    Ok((w, h))
}
fn frame_range(o: &Opt<'_>, cmd: &str) -> R<(usize, usize)> {
    if o.has("frame") && o.has("frames") {
        return Err("--frame and --frames conflict".into());
    }
    let range = if let Some(a) = o.get("frames") {
        let (a, b) = a.split_once("..=").ok_or("use inclusive --frames A..=B")?;
        (a.parse::<usize>()?, b.parse::<usize>()?)
    } else if let Some(f) = o.get("frame") {
        let i = f.parse::<usize>()?;
        (i, i)
    } else if cmd == "bench" {
        (0, 23)
    } else {
        (0, 0)
    };
    if range.0 > range.1 || range.1 - range.0 >= 10000 || range.1 > 999999 {
        return Err("invalid frame range (max 10,000 output frames; index <= 999999)".into());
    }
    Ok(range)
}
static SERIAL: AtomicU64 = AtomicU64::new(0);
fn atomic(dst: &Path, overwrite: bool, make: impl FnOnce(&Path) -> R<()>) -> R<()> {
    let parent = dst
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let ext = dst.extension().and_then(|x| x.to_str()).unwrap_or("tmp");
    let tmp = parent.join(format!(
        ".render-temp-{}-{}.{ext}",
        std::process::id(),
        SERIAL.fetch_add(1, Ordering::Relaxed)
    ));
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&tmp)?;
    let result = make(&tmp).and_then(|()| {
        if overwrite {
            fs::rename(&tmp, dst)?;
        } else {
            if let Err(e)=fs::hard_link(&tmp,dst) {
                if e.kind()==io::ErrorKind::PermissionDenied||e.kind()==io::ErrorKind::Unsupported {
                    return Err(format!("cannot commit without replacing output on this filesystem: {e}; use local output storage or explicitly allow --overwrite").into());
                }
                return Err(e.into());
            }
        }
        Ok(())
    });
    if tmp.exists() {
        if let Err(e) = fs::remove_file(&tmp) {
            if result.is_ok() {
                return Err(e.into());
            }
        }
    }
    result
}
fn video(root: &Path, o: &Opt<'_>) -> R<()> {
    let json = o.json()?;
    let dir = fs::canonicalize(root)?;
    if !dir.is_dir() {
        return Err("video input must be a frame directory".into());
    }
    let out = Path::new(o.get("output").ok_or("video requires --output FILE.mp4")?);
    if out.extension().and_then(|s| s.to_str()) != Some("mp4") {
        return Err("output must use .mp4".into());
    }
    if let Some(p) = out.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(p)?;
    }
    if !o.has("overwrite") && out.symlink_metadata().is_ok() {
        return Err("MP4 output exists (use --overwrite)".into());
    }
    let fps = o.val("fps", 24f32)?;
    let start = o.val("start", 0usize)?;
    let count = o.val("count", 0usize)?;
    if !fps.is_finite()
        || !(1.0..=240.).contains(&fps)
        || count > 10000
        || start > 999999
        || count > 999999 - start
    {
        return Err("invalid MP4 rate or frame range".into());
    }
    if !dir.join(format!("frame-{start:06}.png")).is_file() {
        return Err("first frame not found (expected frame-NNNNNN.png)".into());
    }
    if count > 0 {
        for i in start..start + count {
            if !dir.join(format!("frame-{i:06}.png")).is_file() {
                return Err(format!("missing input PNG frame-{i:06}.png").into());
            }
        }
    }
    let t = Instant::now();
    atomic(out, o.has("overwrite"), |tmp| {
        let mut c = Command::new("ffmpeg");
        c.args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-framerate",
            &fps.to_string(),
            "-start_number",
            &start.to_string(),
            "-i",
        ])
        .arg(dir.join("frame-%06d.png"));
        if let Some(a) = o.get("audio") {
            c.arg("-i")
                .arg(fs::canonicalize(a)?)
                .args(["-map", "0:v:0", "-map", "1:a:0", "-c:a", "aac"]);
        } else {
            c.arg("-an");
        }
        if let Some(s) = o.get("subtitles") {
            let s = fs::canonicalize(s)?;
            let text = s.to_str().ok_or("subtitle filename must be UTF-8")?;
            if text.contains(['\'', ':', ',', '[', ']', '\\', ';']) {
                return Err(
                    "subtitle filename contains a filter control character; rename it first".into(),
                );
            }
            c.args(["-vf", &format!("subtitles='{text}'")]);
        }
        if count > 0 {
            c.args([
                "-frames:v",
                &count.to_string(),
                "-t",
                &format!("{:.9}", count as f64 / fps as f64),
            ]);
        }
        c.args([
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
        .arg(tmp);
        let result = c.status().map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                "FFmpeg is optional and was not found on PATH".into()
            } else {
                e.to_string()
            }
        })?;
        if !result.success() {
            return Err(format!("FFmpeg failed with {result}").into());
        }
        if fs::metadata(tmp)?.len() < 256 {
            return Err("FFmpeg output missing or incomplete".into());
        }
        Ok(())
    })?;
    if json {
        println!(
            "{}",
            json!({"command":"video","output":out,"encode_ms":ms(t),"fps":fps,"count":count})
        );
    } else {
        println!("{} ({:.3} s encode)", out.display(), ms(t) * 0.001);
    }
    Ok(())
}

//! Integer-clock 3D shot authoring on top of the existing CPU GLB renderer.
use super::{atomic, catalog, expect, id, range, sequence, Opt, R};
use glam::{Mat4, Vec3};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
};
use tramavelo::{presets::Ease, render, Asset, Pose, Projection};

const HELP:&str="Experimental 3D camera and light sequences\n  scene sequence inspect PROJECT.json [--frame N] [--format json]\n  scene sequence expand PROJECT.json [--format json]\n  scene sequence preview PROJECT.json --frame N --output NEW.png [--threads N]\n  scene sequence render PROJECT.json --output NEW_DIR [--threads N]\nSee docs/cinematic-shots.md.";
const MAX_FRAMES: usize = 10_000;
fn fov() -> f32 {
    40.
}
fn strength() -> f32 {
    1.
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    schema: u32,
    scene: String,
    width: usize,
    height: usize,
    fps: u32,
    #[serde(default)]
    exposure_ev: f32,
    shots: Vec<Shot>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shot {
    id: String,
    frames: usize,
    camera: String,
    source: Option<Source>,
    framing: Option<Framing>,
    #[serde(default)]
    exposure_offset_ev: f32,
    #[serde(default)]
    lights: BTreeMap<String, Vec<LightKey>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    clip: String,
    #[serde(default)]
    start_frame: usize,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Framing {
    Keys {
        keys: Vec<CameraKey>,
    },
    Preset {
        name: Move,
        position: [f32; 3],
        look_at: [f32; 3],
        #[serde(default = "fov")]
        fov_deg: f32,
        #[serde(default = "strength")]
        strength: f32,
        easing: Option<Ease>,
    },
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Move {
    PushIn,
    Reveal,
    ObjectCloseUp,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct CameraKey {
    frame: usize,
    position: [f32; 3],
    look_at: [f32; 3],
    fov_deg: f32,
    #[serde(default)]
    easing: Ease,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
struct LightKey {
    frame: usize,
    color: [f32; 3],
    intensity: f32,
    #[serde(default)]
    easing: Ease,
}
#[derive(Clone, Copy)]
struct Clock {
    clip: usize,
    start: usize,
    origin: f32,
}
struct Resolved<'a> {
    shot: &'a Shot,
    at: usize,
    clock: Option<Clock>,
    keys: Vec<CameraKey>,
}
struct Sequence<'a> {
    asset: Asset,
    spec: &'a Spec,
    shots: Vec<Resolved<'a>>,
    total: usize,
}

fn segment<T: Copy>(
    keys: &[T],
    frame: usize,
    get_frame: impl Fn(T) -> usize,
    ease: impl Fn(T) -> Ease,
) -> (T, T, f32) {
    let p = keys.partition_point(|k| get_frame(*k) <= frame);
    let lo = keys[p.saturating_sub(1)];
    let Some(&hi) = keys.get(p) else {
        return (lo, lo, 0.);
    };
    let start = get_frame(lo);
    if p == 0 {
        return (lo, lo, 0.);
    }
    let t = (frame - start) as f32 / (get_frame(hi) - start) as f32;
    (lo, hi, ease(lo).sample(t))
}
fn sample_camera(keys: &[CameraKey], frame: usize) -> CameraKey {
    let (a, b, t) = segment(keys, frame, |k| k.frame, |k| k.easing);
    CameraKey {
        frame,
        position: Vec3::from_array(a.position)
            .lerp(b.position.into(), t)
            .to_array(),
        look_at: Vec3::from_array(a.look_at)
            .lerp(b.look_at.into(), t)
            .to_array(),
        fov_deg: a.fov_deg + (b.fov_deg - a.fov_deg) * t,
        easing: a.easing,
    }
}
fn sample_light(keys: &[LightKey], frame: usize) -> ([f32; 3], f32) {
    let (a, b, t) = segment(keys, frame, |k| k.frame, |k| k.easing);
    (
        Vec3::from_array(a.color).lerp(b.color.into(), t).to_array(),
        a.intensity + (b.intensity - a.intensity) * t,
    )
}
fn valid_camera(k: CameraKey) -> bool {
    let target = Vec3::from_array(k.look_at) - Vec3::from_array(k.position);
    range(k.look_at, -1000., 1000.)
        && range(k.position, -1000., 1000.)
        && (10. ..=110.).contains(&k.fov_deg)
        && target.length_squared() >= 0.0001
        && target.normalize().y.abs() < 0.9999
}
fn camera_keys(framing: Option<&Framing>, count: usize) -> R<Vec<CameraKey>> {
    let Some(framing) = framing else {
        return Ok(Vec::new());
    };
    let keys = match framing {
        Framing::Keys { keys } => keys.clone(),
        Framing::Preset {
            name,
            position,
            look_at,
            fov_deg,
            strength,
            easing,
        } => {
            expect(
                count >= 2 && (0.1..=1.5).contains(strength),
                "camera presets require at least two frames and strength in 0.1..1.5",
            )?;
            let mut start = CameraKey {
                frame: 0,
                position: *position,
                look_at: *look_at,
                fov_deg: *fov_deg,
                easing: easing.unwrap_or(Ease::Smooth),
            };
            expect(
                valid_camera(start),
                "camera preset has an invalid position, target or field of view",
            )?;
            let mut end = CameraKey {
                frame: count - 1,
                ..start
            };
            let p = Vec3::from_array(*position);
            let delta = Vec3::from_array(*look_at) - p;
            match name {
                Move::PushIn => end.position = (p + delta * (0.12 * strength)).to_array(),
                Move::Reveal => {
                    let right = delta.normalize().cross(Vec3::Y).normalize();
                    start.position = (p - right * (delta.length() * 0.15 * strength)
                        + Vec3::Y * (delta.length() * 0.035 * strength))
                        .to_array();
                }
                Move::ObjectCloseUp => {
                    end.position = (p + delta * (0.22 * strength)).to_array();
                    end.fov_deg = fov_deg * (1. - 0.10 * strength);
                }
            }
            vec![start, end]
        }
    };
    expect((1..=128).contains(&keys.len()) && keys[0].frame==0 && keys.last().unwrap().frame<count
               && keys.iter().all(|&k|valid_camera(k)) && keys.windows(2).all(|k|k[0].frame<k[1].frame),
           "camera keys must start at frame zero, be ordered inside the shot, and use valid position/target/FOV")?;
    for frame in 0..count {
        expect(
            valid_camera(sample_camera(&keys, frame)),
            format!("camera path degenerates at local frame {frame}"),
        )?;
    }
    Ok(keys)
}
fn named<T>(items: &[(String, T, Mat4)], name: &str, kind: &str) -> R<usize> {
    let mut found = items.iter().enumerate().filter(|(_, x)| x.0 == name);
    let i = found
        .next()
        .map(|(i, _)| i)
        .ok_or_else(|| format!("unknown source {kind} {name:?}"))?;
    expect(
        found.next().is_none(),
        format!("ambiguous source {kind} {name:?}"),
    )?;
    Ok(i)
}
impl<'a> Sequence<'a> {
    fn new(spec: &'a Spec, root: &Path) -> R<Self> {
        expect(
            spec.schema == 1
                && (1..=120).contains(&spec.fps)
                && (2..=4096).contains(&spec.width)
                && (2..=4096).contains(&spec.height)
                && spec.width * spec.height <= 8_294_400
                && spec.width % 2 == 0
                && spec.height % 2 == 0
                && (1..=64).contains(&spec.shots.len())
                && (-4. ..=4.).contains(&spec.exposure_ev),
            "invalid sequence schema, shot count, canvas, FPS or project exposure",
        )?;
        let glb = catalog::asset_path(root, &spec.scene)?;
        let bytes = catalog::read_in(&glb, 64 << 20, Some(root))?;
        let asset = Asset::from_glb(&bytes)?;
        let rest = asset.pose(None, 0.)?;
        let mut shots = Vec::new();
        let mut at = 0usize;
        let mut names = BTreeSet::new();
        for shot in &spec.shots {
            expect(
                id(&shot.id)
                    && names.insert(&shot.id)
                    && (1..=MAX_FRAMES - at).contains(&shot.frames)
                    && (-4. ..=4.).contains(&shot.exposure_offset_ev)
                    && (-6. ..=6.).contains(&(spec.exposure_ev + shot.exposure_offset_ev))
                    && shot.lights.len() <= 16,
                "invalid or duplicate shot ID, frame budget, light count or exposure",
            )?;
            let camera = named(&rest.cameras, &shot.camera, "camera")?;
            expect(
                matches!(rest.cameras[camera].1, Projection::Perspective { .. }),
                "cinematic framing requires a perspective camera",
            )?;
            let keys = camera_keys(shot.framing.as_ref(), shot.frames)?;
            let clock = shot
                .source
                .as_ref()
                .map(|s| -> R<_> {
                    expect(
                        s.start_frame <= MAX_FRAMES,
                        "source frame offset exceeds 10,000",
                    )?;
                    let mut clips = asset.clips().enumerate().filter(|(_, x)| x.0 == s.clip);
                    let (clip, (_, origin, end)) = clips
                        .next()
                        .ok_or_else(|| format!("unknown source clip {:?}", s.clip))?;
                    expect(clips.next().is_none(), "source clip name is ambiguous")?;
                    expect(
                        origin + (s.start_frame + shot.frames - 1) as f32 / spec.fps as f32
                            <= end + 1e-4,
                        format!("shot {:?} samples beyond source clip {:?}", shot.id, s.clip),
                    )?;
                    Ok(Clock {
                        clip,
                        start: s.start_frame,
                        origin,
                    })
                })
                .transpose()?;
            for (name, keys) in &shot.lights {
                named(&rest.lights, name, "punctual light")?;
                expect((1..=128).contains(&keys.len()) && keys[0].frame==0 && keys.last().unwrap().frame<shot.frames
                           && keys.windows(2).all(|k|k[0].frame<k[1].frame)
                           &&keys.iter().all(|k|range(k.color,0.,1.)&&(0. ..=100_000.).contains(&k.intensity)),
                       format!("invalid keys for light {name:?}: start at zero and keep ordered frames, RGB in 0..1 and intensity in 0..100000"))?;
            }
            shots.push(Resolved {
                shot,
                at,
                clock,
                keys,
            });
            at += shot.frames;
        }
        Ok(Self {
            asset,
            spec,
            shots,
            total: at,
        })
    }
    fn sample(&self, frame: usize) -> R<(Pose, Value, f32)> {
        expect(frame < self.total, "project frame is out of bounds")?;
        let s = &self.shots[self.shots.partition_point(|s| s.at <= frame) - 1];
        let local = frame - s.at;
        let source_frame = s.clock.map(|c| c.start + local);
        let time = s.clock.map_or(0., |c| {
            c.origin + source_frame.unwrap_or(0) as f32 / self.spec.fps as f32
        });
        let mut pose = self.asset.pose(s.clock.map(|c| c.clip), time)?;
        let selected = named(&pose.cameras, &s.shot.camera, "camera")?;
        pose.cameras.swap(0, selected);
        let (_, projection, matrix) = &mut pose.cameras[0];
        let Projection::Perspective { aspect, yfov, .. } = projection else {
            return Err("perspective camera required".into());
        };
        // A new output gate from the chosen vertical field of view. No image
        // exists to stretch; the renderer rasterizes with the output aspect.
        *aspect = None;
        let framing = if s.keys.is_empty() {
            None
        } else {
            let k = sample_camera(&s.keys, local);
            *matrix = Mat4::look_at_rh(k.position.into(), k.look_at.into(), Vec3::Y).inverse();
            *yfov = k.fov_deg.to_radians();
            Some(k)
        };
        let camera_matrix = matrix.to_cols_array();
        let vertical = *yfov;
        let mut lights = BTreeMap::new();
        for (name, keys) in &s.shot.lights {
            let i = named(&pose.lights, name, "punctual light")?;
            let (rgb, intensity) = sample_light(keys, local);
            pose.lights[i].1.color = rgb.into();
            pose.lights[i].1.intensity = intensity;
            lights.insert(name, json!({"color":rgb,"intensity":intensity}));
        }
        let ev = self.spec.exposure_ev + s.shot.exposure_offset_ev;
        let multiplier = 1.15 * 2f32.powf(ev);
        let meta = json!({"project_frame":frame,"local_frame":local,"shot":s.shot.id,"camera":s.shot.camera,
                        "source_clip":s.shot.source.as_ref().map(|x|x.clip.as_str()),"source_frame":source_frame,"source_seconds":time,
                        "framing":framing,"camera_world_columns":camera_matrix,"vertical_fov_deg":vertical.to_degrees(),
                        "aspect":self.spec.width as f32/self.spec.height as f32,"exposure_ev":ev,"exposure_multiplier":multiplier,
                        "light_overrides":lights});
        Ok((pose, meta, multiplier))
    }
    fn save(
        &self,
        dst: &Path,
        frame: usize,
        pool: &rayon::ThreadPool,
        samples: usize,
    ) -> R<Value> {
        let (pose, meta, exposure) = self.sample(frame)?;
        let (pixels, paths) = pool.install(|| {
            render::frame_with_quality(
                &self.asset,
                &pose,
                &[],
                self.spec.width,
                self.spec.height,
                2,
                exposure,
                None,
                samples,
            )
            .map_err(|err| err.to_string())
        })?;
        atomic(dst, false, |tmp| {
            Ok(render::save(
                tmp,
                self.spec.width,
                self.spec.height,
                &pixels,
            )?)
        })?;
        let mut meta = meta;
        meta["coverage_samples"] = json!(samples);
        meta["visibility_backend"] = json!(paths.visibility);
        meta["shading_backend"] = json!(paths.shading);
        Ok(meta)
    }
    fn summary(&self) -> Value {
        json!({"schema":1,"experimental":true,"width":self.spec.width,"height":self.spec.height,"fps":self.spec.fps,"total_frames":self.total,
               "coverage_samples":9,"exposure_ev":self.spec.exposure_ev,
               "shots":self.shots.iter().map(|s|json!({"id":s.shot.id,"camera":s.shot.camera,"start_frame":s.at,"end_exclusive":s.at+s.shot.frames,
                   "override_keys":s.keys.len(),"lights":s.shot.lights.keys().collect::<Vec<_>>() })).collect::<Vec<_>>() })
    }
}

pub(super) fn run(args: &[String]) -> R<()> {
    let verb = args.first().map(String::as_str).unwrap_or("help");
    if matches!(verb, "help" | "--help" | "-h") {
        println!("{HELP}");
        return Ok(());
    }
    let allowed: &[&str] = match verb {
        "inspect" => &["format", "frame"],
        "expand" => &["format"],
        "preview" => &["format", "frame", "output", "threads", "quality"],
        "render" => &["format", "output", "threads", "quality"],
        _ => return Err("expected scene sequence inspect, expand, preview or render".into()),
    };
    let path =
        Path::new(args.get(1).ok_or("scene sequence requires PROJECT.json")?).canonicalize()?;
    let root = path.parent().ok_or("sequence project has no directory")?;
    let opt = Opt::parse(&args[2..], allowed, &[])?;
    let json = opt.json()?;
    let spec: Spec = serde_json::from_slice(&catalog::read_in(&path, 1 << 20, Some(root))?)?;
    let seq = Sequence::new(&spec, root)?;
    if verb == "expand" {
        println!(
            "{}",
            json!({"schema":1,"experimental":true,"framing_by_shot":seq.shots.iter().map(|s|(&s.shot.id,(!s.keys.is_empty()).then(||json!({"kind":"keys","keys":s.keys})))).collect::<BTreeMap<_,_>>() })
        );
        return Ok(());
    }
    let mut result = seq.summary();
    if verb == "inspect" {
        if let Some(f) = opt.get("frame") {
            result["sample"] = seq.sample(f.parse()?)?.1;
        }
    }
    if matches!(verb, "preview" | "render") {
        let threads = opt.val("threads", 1usize)?;
        expect(
            (1..=8).contains(&threads),
            "scene sequence --threads must be 1..8",
        )?;
        // The default keeps the historical nine-sample balanced path, so an
        // existing project renders the same pixels it always did.
        let (quality, samples) = match opt.get("quality").unwrap_or("balanced") {
            "preview" => ("preview", 4usize),
            "balanced" => ("balanced", 9),
            "max" => ("max", 25),
            other => {
                return Err(
                    format!("scene sequence --quality must be preview, balanced or max, not {other}")
                        .into(),
                )
            }
        };
        result["render_options"] = json!({
            "quality": quality,
            "coverage_samples": samples,
            "threads": threads,
            "backend_requested": "reference",
        });
        let dst = Path::new(
            opt.get("output")
                .ok_or("scene sequence preview/render requires --output")?,
        );
        expect(
            !sequence::exists(dst)?,
            "scene sequence requires a new output",
        )?;
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(threads)
            .build()?;
        if verb == "preview" {
            expect(
                dst.extension().is_some_and(|s| s == "png"),
                "sequence preview must end in .png",
            )?;
            let frame = opt
                .get("frame")
                .ok_or("sequence preview requires --frame")?
                .parse()?;
            result["sample"] = seq.save(dst, frame, &pool, samples)?;
        } else {
            fs::create_dir(dst)?;
            for frame in 0..seq.total {
                seq.save(&sequence::frame_path(dst, frame), frame, &pool, samples)?;
            }
        }
        result["output"] = serde_json::json!(dst);
    }
    if json {
        println!("{result}");
    } else {
        println!(
            "3D sequence {verb}: {} shots, {} frames at {} fps, {}x{}",
            seq.shots.len(),
            seq.total,
            spec.fps,
            spec.width,
            spec.height
        );
        if let Some(sample) = result.get("sample") {
            println!(
                "Frame {}: shot {}, camera {}, source time {} s, exposure {} EV",
                sample["project_frame"],
                sample["shot"],
                sample["camera"],
                sample["source_seconds"],
                sample["exposure_ev"]
            );
        }
    }
    Ok(())
}

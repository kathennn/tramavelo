//! Experimental deterministic 2D motion graphics for local assets.
mod camera;
mod captions;
mod effects;
mod format;
mod geom;
mod preset;
mod svg;
pub use preset::expand as expand_presets;
mod text;

pub use captions::{
    convert_cues, group_cues, validate_cue_json, CaptionOverlay, CaptionSpec, FONT_LICENSE,
};
use format::*;
use std::{
    collections::{BTreeMap, HashMap},
    fs,
    io::{Cursor, Read},
    path::{Component, Path, PathBuf},
    sync::Arc,
};
use crate::{Asset, Pose as GltfPose, Projection};
use glam::Vec3;
use tiny_skia as sk;

pub type MotionResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;

/// The glTF frame an anchored motion layer is projected into: the animated
/// pose, the camera it was rendered with, and the per-pixel depth that decides
/// whether 3D geometry hides the layer.
struct AnchorContext<'a> {
    asset: &'a Asset,
    pose: &'a GltfPose,
    depth: &'a [f32],
    width: usize,
    height: usize,
}

impl AnchorContext<'_> {
    fn project(&self, anchor: &AnchorSpec) -> MotionResult<Option<(f32, f32, f32)>> {
        let (_, projection, camera_world) = self
            .pose
            .cameras
            .first()
            .ok_or("no selected glTF camera for anchored motion layer")?;
        let Projection::Perspective { yfov, near, far, .. } = *projection else {
            return Err("glTF anchors require a perspective camera".into());
        };
        let node_world = self.asset.node_world_transform(self.pose, &anchor.node)?;
        let world = node_world.transform_point3(Vec3::from_array(anchor.position));
        valid(world.is_finite(), "non-finite glTF anchor position")?;
        let eye = camera_world.inverse().transform_point3(world);
        valid(eye.is_finite(), "non-finite projected glTF anchor")?;
        let distance = -eye.z;
        if distance < near || far.is_some_and(|f| distance > f) {
            return Ok(None);
        }
        let focal = self.height as f32 * 0.5 / (yfov * 0.5).tan();
        let x = self.width as f32 * 0.5 + eye.x / distance * focal;
        let y = self.height as f32 * 0.5 - eye.y / distance * focal;
        let inv_depth = 1. / distance;
        valid(
            bounded(&[x, y, inv_depth]),
            "projected glTF anchor exceeds motion coordinate limits",
        )?;
        Ok(Some((x, y, inv_depth)))
    }

    /// `inv_depth` is 1/distance, while the renderer's buffer stores the view
    /// distance itself (and infinity for the background), so compare distances.
    fn occludes(&self, x: usize, y: usize, inv_depth: f32) -> bool {
        let surface = self.depth[y * self.width + x];
        let distance = 1. / inv_depth;
        let bias = distance * 0.002 + 0.0001;
        surface < distance - bias
    }

    /// Clear the layer's pixels where 3D geometry sits in front of the anchor.
    fn mask(&self, pixmap: &mut sk::Pixmap, origin_x: usize, origin_y: usize, inv_depth: f32) {
        let width = pixmap.width() as usize;
        let height = pixmap.height() as usize;
        for y in 0..height {
            for x in 0..width {
                let (global_x, global_y) = (origin_x + x, origin_y + y);
                let offset = (y * width + x) * 4;
                if global_x < self.width
                    && global_y < self.height
                    && pixmap.data()[offset + 3] != 0
                    && self.occludes(global_x, global_y, inv_depth)
                {
                    pixmap.data_mut()[offset..offset + 4].fill(0);
                }
            }
        }
    }
}
const MAX_MS: u32 = 10_000_000;
const MAX_ASSET_BYTES: u64 = 256 << 20;
const MAX_DECODED_BYTES: u64 = 256 << 20;
const COORD: f32 = 32768.;

#[derive(Clone, Copy, Debug, serde::Serialize)]
pub struct Info {
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames: usize,
    pub layers: usize,
    pub sampled_vectors: bool,
    /// True when the scene has a keyframed camera.
    pub camera: bool,
    /// Animated counters in the scene.
    pub counters: usize,
    /// Text and caption layers drawn with an outline or a shadow.
    pub outlined_text: usize,
    /// Paths drawn with trim or animated dashes.
    pub animated_paths: usize,
    /// Instances drawn by instance layers.
    pub instances: usize,
    /// Particles per frame drawn by particle emitters.
    pub particles: usize,
    /// Compiled layer effects in the scene.
    pub effects: usize,
    /// What those effects cost per frame: `none`, `light`, `moderate` or `heavy`.
    pub effects_cost: &'static str,
}

/// Effects run on their own full-canvas pass, so a handful of them already
/// changes what a scene costs to render.
fn effects_cost_class(effects: usize) -> &'static str {
    match effects {
        0 => "none",
        1..=2 => "light",
        3..=6 => "moderate",
        _ => "heavy",
    }
}

pub struct Project {
    info: Info,
    background: Color,
    camera: Option<camera::CameraTrack>,
    layers: Vec<Node>,
    samples: Option<Samples>,
}

struct Node {
    start: u32,
    end: u32,
    pose: Pose,
    keys: Vec<PoseKey>,
    /// Whether the scene camera moves this layer, and by how much.
    camera: bool,
    parallax: f32,
    /// Ordered effect stack applied to this layer's pixels after it is drawn.
    effects: Vec<effects::Effect>,
    /// glTF node this layer is anchored to, if any.
    anchor: Option<AnchorSpec>,
    depth_test: bool,
    draw: Draw,
}

#[derive(Clone, Copy)]
struct PoseKey {
    at_ms: u32,
    pose: Pose,
    ease: Ease,
}

enum Draw {
    Group {
        layers: Vec<Node>,
        clip: Option<(sk::Path, f32)>,
        isolated: bool,
        effects: Option<Fx>,
    },
    Shape(ShapeDraw),
    Image(Arc<sk::Pixmap>),
    Text(text::Layout),
    Counter(CounterDraw),
    Instance(InstanceDraw),
    Particles(ParticlesDraw),
    Captions(text::Captions),
    Progress {
        width: f32,
        height: f32,
        radius: f32,
        track: Color,
        bar: Color,
        from: u32,
        to: u32,
    },
}

struct ShapeDraw {
    path: sk::Path,
    /// Flattened arc-length geometry, built only when the path is trimmed.
    flat: Option<Arc<geom::FlatPath>>,
    trim: Option<TrimTrack>,
    /// Keyframed paths, interpolated per frame when present.
    morph: Option<MorphTrack>,
    fill: Option<sk::Paint<'static>>,
    stroke: Option<StrokeDraw>,
}

struct StrokeDraw {
    paint: sk::Paint<'static>,
    width: f32,
    dash: Option<Vec<f32>>,
    offset: Option<DashTrack>,
}

struct TrimTrack {
    keys: Vec<(u32, TrimRange, Ease)>,
}

impl TrimTrack {
    fn at(&self, t: f64) -> (f32, f32) {
        let i = self.keys.partition_point(|k| f64::from(k.0) <= t);
        if i == 0 {
            return (self.keys[0].1.from, self.keys[0].1.to);
        }
        let (at, a, _) = self.keys[i - 1];
        let Some(&(next, b, ease)) = self.keys.get(i) else {
            return (a.from, a.to);
        };
        let f = ease.sample(fraction(t, at, next));
        (
            a.from + (b.from - a.from) * f,
            a.to + (b.to - a.to) * f,
        )
    }
}

struct MorphTrack {
    keys: Vec<(u32, Vec<Op>, Ease)>,
}

impl MorphTrack {
    fn at(&self, t: f64) -> Vec<Op> {
        let i = self.keys.partition_point(|k| f64::from(k.0) <= t);
        if i == 0 {
            return self.keys[0].1.clone();
        }
        let (at, a, _) = &self.keys[i - 1];
        let Some((next, b, ease)) = self.keys.get(i) else {
            return a.clone();
        };
        let f = ease.sample(fraction(t, *at, *next));
        a.iter()
            .zip(b.iter())
            .map(|(from, to)| lerp_op(*from, *to, f))
            .collect()
    }
    fn first(&self) -> Vec<Op> {
        self.keys[0].1.clone()
    }
}

/// Interpolates two operations of the same kind, coordinate by coordinate.
fn lerp_op(a: Op, b: Op, f: f32) -> Op {
    fn pair(x: [f32; 2], y: [f32; 2], f: f32) -> [f32; 2] {
        [x[0] + (y[0] - x[0]) * f, x[1] + (y[1] - x[1]) * f]
    }
    match (a, b) {
        (Op::Move(x), Op::Move(y)) => Op::Move(pair(x, y, f)),
        (Op::Line(x), Op::Line(y)) => Op::Line(pair(x, y, f)),
        (Op::Quad(x), Op::Quad(y)) => Op::Quad([
            x[0] + (y[0] - x[0]) * f,
            x[1] + (y[1] - x[1]) * f,
            x[2] + (y[2] - x[2]) * f,
            x[3] + (y[3] - x[3]) * f,
        ]),
        (Op::Cubic(x), Op::Cubic(y)) => Op::Cubic([
            x[0] + (y[0] - x[0]) * f,
            x[1] + (y[1] - x[1]) * f,
            x[2] + (y[2] - x[2]) * f,
            x[3] + (y[3] - x[3]) * f,
            x[4] + (y[4] - x[4]) * f,
            x[5] + (y[5] - x[5]) * f,
        ]),
        _ => Op::Close,
    }
}

struct DashTrack {
    keys: Vec<(u32, f32, Ease)>,
}

impl DashTrack {
    fn at(&self, t: f64) -> f32 {
        let i = self.keys.partition_point(|k| f64::from(k.0) <= t);
        if i == 0 {
            return self.keys[0].1;
        }
        let (at, a, _) = self.keys[i - 1];
        let Some(&(next, b, ease)) = self.keys.get(i) else {
            return a;
        };
        a + (b - a) * ease.sample(fraction(t, at, next))
    }
}

struct CounterSpec {
    from: f64,
    to: f64,
    from_ms: u32,
    to_ms: u32,
    decimals: u8,
    group: Grouping,
    prefix: String,
    suffix: String,
    template: Option<String>,
    ease: Ease,
}

struct CounterDraw {
    spec: CounterSpec,
    layouts: HashMap<String, Arc<text::Layout>>,
    fallback: Arc<text::Layout>,
}

/// One authored group drawn at many transforms.
struct InstanceDraw {
    node: Box<Node>,
    placements: Vec<Pose>,
}

struct ParticleSpec {
    seed: u32,
    count: u32,
    start_ms: u32,
    gravity: f32,
    drag: f32,
    lifetime_ms: u32,
    velocity: [[f32; 2]; 2],
    scale: [f32; 2],
    spin: [f32; 2],
    origin: [f32; 2],
}

struct ParticlesDraw {
    node: Box<Node>,
    spec: ParticleSpec,
}

/// Compiled layer effects.
struct Fx {
    blur: f32,
    shadow: Option<(Color, f32, f32, f32, f32)>,
    glow: Option<(Color, f32, f32)>,
    blend: sk::BlendMode,
}

fn blend_mode(b: Blend) -> sk::BlendMode {
    match b {
        Blend::Over => sk::BlendMode::SourceOver,
        Blend::Multiply => sk::BlendMode::Multiply,
        Blend::Screen => sk::BlendMode::Screen,
        Blend::Overlay => sk::BlendMode::Overlay,
        Blend::Darken => sk::BlendMode::Darken,
        Blend::Lighten => sk::BlendMode::Lighten,
        Blend::Add => sk::BlendMode::Plus,
    }
}

fn compile_fx(effects: Effects) -> MotionResult<Fx> {
    valid(
        (0. ..=64.).contains(&effects.blur),
        "layer blur must be 0..=64 pixels",
    )?;
    let shadow = effects
        .shadow
        .map(|s| {
            valid(
                [s.dx, s.dy, s.blur]
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 512.)
                    && (0. ..=1.).contains(&s.opacity),
                "shadow dx, dy, blur or opacity out of range",
            )?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>((s.color, s.dx, s.dy, s.blur, s.opacity))
        })
        .transpose()?;
    let glow = effects
        .glow
        .map(|g| {
            valid(
                g.blur.is_finite()
                    && (0. ..=256.).contains(&g.blur)
                    && (0. ..=1.).contains(&g.opacity),
                "glow blur or opacity out of range",
            )?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>((g.color, g.blur, g.opacity))
        })
        .transpose()?;
    Ok(Fx {
        blur: effects.blur,
        shadow,
        glow,
        blend: blend_mode(effects.blend),
    })
}

/// Box blur of a premultiplied RGBA pixmap, three passes per axis.
///
/// Each pass is a sliding window over a running sum, so the cost is linear in
/// the pixel count instead of scaling with the radius.
/// Scales a premultiplied pixmap by the coverage in `mask`, channel by channel.
fn multiply_alpha(dst: &mut sk::Pixmap, mask: &sk::Pixmap) {
    if dst.width() != mask.width() || dst.height() != mask.height() {
        return;
    }
    let out = dst.data_mut();
    for (px, m) in out.chunks_exact_mut(4).zip(mask.data().chunks_exact(4)) {
        let a = u16::from(m[3]);
        if a == 255 {
            continue;
        }
        for c in px.iter_mut() {
            *c = ((u16::from(*c) * a + 127) / 255) as u8;
        }
    }
}

fn blur_pixmap(src: &sk::Pixmap, radius: f32) -> sk::Pixmap {
    let (w, h) = (src.width() as usize, src.height() as usize);
    let r = radius.round() as usize;
    if r == 0 || w == 0 || h == 0 {
        return src.to_owned();
    }
    let mut data: Vec<f32> = src.data().iter().map(|v| f32::from(*v)).collect();
    let mut tmp = vec![0f32; data.len()];
    let mut row = vec![0f32; w * 4];
    let mut column = vec![0f32; h * 4];
    for _ in 0..3 {
        for y in 0..h {
            row.copy_from_slice(&data[y * w * 4..(y + 1) * w * 4]);
            for c in 0..4 {
                let mut sum: f32 = (0..=r.min(w - 1)).map(|x| row[x * 4 + c]).sum();
                let mut count = (r.min(w - 1) + 1) as f32;
                for x in 0..w {
                    tmp[(y * w + x) * 4 + c] = sum / count;
                    if x + r + 1 < w {
                        sum += row[(x + r + 1) * 4 + c];
                        count += 1.;
                    }
                    if x >= r {
                        sum -= row[(x - r) * 4 + c];
                        count -= 1.;
                    }
                }
            }
        }
        for x in 0..w {
            for y in 0..h {
                for c in 0..4 {
                    column[y * 4 + c] = tmp[(y * w + x) * 4 + c];
                }
            }
            for c in 0..4 {
                let mut sum: f32 = (0..=r.min(h - 1)).map(|y| column[y * 4 + c]).sum();
                let mut count = (r.min(h - 1) + 1) as f32;
                for y in 0..h {
                    data[(y * w + x) * 4 + c] = sum / count;
                    if y + r + 1 < h {
                        sum += column[(y + r + 1) * 4 + c];
                        count += 1.;
                    }
                    if y >= r {
                        sum -= column[(y - r) * 4 + c];
                        count -= 1.;
                    }
                }
            }
        }
    }
    let bytes: Vec<u8> = data.into_iter().map(|v| v.clamp(0., 255.) as u8).collect();
    sk::Pixmap::from_vec(bytes, sk::IntSize::from_wh(w as u32, h as u32).unwrap())
        .unwrap_or_else(|| src.to_owned())
}

/// Replace the colour of a pixmap with `color`, keeping its coverage.
fn tint(src: &sk::Pixmap, color: Color) -> sk::Pixmap {
    let mut data = src.data().to_vec();
    for px in data.chunks_exact_mut(4) {
        let a = px[3];
        let m = |c: u8| ((u32::from(c) * u32::from(a) + 127) / 255) as u8;
        px[0] = m(color[0]);
        px[1] = m(color[1]);
        px[2] = m(color[2]);
        px[3] = ((u32::from(color[3]) * u32::from(a) + 127) / 255) as u8;
    }
    sk::Pixmap::from_vec(data, sk::IntSize::from_wh(src.width(), src.height()).unwrap()).unwrap_or_else(|| src.to_owned())
}

struct Samples {
    data: Vec<u8>,
    index: Vec<(usize, usize)>,
}

impl Samples {
    fn new(data: Vec<u8>, frames: usize) -> MotionResult<Self> {
        let mut index = Vec::with_capacity(frames);
        let mut offset = 0;
        for line in data.split_inclusive(|&b| b == b'\n') {
            valid(index.len()<frames && line.len()<=1<<20 && !line.iter().all(u8::is_ascii_whitespace),"sampled vector NDJSON must have one nonempty line per frame, at most 1 MiB per line")?;
            index.push((offset, offset + line.len()));
            offset += line.len();
        }
        valid(
            index.len() == frames,
            "sampled vector frame count disagrees with scene",
        )?;
        Ok(Self { data, index })
    }
    fn frame(&self, index: usize) -> MotionResult<Vec<Node>> {
        let (from, to) = self.index[index];
        let layers = serde_json::from_slice(&self.data[from..to])
            .map_err(|e| format!("sampled vector frame {index}: {e}"))?;
        Builder::new(PathBuf::new(), true)
            .layers(layers, 0)
            .map_err(|e| format!("sampled vector frame {index}: {e}").into())
    }
}

struct Builder {
    root: PathBuf,
    nodes: usize,
    bytes: u64,
    decoded: u64,
    images: BTreeMap<PathBuf, Arc<sk::Pixmap>>,
    artworks: BTreeMap<PathBuf, Arc<svg::Artwork>>,
    text: text::Compiler,
    samples_only: bool,
    project_end_ms: u32,
    canvas: Option<[u32; 2]>,
    fps: u32,
    frames: usize,
    counters: usize,
    outlined_text: usize,
    animated_paths: usize,
    instances: usize,
    particles: usize,
    effect_presets: BTreeMap<String, Vec<EffectSpec>>,
    effect_count: usize,
}

fn alpha_bounds(pixmap: &sk::Pixmap) -> Option<(usize, usize, usize, usize)> {
    let width = pixmap.width() as usize;
    let mut min_x = width;
    let mut min_y = pixmap.height() as usize;
    let mut max_x = 0usize;
    let mut max_y = 0usize;
    let mut found = false;
    for (index, pixel) in pixmap.data().chunks_exact(4).enumerate() {
        if pixel[3] != 0 {
            let x = index % width;
            let y = index / width;
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x + 1);
            max_y = max_y.max(y + 1);
            found = true;
        }
    }
    found.then_some((min_x, min_y, max_x, max_y))
}

fn valid(ok: bool, msg: &str) -> MotionResult<()> {
    if ok {
        Ok(())
    } else {
        Err(msg.to_owned().into())
    }
}
fn read_limited(path: &Path, limit: u64) -> MotionResult<Vec<u8>> {
    let meta = fs::metadata(path)?;
    valid(
        meta.is_file() && meta.len() <= limit,
        "motion input is not a regular file within its byte budget",
    )?;
    let file = fs::File::open(path)?;
    valid(
        file.metadata()?.is_file(),
        "motion input is not a regular file",
    )?;
    let mut data = Vec::with_capacity(meta.len() as usize);
    file.take(limit + 1).read_to_end(&mut data)?;
    valid(
        data.len() as u64 <= limit,
        "motion input exceeds its byte budget",
    )?;
    Ok(data)
}
fn bounded(values: &[f32]) -> bool {
    values.iter().all(|x| x.is_finite() && x.abs() <= COORD)
}
fn valid_time(time: u32) -> bool {
    time <= MAX_MS
}
fn fraction(t: f64, from: u32, to: u32) -> f32 {
    ((t - f64::from(from)) / f64::from(to - from)).clamp(0., 1.) as f32
}
fn color(raw: Color) -> sk::Color {
    sk::Color::from_rgba8(raw[0], raw[1], raw[2], raw[3])
}
fn solid(raw: Color) -> sk::Paint<'static> {
    let mut p = sk::Paint::default();
    p.set_color(color(raw));
    p
}

#[doc(hidden)]
pub fn local_scene_files(path: &Path) -> MotionResult<Vec<String>> {
    fn collect(layers: &[Layer], files: &mut Vec<String>) {
        for layer in layers {
            match &layer.content {
                Content::Group { layers, .. } => collect(layers, files),
                Content::Image { file } => files.push(file.clone()),
                Content::Captions(spec) => files.extend(spec.file.iter().cloned()),
                _ => (),
            }
        }
    }
    let scene: Scene = serde_json::from_slice(&read_limited(path, 16 << 20)?)?;
    let mut files: Vec<_> = scene
        .fonts
        .into_values()
        .chain(scene.sampled_vectors)
        .collect();
    collect(&scene.layers, &mut files);
    Ok(files)
}

impl Project {
    /// Reads a schema-1 JSON scene and preloads validated local fonts and images.
    pub fn open(path: &Path) -> MotionResult<Self> {
        let root = fs::canonicalize(
            path.parent()
                .filter(|p| !p.as_os_str().is_empty())
                .unwrap_or(Path::new(".")),
        )?;
        let scene: Scene = serde_json::from_slice(&read_limited(path, 16 << 20)?)?;
        valid(
            scene.schema == 1,
            "unsupported motion schema; expected schema 1",
        )?;
        valid(
            (16..=3840).contains(&scene.width)
                && (16..=3840).contains(&scene.height)
                && scene.width * scene.height <= 8_300_000,
            "motion canvas outside dimension or pixel limit",
        )?;
        valid(
            (1..=120).contains(&scene.fps)
                && (1..=10_000).contains(&scene.frames)
                && (scene.frames as u64) * 1000 <= u64::from(scene.fps) * u64::from(MAX_MS),
            "motion needs 1..120 fps, 1..10000 frames and a bounded duration",
        )?;
        valid(
            scene.background[3] == 255,
            "motion background must be opaque (alpha 255)",
        )?;
        valid(
            scene.fonts.len() <= 16
                && (!scene.layers.is_empty() || scene.sampled_vectors.is_some()),
            "motion needs layers and at most 16 fonts",
        )?;
        let mut build = Builder::new(root, false);
        for (name, specs) in &scene.effect_presets {
            valid(
                !name.is_empty()
                    && name.len() <= 64
                    && !specs.is_empty()
                    && specs.len() <= 8,
                "each named effect preset must contain 1..=8 effects",
            )?;
            for spec in specs {
                effects::Effect::compile(spec.clone(), 0, MAX_MS)?;
            }
        }
        build.effect_presets = scene.effect_presets.clone();
        build.canvas = Some([scene.width, scene.height]);
        build.fps = scene.fps;
        build.frames = scene.frames;
        build.project_end_ms = (scene.frames as u64 * 1000).div_ceil(u64::from(scene.fps)) as u32;
        build.fonts(&scene.fonts)?;
        let layers = build.layers(scene.layers, 0)?;
        let samples = scene
            .sampled_vectors
            .map(|name| {
                let path = build.asset(&name)?;
                Samples::new(build.read(&path, MAX_ASSET_BYTES)?, scene.frames)
            })
            .transpose()?;
        let camera = scene
            .camera
            .map(|c| {
                build.camera(
                    c,
                    [scene.width as f32 * 0.5, scene.height as f32 * 0.5],
                )
            })
            .transpose()?;
        Ok(Self {
            info: Info {
                width: scene.width,
                height: scene.height,
                fps: scene.fps,
                frames: scene.frames,
                layers: build.nodes,
                sampled_vectors: samples.is_some(),
                camera: camera.is_some(),
                counters: build.counters,
                outlined_text: build.outlined_text,
                animated_paths: build.animated_paths,
                instances: build.instances,
                particles: build.particles,
                effects: build.effect_count,
                effects_cost: effects_cost_class(build.effect_count),
            },
            background: scene.background,
            camera,
            layers,
            samples,
        })
    }

    pub fn info(&self) -> Info {
        self.info
    }

    /// Check every imported vector sample, without drawing pixel data.
    pub fn check_samples(&self) -> MotionResult<()> {
        if let Some(s) = &self.samples {
            for i in 0..self.info.frames {
                s.frame(i)?;
            }
        }
        Ok(())
    }

    /// Render a zero-based frame as opaque, row-major RGB8.
    pub fn frame(&self, index: usize) -> MotionResult<Vec<u8>> {
        let mut out = sk::Pixmap::new(self.info.width, self.info.height)
            .ok_or("cannot allocate motion canvas")?;
        out.fill(color(self.background));
        self.draw_layers(index, &mut out, None)?;
        Ok(out
            .data()
            .chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect())
    }

    /// Composite one frame over an existing opaque, row-major RGB8 canvas.
    ///
    /// The scene background is ignored: only its layers are drawn, with
    /// source-over alpha, which is what a 2D overlay on a glTF frame needs.
    pub fn render_over(&self, index: usize, base_rgb: &mut [u8]) -> MotionResult<()> {
        self.render_over_with_context(index, base_rgb, None)
    }

    /// Composite a frame using the animated glTF pose and its depth buffer, so
    /// layers anchored to a node follow it and can be hidden by geometry.
    pub fn render_over_anchored(
        &self,
        index: usize,
        base_rgb: &mut [u8],
        asset: &Asset,
        pose: &GltfPose,
        depth: &[f32],
    ) -> MotionResult<()> {
        let context = AnchorContext {
            asset,
            pose,
            depth,
            width: self.info.width as usize,
            height: self.info.height as usize,
        };
        self.render_over_with_context(index, base_rgb, Some(&context))
    }

    /// Whether any layer in this scene needs a glTF pose and depth buffer.
    pub fn has_anchors(&self) -> bool {
        self.layers.iter().any(Node::has_anchor)
    }

    fn render_over_with_context(
        &self,
        index: usize,
        base_rgb: &mut [u8],
        ctx: Option<&AnchorContext<'_>>,
    ) -> MotionResult<()> {
        if self.has_anchors() && ctx.is_none() {
            return Err("glTF-anchored motion layers require a glTF pose and depth buffer".into());
        }
        if ctx.is_some_and(|c| c.depth.len() != self.info.width as usize * self.info.height as usize)
        {
            return Err("glTF depth buffer must match the motion canvas dimensions".into());
        }
        let expected = self.info.width as usize * self.info.height as usize * 3;
        valid(
            base_rgb.len() == expected,
            "motion overlay canvas must match the scene dimensions in RGB8",
        )?;
        let mut overlay = sk::Pixmap::new(self.info.width, self.info.height)
            .ok_or("cannot allocate motion overlay")?;
        overlay.fill(sk::Color::from_rgba8(0, 0, 0, 0));
        self.draw_layers(index, &mut overlay, ctx)?;
        for (src, dst) in overlay
            .data()
            .chunks_exact(4)
            .zip(base_rgb.chunks_exact_mut(3))
        {
            // tiny-skia stores premultiplied RGBA, so this is source-over on RGB8.
            let inverse_alpha = 255 - u32::from(src[3]);
            for channel in 0..3 {
                dst[channel] = (u32::from(src[channel])
                    + (u32::from(dst[channel]) * inverse_alpha + 127) / 255)
                    .min(255) as u8;
            }
        }
        Ok(())
    }

    fn draw_layers(
        &self,
        index: usize,
        dst: &mut sk::Pixmap,
        ctx: Option<&AnchorContext<'_>>,
    ) -> MotionResult<()> {
        valid(
            index < self.info.frames,
            "motion frame is outside the scene",
        )?;
        let t = index as f64 * 1000. / f64::from(self.info.fps);
        let cam = self.camera.as_ref();
        if let Some(s) = &self.samples {
            for node in s.frame(index)? {
                node.render(t, dst, sk::Transform::identity(), 1., cam, false, ctx)?;
            }
        }
        for node in &self.layers {
            node.render(t, dst, sk::Transform::identity(), 1., cam, false, ctx)?;
        }
        Ok(())
    }
}

impl Builder {
    fn new(root: PathBuf, samples_only: bool) -> Self {
        Self {
            root,
            nodes: 0,
            bytes: 0,
            decoded: 0,
            images: BTreeMap::new(),
            artworks: BTreeMap::new(),
            text: text::Compiler::default(),
            samples_only,
            project_end_ms: MAX_MS,
            canvas: None,
            fps: 30,
            frames: 1,
            counters: 0,
            outlined_text: 0,
            animated_paths: 0,
            instances: 0,
            particles: 0,
            effect_presets: BTreeMap::new(),
            effect_count: 0,
        }
    }
    /// Compile a nested content as its own node, for instance and particle layers.
    fn child(&mut self, content: Content, depth: usize) -> MotionResult<Node> {
        let layer = Layer {
            start_ms: 0,
            end_ms: None,
            transform: Pose::default(),
            keys: Vec::new(),
            keys_inherit: false,
            presets: Vec::new(),
            effects: Vec::new(),
            anchor: None,
            camera: true,
            parallax: 1.,
            content,
        };
        self.layer(layer, depth + 1)
    }
    fn camera(&mut self, camera: Camera, centre: [f32; 2]) -> MotionResult<camera::CameraTrack> {
        camera::build(camera, centre)
    }
    fn compile_effects(
        &mut self,
        uses: Vec<EffectUse>,
        start: u32,
        end: u32,
    ) -> MotionResult<Vec<effects::Effect>> {
        if uses.is_empty() {
            return Ok(Vec::new());
        }
        valid(
            !self.samples_only,
            "sampled vector frames cannot use layer effects",
        )?;
        let mut specs = Vec::new();
        for use_ in uses {
            match use_ {
                EffectUse::Preset(name) => {
                    let preset = self
                        .effect_presets
                        .get(&name)
                        .ok_or_else(|| format!("unknown motion effect preset '{name}'"))?;
                    specs.extend(preset.iter().cloned());
                }
                EffectUse::Inline(spec) => specs.push(spec),
            }
        }
        valid(
            specs.len() <= 8,
            "a motion layer supports at most 8 effects after preset expansion",
        )?;
        self.effect_count = self
            .effect_count
            .checked_add(specs.len())
            .ok_or("motion effect count overflows")?;
        valid(
            self.effect_count <= 512,
            "motion scenes support at most 512 compiled layer effects",
        )?;
        specs
            .into_iter()
            .map(|spec| effects::Effect::compile(spec, start, end))
            .collect()
    }
    fn fonts(&mut self, fonts: &BTreeMap<String, String>) -> MotionResult<()> {
        valid(
            fonts.len() <= 16,
            "motion and captions support at most 16 custom fonts",
        )?;
        for (name, file) in fonts {
            let path = self.asset(file)?;
            let data = self.read(&path, 32 << 20)?;
            self.text.add_font(name.clone(), data)?;
        }
        Ok(())
    }
    fn captions(&mut self, spec: &CaptionSpec) -> MotionResult<text::Captions> {
        let external;
        let cues = match (&spec.cues, &spec.file) {
            (Some(cues), None) => cues,
            (None, Some(file)) => {
                let path = self.asset(file)?;
                external = captions::parse_file(&path, &self.read(&path, captions::MAX_CUE_FILE)?)?;
                &external
            }
            _ => return Err("captions require exactly one of cues or file".into()),
        };
        if let Some(p) = &spec.portrait {
            self.text.portrait(
                &spec.style,
                p,
                spec.pad,
                cues,
                self.canvas
                    .ok_or("portrait captions need a target canvas")?,
            )
        } else {
            self.text
                .captions(
                    &spec.style,
                    spec.active,
                    spec.highlight,
                    spec.pad,
                    spec.active_scale,
                    cues,
                )
        }
    }

    fn asset(&self, name: &str) -> MotionResult<PathBuf> {
        let rel = Path::new(name);
        valid(
            !name.is_empty()
                && !name.contains(['\\', ':'])
                && rel.components().all(|c| matches!(c, Component::Normal(_))),
            "motion asset must be a relative path inside the scene folder",
        )?;
        let path = fs::canonicalize(self.root.join(rel))?;
        valid(
            path.starts_with(&self.root),
            "motion asset resolves outside the scene folder",
        )?;
        Ok(path)
    }
    fn read(&mut self, path: &Path, per_asset: u64) -> MotionResult<Vec<u8>> {
        let bytes = read_limited(path, per_asset.min(MAX_ASSET_BYTES - self.bytes))?;
        self.bytes += bytes.len() as u64;
        Ok(bytes)
    }
    fn artwork(&mut self, name: &str) -> MotionResult<Arc<svg::Artwork>> {
        let path = self.asset(name)?;
        if let Some(art) = self.artworks.get(&path) {
            return Ok(Arc::clone(art));
        }
        valid(self.artworks.len() < 256, "motion has too many SVG files")?;
        let data = self.read(&path, 8 << 20)?;
        let text = String::from_utf8(data)?;
        let art = Arc::new(svg::parse(&text)?);
        self.artworks.insert(path, Arc::clone(&art));
        Ok(art)
    }
    fn image(&mut self, name: &str) -> MotionResult<Arc<sk::Pixmap>> {
        let path = self.asset(name)?;
        if let Some(p) = self.images.get(&path) {
            return Ok(Arc::clone(p));
        }
        valid(self.images.len() < 512, "motion has too many images")?;
        let data = self.read(&path, 32 << 20)?;
        let source = imgdec::ImageReader::with_format(
            Cursor::new(data.as_slice()),
            imgdec::ImageFormat::Png,
        );
        let (w, h) = source.into_dimensions()?;
        valid(
            w <= 4096 && h <= 4096,
            "motion PNG exceeds the dimension limit",
        )?;
        let size = u64::from(w) * u64::from(h) * 4;
        valid(
            size <= MAX_DECODED_BYTES - self.decoded,
            "motion PNG exceeds the decoded image budget",
        )?;
        let mut rgba = imgdec::load_from_memory_with_format(&data, imgdec::ImageFormat::Png)?
            .into_rgba8()
            .into_raw();
        for p in rgba.chunks_exact_mut(4) {
            for c in 0..3 {
                p[c] = ((u32::from(p[c]) * u32::from(p[3]) + 127) / 255) as u8;
            }
        }
        let p = Arc::new(
            sk::Pixmap::from_vec(
                rgba,
                sk::IntSize::from_wh(w, h).ok_or("invalid image size")?,
            )
            .ok_or("invalid image pixels")?,
        );
        self.decoded += size;
        self.images.insert(path, Arc::clone(&p));
        Ok(p)
    }
    fn layers(&mut self, layers: Vec<Layer>, depth: usize) -> MotionResult<Vec<Node>> {
        valid(depth <= 12, "motion groups deeper than 12 levels")?;
        layers
            .into_iter()
            .map(|layer| self.layer(layer, depth))
            .collect()
    }
    fn layer(&mut self, layer: Layer, depth: usize) -> MotionResult<Node> {
        self.nodes += 1;
        let id = self.nodes;
        self.compile_node(layer, depth)
            .map_err(|e| format!("motion layer {id}: {e}").into())
    }
    fn compile_node(&mut self, mut layer: Layer, depth: usize) -> MotionResult<Node> {
        valid(self.nodes <= 4096, "motion has more than 4096 layers")?;
        let layer_start = layer.start_ms;
        let end = layer.end_ms.unwrap_or(MAX_MS);
        valid(
            layer.start_ms < end && valid_time(end),
            "invalid layer start/end",
        )?;
        layer.transform.validate()?;
        if !layer.presets.is_empty() {
            valid(
                !self.samples_only,
                "sampled vector frames cannot use named layer presets",
            )?;
            valid(
                layer.keys.is_empty(),
                "a layer cannot mix named presets with authored transform keys",
            )?;
            layer.keys = preset::keys(
                layer.start_ms,
                end.min(self.project_end_ms),
                layer.transform,
                &layer.presets,
            )?;
        }
        valid(layer.keys.len() <= 4096, "too many transform keys")?;
        valid(
            layer.parallax.is_finite() && (0. ..=4.).contains(&layer.parallax),
            "layer parallax must be between 0 and 4",
        )?;
        let mut prev = None;
        for k in &layer.keys {
            validate_partial(&k.transform)?;
            valid(
                k.at_ms >= layer.start_ms && k.at_ms <= end && prev.is_none_or(|p| p < k.at_ms),
                "transform keys must be unique, sorted, and inside their layer interval",
            )?;
            prev = Some(k.at_ms);
        }
        let mut keys = Vec::with_capacity(layer.keys.len());
        let mut cursor = layer.transform;
        for k in &layer.keys {
            cursor = if layer.keys_inherit {
                k.transform.inherit(cursor)
            } else {
                k.transform.absolute()
            };
            cursor.validate()?;
            keys.push(PoseKey {
                at_ms: k.at_ms,
                pose: cursor,
                ease: k.ease,
            });
        }
        if self.samples_only {
            valid(
                matches!(
                    &layer.content,
                    Content::Group { .. } | Content::Shape { .. }
                ),
                "sampled vectors can only contain vector shapes and groups",
            )?;
        }
        let draw = match layer.content {
            Content::Group {
                layers,
                clip,
                isolated,
                effects,
            } => {
                valid(
                    (clip.is_none() && !isolated) || depth < 2,
                    "isolated/clipped groups are allowed only at the first two levels",
                )?;
                let clip = clip
                    .map(|c| {
                        Ok::<_, Box<dyn std::error::Error + Send + Sync>>(match c {
                            Clip::Rect([x, y, w, h]) => {
                                rect_check(x, y, w, h, 0.)?;
                                (rounded(x, y, w, h, 0.).ok_or("invalid group clip")?, 0.)
                            }
                            Clip::Shape { shape, feather } => {
                                valid(
                                    (0. ..=64.).contains(&feather) && feather.is_finite(),
                                    "clip feather must be 0..=64 pixels",
                                )?;
                                (shape_path(shape)?, feather)
                            }
                        })
                    })
                    .transpose()?;
                let effects = effects.map(compile_fx).transpose()?;
                if let Some(fx) = &effects {
                    // A group's effect map is one pass per effect it names.
                    self.effect_count += usize::from(fx.blur > 0.)
                        + usize::from(fx.shadow.is_some())
                        + usize::from(fx.glow.is_some());
                }
                if effects.is_some() {
                    valid(
                        depth < 2,
                        "layer effects are allowed only at the first two levels",
                    )?;
                }
                Draw::Group {
                    layers: self.layers(layers, depth + 1)?,
                    clip,
                    isolated: isolated || effects.is_some(),
                    effects,
                }
            }
            Content::Shape {
                shape,
                fill,
                stroke,
            } => {
                valid(
                    fill.is_some() || stroke.is_some(),
                    "shape needs fill or stroke",
                )?;
                let (shape, trim, morph) = match shape {
                    Shape::Path { ops, morph, trim } => (
                        Shape::Path {
                            ops,
                            morph: None,
                            trim: None,
                        },
                        trim,
                        morph,
                    ),
                    other => (other, None, None),
                };
                let morph = match morph {
                    None => None,
                    Some(keys) => {
                        self.animated_paths += 1;
                        Some(compile_morph(&keys)?)
                    }
                };
                let path = match &morph {
                    Some(track) => path_from_ops(&track.first())?,
                    None => shape_path(shape)?,
                };
                let fill = fill.map(make_fill).transpose()?;
                let stroke = stroke.map(compile_stroke).transpose()?;
                let (flat, trim) = match trim {
                    None => (None, None),
                    Some(t) => {
                        self.animated_paths += 1;
                        (
                            Some(Arc::new(geom::flatten(&path)?)),
                            Some(compile_trim(t)?),
                        )
                    }
                };
                if stroke.as_ref().is_some_and(|s| s.offset.is_some()) {
                    self.animated_paths += 1;
                }
                Draw::Shape(ShapeDraw {
                    path,
                    flat,
                    trim,
                    morph,
                    fill,
                    stroke,
                })
            }
            Content::Image { file } => Draw::Image(self.image(&file)?),
            Content::Svg { file, fit } => {
                valid(
                    depth < 8,
                    "SVG artwork nests too deep",
                )?;
                let art = self.artwork(&file)?;
                let transform = svg::fit_transform(art.width, art.height, fit);
                let stroke_scale = transform.scale();
                let mut layers = Vec::with_capacity(art.items.len());
                for mut item in art.items.iter().map(|item| svg::Item {
                    ops: item.ops.clone(),
                    fill: item.fill,
                    stroke: item.stroke,
                }) {
                    svg::transform_item(&mut item, transform);
                    if let Some((_, width)) = item.stroke.as_mut() {
                        *width = (*width * stroke_scale).max(0.01);
                    }
                    let content = Content::Shape {
                        shape: Shape::Path {
                            ops: item.ops,
                            morph: None,
                            trim: None,
                        },
                        fill: item.fill.map(|color| Fill::Solid { color }),
                        stroke: item.stroke.map(|(color, width)| Stroke {
                            color,
                            width,
                            dash: None,
                            dash_offset: None,
                        }),
                    };
                    layers.push(self.child(content, depth + 1)?);
                }
                valid(!layers.is_empty(), "SVG has nothing to draw")?;
                Draw::Group {
                    layers,
                    clip: None,
                    isolated: false,
                    effects: None,
                }
            }
            Content::Text { text, style } => {
                if style.stroke.is_some() || style.shadow.is_some() {
                    self.outlined_text += 1;
                }
                Draw::Text(self.text.label(&style, &text)?)
            }
            Content::Counter {
                style,
                from,
                to,
                from_ms,
                to_ms,
                decimals,
                group,
                prefix,
                suffix,
                template,
                ease,
            } => {
                valid(
                    from_ms < to_ms && valid_time(to_ms),
                    "invalid counter time range",
                )?;
                valid(
                    decimals <= 6 && from.is_finite() && to.is_finite(),
                    "counter needs 0..=6 decimals and finite values",
                )?;
                valid(
                    prefix.len() <= 64 && suffix.len() <= 64,
                    "counter prefix and suffix are limited to 64 bytes",
                )?;
                let spec = CounterSpec {
                    from,
                    to,
                    from_ms,
                    to_ms,
                    decimals,
                    group,
                    prefix,
                    suffix,
                    template,
                    ease,
                };
                if style.stroke.is_some() || style.shadow.is_some() {
                    self.outlined_text += 1;
                }
                self.counters += 1;
                let mut layouts = HashMap::new();
                let fallback = Arc::new(self.text.label(&style, &spec.format(spec.value(0.)))?);
                for frame in 0..self.frames {
                    let t = frame as f64 * 1000. / f64::from(self.fps);
                    let text = spec.format(spec.value(t));
                    if !layouts.contains_key(&text) {
                        valid(
                            layouts.len() < 8192,
                            "a counter shows more than 8192 distinct values",
                        )?;
                        let layout = Arc::new(self.text.label(&style, &text)?);
                        layouts.insert(text, layout);
                    }
                }
                Draw::Counter(CounterDraw {
                    spec,
                    layouts,
                    fallback,
                })
            }
            Content::Instance {
                of,
                transforms,
                scatter,
            } => {
                let node = self.child(*of, depth)?;
                let mut placements = Vec::new();
                for p in &transforms {
                    validate_partial(p)?;
                    placements.push(p.absolute());
                }
                if let Some(s) = scatter {
                    valid(
                        placements.is_empty(),
                        "an instance layer uses transforms or scatter, not both",
                    )?;
                    valid(
                        (1..=5000).contains(&s.count),
                        "scatter count must be 1..=5000",
                    )?;
                    rect_check(s.area[0], s.area[1], s.area[2], s.area[3], 0.)?;
                    let scale = s.scale.unwrap_or([1., 1.]);
                    let rotate = s.rotate.unwrap_or([0., 0.]);
                    let opacity = s.opacity.unwrap_or([1., 1.]);
                    valid(
                        bounded(&[scale[0], scale[1], rotate[0], rotate[1]])
                            && (0. ..=1.).contains(&opacity[0])
                            && (0. ..=1.).contains(&opacity[1])
                            && opacity[0] <= opacity[1],
                        "scatter scale, rotation or opacity out of range",
                    )?;
                    for i in 0..s.count {
                        let unit = |salt: u32| {
                            camera::hash_unit(s.seed ^ salt, i as i64) * 0.5 + 0.5
                        };
                        placements.push(Pose {
                            x: s.area[0] + unit(1) * s.area[2],
                            y: s.area[1] + unit(2) * s.area[3],
                            scale_x: scale[0] + (scale[1] - scale[0]) * unit(3),
                            scale_y: scale[0] + (scale[1] - scale[0]) * unit(3),
                            rotate_deg: rotate[0] + (rotate[1] - rotate[0]) * unit(4),
                            opacity: opacity[0] + (opacity[1] - opacity[0]) * unit(5),
                        });
                    }
                }
                valid(
                    !placements.is_empty(),
                    "an instance layer needs transforms or a scatter",
                )?;
                self.instances += placements.len();
                Draw::Instance(InstanceDraw {
                    node: Box::new(node),
                    placements,
                })
            }
            Content::Particles {
                of,
                seed,
                count,
                start_ms,
                gravity,
                drag,
                lifetime_ms,
                velocity,
                scale,
                spin,
                origin,
            } => {
                valid(
                    (1..=5000).contains(&count),
                    "particle count must be 1..=5000",
                )?;
                valid(
                    (50..=60_000).contains(&lifetime_ms),
                    "particle lifetime must be 50..=60000 ms",
                )?;
                valid(
                    gravity.is_finite()
                        && gravity.abs() <= 20_000.
                        && drag.is_finite()
                        && (0. ..=50.).contains(&drag),
                    "particle gravity or drag out of range",
                )?;
                let velocity = velocity.unwrap_or([[-260., -520.], [260., -120.]]);
                valid(
                    bounded(&[
                        velocity[0][0], velocity[0][1], velocity[1][0], velocity[1][1],
                    ]) && velocity[0][0] <= velocity[1][0]
                        && velocity[0][1] <= velocity[1][1],
                    "particle velocity needs two sorted [x, y] ranges",
                )?;
                let scale = scale.unwrap_or([0.6, 1.2]);
                let spin = spin.unwrap_or([-180., 180.]);
                valid(
                    bounded(&[scale[0], scale[1], spin[0], spin[1]])
                        && scale[0] > 0.
                        && scale[0] <= scale[1],
                    "particle scale or spin out of range",
                )?;
                let origin = origin.unwrap_or([0., 0.]);
                valid(bounded(&origin), "invalid particle origin")?;
                let node = self.child(*of, depth)?;
                self.particles += count as usize;
                Draw::Particles(ParticlesDraw {
                    node: Box::new(node),
                    spec: ParticleSpec {
                        seed,
                        count,
                        // Frames carry absolute project time, so a burst on a
                        // layer that starts later must add that start.
                        start_ms: start_ms.saturating_add(layer_start),
                        gravity,
                        drag,
                        lifetime_ms,
                        velocity,
                        scale,
                        spin,
                        origin,
                    },
                })
            }
            Content::Captions(spec) => {
                if spec.style.stroke.is_some() || spec.style.shadow.is_some() {
                    self.outlined_text += 1;
                }
                valid(spec.portrait.is_none()||(depth==0&&layer.transform==Pose::default()&&layer.keys.is_empty()),"portrait captions require a top-level layer without a transform or transform keys")?;
                Draw::Captions(self.captions(&spec)?)
            }
            Content::Progress {
                width,
                height,
                radius,
                track,
                bar,
                from_ms,
                to_ms,
            } => {
                rect_check(0., 0., width, height, radius)?;
                valid(
                    from_ms < to_ms && valid_time(to_ms),
                    "invalid progress time range",
                )?;
                Draw::Progress {
                    width,
                    height,
                    radius,
                    track,
                    bar,
                    from: from_ms,
                    to: to_ms,
                }
            }
        };
        let effects = self.compile_effects(layer.effects, layer.start_ms, end)?;
        let anchor = layer.anchor;
        if let Some(anchor) = &anchor {
            valid(
                !self.samples_only,
                "sampled vector frames cannot use glTF anchors",
            )?;
            valid(
                depth == 0,
                "glTF anchors are limited to top-level motion layers",
            )?;
            valid(
                !anchor.node.is_empty() && anchor.node.len() <= 256,
                "glTF anchor node name must contain 1..=256 bytes",
            )?;
            valid(
                bounded(&anchor.position),
                "invalid glTF anchor local position",
            )?;
        }
        Ok(Node {
            start: layer.start_ms,
            end,
            pose: layer.transform,
            keys,
            camera: layer.camera,
            parallax: layer.parallax,
            effects,
            depth_test: anchor.as_ref().is_none_or(|a| a.depth_test),
            anchor,
            draw,
        })
    }
}

impl Pose {
    fn validate(self) -> MotionResult<()> {
        valid(
            bounded(&[self.x, self.y, self.rotate_deg])
                && [self.scale_x, self.scale_y]
                    .iter()
                    .all(|x| x.is_finite() && x.abs() <= 512.)
                && (0.0..=1.0).contains(&self.opacity),
            "invalid layer transform or opacity",
        )
    }
    fn mix(self, b: Self, t: f32) -> Self {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Self {
            x: m(self.x, b.x),
            y: m(self.y, b.y),
            scale_x: m(self.scale_x, b.scale_x),
            scale_y: m(self.scale_y, b.scale_y),
            rotate_deg: m(self.rotate_deg, b.rotate_deg),
            opacity: m(self.opacity, b.opacity),
        }
    }
    fn matrix(self) -> sk::Transform {
        sk::Transform::from_scale(self.scale_x, self.scale_y)
            .post_rotate(self.rotate_deg)
            .post_translate(self.x, self.y)
    }
}
impl Node {
    fn has_anchor(&self) -> bool {
        self.anchor.is_some()
            || matches!(&self.draw, Draw::Group { layers, .. } if layers.iter().any(Node::has_anchor))
    }
    fn sample(&self, t: f64) -> Pose {
        let i = self.keys.partition_point(|k| f64::from(k.at_ms) <= t);
        let (at, a) = if i == 0 {
            (self.start, self.pose)
        } else {
            (self.keys[i - 1].at_ms, self.keys[i - 1].pose)
        };
        self.keys.get(i).map_or(a, |b| {
            a.mix(b.pose, b.ease.sample(fraction(t, at, b.at_ms)))
        })
    }
    fn render(
        &self,
        t: f64,
        dst: &mut sk::Pixmap,
        parent: sk::Transform,
        alpha: f32,
        cam: Option<&camera::CameraTrack>,
        cam_done: bool,
        ctx: Option<&AnchorContext<'_>>,
    ) -> MotionResult<()> {
        let mut anchor_offset = None;
        let mut depth_test = None;
        if let Some(anchor) = &self.anchor {
            let ctx = ctx.ok_or("glTF-anchored motion layers require a glTF frame")?;
            let Some((x, y, inv_depth)) = ctx.project(anchor)? else {
                return Ok(());
            };
            anchor_offset = Some((x, y));
            if self.depth_test {
                depth_test = Some(inv_depth);
            }
        }
        if self.effects.is_empty() && depth_test.is_none() {
            return self.render_plain(t, dst, parent, alpha, cam, cam_done, ctx, anchor_offset);
        }
        // Effects run on the layer's own pixels, so draw it into its own canvas
        // first, crop to what it covers plus the effect padding, and composite
        // the result back where it belongs.
        let mut full = sk::Pixmap::new(dst.width(), dst.height())
            .ok_or("cannot allocate effect layer")?;
        self.render_plain(t, &mut full, parent, alpha, cam, cam_done, ctx, anchor_offset)?;
        let Some((min_x, min_y, max_x, max_y)) = alpha_bounds(&full) else {
            return Ok(());
        };
        if self.effects.is_empty() {
            if let (Some(inv_depth), Some(ctx)) = (depth_test, ctx) {
                ctx.mask(&mut full, 0, 0, inv_depth);
            }
            dst.draw_pixmap(
                0,
                0,
                full.as_ref(),
                &sk::PixmapPaint::default(),
                sk::Transform::identity(),
                None,
            );
            return Ok(());
        }
        let padding = self.effects.iter().fold([0usize; 2], |sum, effect| {
            let p = effect.padding();
            [sum[0].saturating_add(p[0]), sum[1].saturating_add(p[1])]
        });
        let full_width = full.width() as usize;
        let full_height = full.height() as usize;
        let x0 = min_x.saturating_sub(padding[0]);
        let y0 = min_y.saturating_sub(padding[1]);
        let x1 = max_x.saturating_add(padding[0]).min(full_width);
        let y1 = max_y.saturating_add(padding[1]).min(full_height);
        let (crop_width, crop_height) = (x1 - x0, y1 - y0);
        if crop_width == 0 || crop_height == 0 {
            return Ok(());
        }
        let mut effected = sk::Pixmap::new(crop_width as u32, crop_height as u32)
            .ok_or("cannot allocate cropped effect layer")?;
        let row_bytes = crop_width * 4;
        for row in 0..crop_height {
            let source = ((y0 + row) * full_width + x0) * 4;
            let target = row * row_bytes;
            effected.data_mut()[target..target + row_bytes]
                .copy_from_slice(&full.data()[source..source + row_bytes]);
        }
        for effect in &self.effects {
            effect.apply(t, &mut effected)?;
        }
        if let (Some(inv_depth), Some(ctx)) = (depth_test, ctx) {
            ctx.mask(&mut effected, x0, y0, inv_depth);
        }
        dst.draw_pixmap(
            x0 as i32,
            y0 as i32,
            effected.as_ref(),
            &sk::PixmapPaint::default(),
            sk::Transform::identity(),
            None,
        );
        Ok(())
    }

    fn render_plain(
        &self,
        t: f64,
        dst: &mut sk::Pixmap,
        parent: sk::Transform,
        alpha: f32,
        cam: Option<&camera::CameraTrack>,
        cam_done: bool,
        ctx: Option<&AnchorContext<'_>>,
        anchor_offset: Option<(f32, f32)>,
    ) -> MotionResult<()> {
        if !(f64::from(self.start)..f64::from(self.end)).contains(&t) {
            return Ok(());
        }
        let mut pose = self.sample(t);
        if let Some((x, y)) = anchor_offset {
            pose.x += x;
            pose.y += y;
        }
        let alpha = alpha * pose.opacity;
        if alpha == 0. || pose.scale_x == 0. || pose.scale_y == 0. {
            return Ok(());
        }
        let mut tr = parent;
        if let Some(cam) = cam.filter(|_| self.camera && !cam_done) {
            tr = tr.pre_concat(cam.transform(t, self.parallax));
        }
        // A layer that opts out of the camera takes its whole subtree with it:
        // children must not apply the camera their parent just refused.
        let cam_done = cam_done || cam.is_some();
        let tr = tr.pre_concat(pose.matrix());
        valid(
            bounded(&[tr.sx, tr.sy, tr.kx, tr.ky, tr.tx, tr.ty]),
            "composed motion transform exceeds coordinate limits",
        )?;
        match &self.draw {
            Draw::Group {
                layers,
                clip,
                isolated,
                effects,
            } => {
                if *isolated || clip.is_some() {
                    let mut off = sk::Pixmap::new(dst.width(), dst.height())
                        .ok_or("cannot allocate motion group")?;
                    for layer in layers {
                        layer.render(
                            t,
                            &mut off,
                            tr,
                            if *isolated { 1. } else { alpha },
                            cam,
                            cam_done,
                            ctx,
                        )?;
                    }
                    let mut mask = None;
                    if let Some((p, feather)) = clip {
                        if *feather > 0. {
                            // A feathered edge is a blurred mask, so the group is
                            // scaled by it before it lands on the canvas.
                            let mut shape = sk::Pixmap::new(dst.width(), dst.height())
                                .ok_or("cannot allocate motion clip mask")?;
                            let mut paint = sk::Paint::default();
                            paint.set_color(sk::Color::WHITE);
                            shape.fill_path(p, &paint, sk::FillRule::Winding, tr, None);
                            let soft = blur_pixmap(&shape, *feather);
                            multiply_alpha(&mut off, &soft);
                        } else {
                            let mut m = sk::Mask::new(dst.width(), dst.height())
                                .ok_or("cannot allocate motion clip mask")?;
                            m.fill_path(p, sk::FillRule::Winding, true, tr);
                            mask = Some(m);
                        }
                    }
                    if let Some(fx) = effects {
                        if let Some((color, dx, dy, blur, opacity)) = fx.shadow {
                            let soft = blur_pixmap(&off, blur);
                            let tinted = tint(&soft, color);
                            let p = sk::PixmapPaint {
                                opacity: alpha * opacity,
                                ..Default::default()
                            };
                            dst.draw_pixmap(
                                dx as i32,
                                dy as i32,
                                tinted.as_ref(),
                                &p,
                                sk::Transform::identity(),
                                mask.as_ref(),
                            );
                        }
                        if let Some((color, blur, opacity)) = fx.glow {
                            let soft = blur_pixmap(&off, blur);
                            let tinted = tint(&soft, color);
                            let p = sk::PixmapPaint {
                                opacity: alpha * opacity,
                                blend_mode: sk::BlendMode::Screen,
                                ..Default::default()
                            };
                            dst.draw_pixmap(
                                0,
                                0,
                                tinted.as_ref(),
                                &p,
                                sk::Transform::identity(),
                                mask.as_ref(),
                            );
                        }
                    }
                    let body = match effects {
                        Some(fx) if fx.blur > 0. => blur_pixmap(&off, fx.blur),
                        _ => off.clone(),
                    };
                    let p = sk::PixmapPaint {
                        opacity: if *isolated { alpha } else { 1. },
                        blend_mode: effects
                            .as_ref()
                            .map_or(sk::BlendMode::SourceOver, |f| f.blend),
                        ..Default::default()
                    };
                    dst.draw_pixmap(
                        0,
                        0,
                        body.as_ref(),
                        &p,
                        sk::Transform::identity(),
                        mask.as_ref(),
                    );
                } else {
                    for layer in layers {
                        layer.render(t, dst, tr, alpha, cam, cam_done, ctx)?;
                    }
                }
            }
            Draw::Shape(s) => {
                let morphed = match &s.morph {
                    Some(track) => Some(path_from_ops(&track.at(t))?),
                    None => None,
                };
                let trimmed = match &s.trim {
                    None => None,
                    Some(track) => {
                        let flat = match &morphed {
                            Some(path) => Some(Arc::new(geom::flatten(path)?)),
                            None => s.flat.clone(),
                        };
                        flat.map(|flat| {
                            let (from, to) = track.at(t);
                            geom::trim(&flat, from, to)
                        })
                    }
                };
                let path = trimmed.as_ref().or(morphed.as_ref()).unwrap_or(&s.path);
                if let Some(fill) = &s.fill {
                    let paint = with_alpha(fill, alpha);
                    dst.fill_path(path, &paint, sk::FillRule::Winding, tr, None);
                }
                if let Some(stroke) = &s.stroke {
                    let offset = stroke.offset.as_ref().map_or(0., |o| o.at(t));
                    let dash = stroke
                        .dash
                        .as_ref()
                        .and_then(|dash| sk::StrokeDash::new(dash.clone(), offset));
                    let paint = with_alpha(&stroke.paint, alpha);
                    let s = sk::Stroke {
                        width: stroke.width,
                        line_cap: sk::LineCap::Round,
                        line_join: sk::LineJoin::Round,
                        dash,
                        ..Default::default()
                    };
                    dst.stroke_path(path, &paint, &s, tr, None);
                }
            }
            Draw::Image(image) => draw_pixmap(dst, image, tr, alpha),
            Draw::Text(text) => text.draw(dst, tr, alpha, None),
            Draw::Counter(counter) => {
                let value = counter.spec.format(counter.spec.value(t));
                let layout = counter.layouts.get(&value).unwrap_or(&counter.fallback);
                layout.draw(dst, tr, alpha, None);
            }
            Draw::Instance(instance) => {
                for placement in &instance.placements {
                    instance.node.render(
                        t,
                        dst,
                        tr.pre_concat(placement.matrix()),
                        alpha,
                        cam,
                        cam_done,
                        ctx,
                    )?;
                }
            }
            Draw::Particles(particles) => {
                let spec = &particles.spec;
                if t >= f64::from(spec.start_ms) {
                    let elapsed = ((t - f64::from(spec.start_ms)) / 1000.) as f32;
                    let life = spec.lifetime_ms as f32 / 1000.;
                    if elapsed <= life {
                        let fade = (1. - elapsed / life).clamp(0., 1.);
                        let damp = if spec.drag > 0. {
                            (1. - (-spec.drag * elapsed).exp()) / spec.drag
                        } else {
                            elapsed
                        };
                        for i in 0..spec.count {
                            let unit = |salt: u32| {
                                camera::hash_unit(spec.seed ^ salt, i as i64) * 0.5 + 0.5
                            };
                            let vx = spec.velocity[0][0]
                                + (spec.velocity[1][0] - spec.velocity[0][0]) * unit(11);
                            let vy = spec.velocity[0][1]
                                + (spec.velocity[1][1] - spec.velocity[0][1]) * unit(13);
                            let scale = spec.scale[0]
                                + (spec.scale[1] - spec.scale[0]) * unit(17);
                            let spin = spec.spin[0] + (spec.spin[1] - spec.spin[0]) * unit(19);
                            let pose = Pose {
                                x: spec.origin[0] + vx * damp,
                                y: spec.origin[1]
                                    + vy * damp
                                    + 0.5 * spec.gravity * elapsed * elapsed,
                                scale_x: scale,
                                scale_y: scale,
                                rotate_deg: spin * elapsed,
                                opacity: 1.,
                            };
                            particles.node.render(
                                t,
                                dst,
                                tr.pre_concat(pose.matrix()),
                                alpha * fade,
                                cam,
                                cam_done,
                                ctx,
                            )?;
                        }
                    }
                }
            }
            Draw::Captions(captions) => captions.draw(t, dst, tr, alpha),
            Draw::Progress {
                width,
                height,
                radius,
                track,
                bar,
                from,
                to,
            } => {
                if let Some(p) = rounded(0., 0., *width, *height, *radius) {
                    draw_solid(dst, &p, *track, tr, alpha);
                }
                let progress = *width * fraction(t, *from, *to);
                if let Some(p) = rounded(0., 0., progress, *height, *radius) {
                    draw_solid(dst, &p, *bar, tr, alpha);
                }
            }
        }
        Ok(())
    }
}

fn with_alpha(p: &sk::Paint<'static>, alpha: f32) -> sk::Paint<'static> {
    let mut p = p.clone();
    if alpha != 1. {
        p.shader.apply_opacity(alpha);
    }
    p
}
fn draw_pixmap(dst: &mut sk::Pixmap, image: &sk::Pixmap, tr: sk::Transform, alpha: f32) {
    let p = sk::PixmapPaint {
        opacity: alpha,
        quality: sk::FilterQuality::Bilinear,
        ..Default::default()
    };
    dst.draw_pixmap(0, 0, image.as_ref(), &p, tr, None);
}
fn draw_solid(dst: &mut sk::Pixmap, p: &sk::Path, raw: Color, tr: sk::Transform, alpha: f32) {
    dst.fill_path(
        p,
        &with_alpha(&solid(raw), alpha),
        sk::FillRule::Winding,
        tr,
        None,
    );
}
fn make_fill(fill: Fill) -> MotionResult<sk::Paint<'static>> {
    let shader = match fill {
        Fill::Solid { color } => return Ok(solid(color)),
        Fill::Linear { from, to, stops } => {
            valid(
                bounded(&from) && bounded(&to) && from != to,
                "invalid linear gradient endpoints",
            )?;
            sk::LinearGradient::new(
                sk::Point::from_xy(from[0], from[1]),
                sk::Point::from_xy(to[0], to[1]),
                gradient_stops(stops)?,
                sk::SpreadMode::Pad,
                sk::Transform::identity(),
            )
        }
        Fill::Radial {
            center,
            radius,
            stops,
        } => {
            valid(
                bounded(&center) && bounded(&[radius]) && radius > 0.,
                "invalid radial gradient",
            )?;
            let p = sk::Point::from_xy(center[0], center[1]);
            sk::RadialGradient::new(
                p,
                p,
                radius,
                gradient_stops(stops)?,
                sk::SpreadMode::Pad,
                sk::Transform::identity(),
            )
        }
    }
    .ok_or("could not build gradient")?;
    Ok(sk::Paint {
        shader,
        ..Default::default()
    })
}
fn gradient_stops(stops: Vec<Stop>) -> MotionResult<Vec<sk::GradientStop>> {
    valid(
        (2..=32).contains(&stops.len())
            && stops.iter().all(|s| (0.0..=1.0).contains(&s.at))
            && stops.windows(2).all(|w| w[0].at <= w[1].at),
        "gradient needs 2..32 sorted stops from 0 to 1",
    )?;
    Ok(stops
        .into_iter()
        .map(|s| sk::GradientStop::new(s.at, color(s.color)))
        .collect())
}
fn rect_check(x: f32, y: f32, w: f32, h: f32, r: f32) -> MotionResult<()> {
    valid(
        bounded(&[x, y, w, h, r]) && w > 0. && h > 0. && r >= 0.,
        "invalid rectangle or ellipse geometry",
    )
}
fn rounded(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<sk::Path> {
    let rect = sk::Rect::from_xywh(x, y, w, h)?;
    let r = r.min(w * 0.5).min(h * 0.5);
    if r <= 0. {
        return Some(sk::PathBuilder::from_rect(rect));
    }
    let (a, b) = (x + w, y + h);
    let mut p = sk::PathBuilder::new();
    p.move_to(x + r, y);
    p.line_to(a - r, y);
    p.quad_to(a, y, a, y + r);
    p.line_to(a, b - r);
    p.quad_to(a, b, a - r, b);
    p.line_to(x + r, b);
    p.quad_to(x, b, x, b - r);
    p.line_to(x, y + r);
    p.quad_to(x, y, x + r, y);
    p.close();
    p.finish()
}
fn shape_path(shape: Shape) -> MotionResult<sk::Path> {
    let path = match shape {
        Shape::Rect { x, y, w, h, radius } => {
            rect_check(x, y, w, h, radius)?;
            rounded(x, y, w, h, radius)
        }
        Shape::Ellipse { x, y, w, h } => {
            rect_check(x, y, w, h, 0.)?;
            sk::Rect::from_xywh(x, y, w, h).and_then(sk::PathBuilder::from_oval)
        }
        Shape::Path { ops, .. } => Some(path_from_ops(&ops)?),
    };
    path.ok_or_else(|| "degenerate vector path".into())
}

/// Builds one path from a list of drawing operations.
fn path_from_ops(ops: &[Op]) -> MotionResult<sk::Path> {
    let path = {
        {
            valid(
                (2..=8192).contains(&ops.len()),
                "vector path needs 2..8192 operations",
            )?;
            let mut began = false;
            let mut p = sk::PathBuilder::new();
            for op in ops.iter().copied() {
                match op {
                    Op::Move(q) => {
                        valid(bounded(&q), "invalid move point")?;
                        p.move_to(q[0], q[1]);
                        began = true;
                    }
                    Op::Line(q) => {
                        valid(began && bounded(&q), "invalid line point or missing move")?;
                        p.line_to(q[0], q[1]);
                    }
                    Op::Quad(q) => {
                        valid(
                            began && bounded(&q),
                            "invalid quadratic points or missing move",
                        )?;
                        p.quad_to(q[0], q[1], q[2], q[3]);
                    }
                    Op::Cubic(q) => {
                        valid(began && bounded(&q), "invalid cubic points or missing move")?;
                        p.cubic_to(q[0], q[1], q[2], q[3], q[4], q[5]);
                    }
                    Op::Close => {
                        valid(began, "close operation without move")?;
                        p.close();
                        began = false;
                    }
                }
            }
            p.finish()
        }
    };
    path.ok_or_else(|| "degenerate vector path".into())
}

fn validate_partial(p: &PartialPose) -> MotionResult<()> {
    let pose = p.absolute();
    valid(
        [p.x, p.y, p.rotate_deg, p.scale_x, p.scale_y, p.opacity]
            .into_iter()
            .flatten()
            .all(f32::is_finite),
        "invalid keyframe value",
    )?;
    pose.validate()
}

fn compile_stroke(s: Stroke) -> MotionResult<StrokeDraw> {
    valid(bounded(&[s.width]) && s.width > 0., "invalid stroke width")?;
    let dash = s
        .dash
        .map(|dash| {
            valid(
                dash.len() <= 32 && bounded(&dash) && dash.iter().all(|d| *d > 0.),
                "invalid stroke dash lengths",
            )?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(dash)
        })
        .transpose()?;
    let offset = s
        .dash_offset
        .map(|offset| match offset {
            DashOffset::Fixed(value) => {
                valid(bounded(&[value]), "invalid dash offset")?;
                Ok::<_, Box<dyn std::error::Error + Send + Sync>>(DashTrack {
                    keys: vec![(0, value, Ease::Linear)],
                })
            }
            DashOffset::Keys(keys) => {
                valid(
                    (1..=512).contains(&keys.len()),
                    "dash_offset needs 1..=512 keys",
                )?;
                let mut out = Vec::with_capacity(keys.len());
                let mut previous = None;
                for k in keys {
                    valid(
                        bounded(&[k.value]) && previous.is_none_or(|p| p < k.at_ms),
                        "dash_offset keys must be sorted, unique and finite",
                    )?;
                    previous = Some(k.at_ms);
                    out.push((k.at_ms, k.value, Ease::Linear));
                }
                Ok(DashTrack { keys: out })
            }
        })
        .transpose()?;
    valid(
        dash.is_some() || offset.is_none(),
        "dash_offset needs a dash pattern on the same stroke",
    )?;
    Ok(StrokeDraw {
        paint: solid(s.color),
        width: s.width,
        dash,
        offset,
    })
}

fn compile_morph(keys: &[MorphKey]) -> MotionResult<MorphTrack> {
    valid(
        (2..=512).contains(&keys.len()),
        "a morph needs 2..=512 keys",
    )?;
    let mut out = Vec::with_capacity(keys.len());
    let mut previous = None;
    for k in keys {
        valid(
            previous.is_none_or(|p| p < k.at_ms),
            "morph keys must be sorted and unique",
        )?;
        previous = Some(k.at_ms);
        valid(
            (2..=8192).contains(&k.ops.len()),
            "a morph key needs 2..=8192 operations",
        )?;
        out.push((k.at_ms, k.ops.clone(), Ease::Linear));
    }
    let kinds = |ops: &Vec<Op>| ops.iter().map(std::mem::discriminant).collect::<Vec<_>>();
    let first = kinds(&out[0].1);
    for (_, ops, _) in &out {
        valid(
            kinds(ops) == first,
            "every morph key needs the same operations in the same order",
        )?;
    }
    Ok(MorphTrack { keys: out })
}

fn compile_trim(t: Trim) -> MotionResult<TrimTrack> {
    let keys = match t {
        Trim::Fixed(r) => vec![(0, r, Ease::Linear)],
        Trim::Keys(keys) => {
            valid(
                (1..=512).contains(&keys.len()),
                "trim needs 1..=512 keys",
            )?;
            let mut out = Vec::with_capacity(keys.len());
            let mut previous = None;
            for k in keys {
                valid(
                    previous.is_none_or(|p| p < k.at_ms),
                    "trim keys must be sorted and unique",
                )?;
                previous = Some(k.at_ms);
                out.push((
                    k.at_ms,
                    TrimRange {
                        from: k.from,
                        to: k.to,
                    },
                    Ease::Linear,
                ));
            }
            out
        }
    };
    for (_, range, _) in &keys {
        geom::check_range(range.from, range.to)?;
    }
    Ok(TrimTrack { keys })
}

impl CounterSpec {
    fn value(&self, t: f64) -> f64 {
        let span = f64::from(self.to_ms - self.from_ms);
        let raw = ((t - f64::from(self.from_ms)) / span).clamp(0., 1.) as f32;
        let eased = f64::from(self.ease.sample(raw));
        self.from + (self.to - self.from) * eased
    }

    fn format(&self, value: f64) -> String {
        let value = if value.is_finite() { value } else { 0. };
        let decimals = self.decimals as usize;
        let negative = value < 0.;
        let magnitude = value.abs();
        let factor = 10f64.powi(decimals as i32);
        let scaled = (magnitude * factor).round() / factor;
        let whole = scaled.trunc();
        let mut fraction = format!("{:.*}", decimals, scaled - whole);
        if let Some(dot) = fraction.find('.') {
            fraction = fraction.split_off(dot + 1);
        }
        let digits = format!("{whole:.0}");
        let (thousands, decimal) = match self.group {
            Grouping::None => ("", "."),
            Grouping::Es => (".", ","),
            Grouping::En => (",", "."),
        };
        let mut grouped = String::new();
        for (i, c) in digits.chars().enumerate() {
            if i > 0 && (digits.len() - i) % 3 == 0 && !thousands.is_empty() {
                grouped.push_str(thousands);
            }
            grouped.push(c);
        }
        let mut number = String::new();
        if negative {
            number.push('-');
        }
        number.push_str(&grouped);
        if decimals > 0 {
            number.push_str(decimal);
            number.push_str(&fraction);
        }
        match &self.template {
            Some(template) => template.replace("{{value}}", &number),
            None => format!("{}{}{}", self.prefix, number, self.suffix),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(from: f64, to: f64, decimals: u8, group: Grouping) -> CounterSpec {
        CounterSpec {
            from,
            to,
            from_ms: 0,
            to_ms: 1000,
            decimals,
            group,
            prefix: String::new(),
            suffix: String::new(),
            template: None,
            ease: Ease::Linear,
        }
    }

    #[test]
    fn counters_format_spanish_and_english_numbers() {
        let es = spec(0., 28800., 0, Grouping::Es);
        assert_eq!(es.format(28800.), "28.800");
        assert_eq!(es.format(0.), "0");
        assert_eq!(es.format(-1500.), "-1.500");
        let en = spec(0., 1234567., 0, Grouping::En);
        assert_eq!(en.format(1234567.), "1,234,567");
        let decimals = spec(0., 1., 2, Grouping::Es);
        assert_eq!(decimals.format(0.5), "0,50");
        let plain = spec(0., 1., 1, Grouping::None);
        assert_eq!(plain.format(0.25), "0.3");
        let mut decorated = spec(0., 10., 0, Grouping::Es);
        decorated.prefix = "x".into();
        decorated.suffix = " juguetes".into();
        assert_eq!(decorated.format(9.), "x9 juguetes");
        decorated.template = Some("{{value}} juguetes".into());
        assert_eq!(decorated.format(9.), "9 juguetes");
    }

    #[test]
    fn counter_value_respects_time_and_easing() {
        let mut s = spec(0., 100., 0, Grouping::None);
        assert_eq!(s.value(0.), 0.);
        assert_eq!(s.value(500.), 50.);
        assert_eq!(s.value(9999.), 100.);
        s.ease = Ease::In;
        assert!(s.value(500.) < 50.);
    }
}

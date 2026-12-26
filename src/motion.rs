//! Experimental deterministic 2D motion graphics for local assets.
mod captions;
mod format;
mod preset;
pub use preset::expand as expand_presets;
mod text;

pub use captions::{
    convert_cues, group_cues, validate_cue_json, CaptionOverlay, CaptionSpec, FONT_LICENSE,
};
use format::*;
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Read},
    path::{Component, Path, PathBuf},
    sync::Arc,
};
use tiny_skia as sk;

pub type MotionResult<T> = Result<T, Box<dyn std::error::Error + Send + Sync>>;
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
}

pub struct Project {
    info: Info,
    background: Color,
    layers: Vec<Node>,
    samples: Option<Samples>,
}

struct Node {
    start: u32,
    end: u32,
    pose: Pose,
    keys: Vec<Key>,
    draw: Draw,
}

enum Draw {
    Group {
        layers: Vec<Node>,
        clip: Option<sk::Path>,
        isolated: bool,
    },
    Shape(
        sk::Path,
        Option<sk::Paint<'static>>,
        Option<(sk::Paint<'static>, sk::Stroke)>,
    ),
    Image(Arc<sk::Pixmap>),
    Text(text::Layout),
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
    text: text::Compiler,
    samples_only: bool,
    project_end_ms: u32,
    canvas: Option<[u32; 2]>,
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

#[cfg(feature = "local-bridge")]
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
    let scene: Scene = serde_json::from_slice(&read_limited(path, 2 << 20)?)?;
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
        build.canvas = Some([scene.width, scene.height]);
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
        Ok(Self {
            info: Info {
                width: scene.width,
                height: scene.height,
                fps: scene.fps,
                frames: scene.frames,
                layers: build.nodes,
                sampled_vectors: samples.is_some(),
            },
            background: scene.background,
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
        valid(
            index < self.info.frames,
            "motion frame is outside the scene",
        )?;
        let t = index as f64 * 1000. / f64::from(self.info.fps);
        let mut out = sk::Pixmap::new(self.info.width, self.info.height)
            .ok_or("cannot allocate motion canvas")?;
        out.fill(color(self.background));
        if let Some(s) = &self.samples {
            for node in s.frame(index)? {
                node.render(t, &mut out, sk::Transform::identity(), 1.)?;
            }
        }
        for node in &self.layers {
            node.render(t, &mut out, sk::Transform::identity(), 1.)?;
        }
        Ok(out
            .data()
            .chunks_exact(4)
            .flat_map(|p| [p[0], p[1], p[2]])
            .collect())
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
            text: text::Compiler::default(),
            samples_only,
            project_end_ms: MAX_MS,
            canvas: None,
        }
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
                .captions(&spec.style, spec.active, spec.highlight, spec.pad, cues)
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
        let mut prev = None;
        for k in &layer.keys {
            k.transform.validate()?;
            valid(
                k.at_ms >= layer.start_ms && k.at_ms <= end && prev.is_none_or(|p| p < k.at_ms),
                "transform keys must be unique, sorted, and inside their layer interval",
            )?;
            prev = Some(k.at_ms);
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
            } => {
                valid(
                    (clip.is_none() && !isolated) || depth < 2,
                    "isolated/clipped groups are allowed only at the first two levels",
                )?;
                let clip = clip
                    .map(|[x, y, w, h]| {
                        rect_check(x, y, w, h, 0.)?;
                        rounded(x, y, w, h, 0.).ok_or_else(|| {
                            Box::<dyn std::error::Error + Send + Sync>::from("invalid group clip")
                        })
                    })
                    .transpose()?;
                Draw::Group {
                    layers: self.layers(layers, depth + 1)?,
                    clip,
                    isolated,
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
                let fill = fill.map(make_fill).transpose()?;
                let stroke = stroke
                    .map(|s| {
                        valid(bounded(&[s.width]) && s.width > 0., "invalid stroke width")?;
                        let dash = s
                            .dash
                            .map(|dash| {
                                valid(
                                    dash.len() <= 32
                                        && bounded(&dash)
                                        && dash.iter().all(|d| *d > 0.),
                                    "invalid stroke dash lengths",
                                )?;
                                sk::StrokeDash::new(dash, 0.).ok_or_else(|| {
                                    Box::<dyn std::error::Error + Send + Sync>::from(
                                        "invalid stroke dash pattern",
                                    )
                                })
                            })
                            .transpose()?;
                        Ok::<_, Box<dyn std::error::Error + Send + Sync>>((
                            solid(s.color),
                            sk::Stroke {
                                width: s.width,
                                line_cap: sk::LineCap::Round,
                                line_join: sk::LineJoin::Round,
                                dash,
                                ..Default::default()
                            },
                        ))
                    })
                    .transpose()?;
                Draw::Shape(shape_path(shape)?, fill, stroke)
            }
            Content::Image { file } => Draw::Image(self.image(&file)?),
            Content::Text { text, style } => Draw::Text(self.text.label(&style, &text)?),
            Content::Captions(spec) => {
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
        Ok(Node {
            start: layer.start_ms,
            end,
            pose: layer.transform,
            keys: layer.keys,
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
    fn sample(&self, t: f64) -> Pose {
        let i = self.keys.partition_point(|k| f64::from(k.at_ms) <= t);
        let (at, a) = if i == 0 {
            (self.start, self.pose)
        } else {
            (self.keys[i - 1].at_ms, self.keys[i - 1].transform)
        };
        self.keys.get(i).map_or(a, |b| {
            a.mix(b.transform, b.ease.sample(fraction(t, at, b.at_ms)))
        })
    }
    fn render(
        &self,
        t: f64,
        dst: &mut sk::Pixmap,
        parent: sk::Transform,
        alpha: f32,
    ) -> MotionResult<()> {
        if !(f64::from(self.start)..f64::from(self.end)).contains(&t) {
            return Ok(());
        }
        let pose = self.sample(t);
        let alpha = alpha * pose.opacity;
        if alpha == 0. || pose.scale_x == 0. || pose.scale_y == 0. {
            return Ok(());
        }
        let tr = parent.pre_concat(pose.matrix());
        valid(
            bounded(&[tr.sx, tr.sy, tr.kx, tr.ky, tr.tx, tr.ty]),
            "composed motion transform exceeds coordinate limits",
        )?;
        match &self.draw {
            Draw::Group {
                layers,
                clip,
                isolated,
            } => {
                if *isolated || clip.is_some() {
                    let mut off = sk::Pixmap::new(dst.width(), dst.height())
                        .ok_or("cannot allocate motion group")?;
                    for layer in layers {
                        layer.render(t, &mut off, tr, if *isolated { 1. } else { alpha })?;
                    }
                    let mut mask = None;
                    if let Some(p) = clip {
                        let mut m = sk::Mask::new(dst.width(), dst.height())
                            .ok_or("cannot allocate motion clip mask")?;
                        m.fill_path(p, sk::FillRule::Winding, true, tr);
                        mask = Some(m);
                    }
                    let p = sk::PixmapPaint {
                        opacity: if *isolated { alpha } else { 1. },
                        ..Default::default()
                    };
                    dst.draw_pixmap(
                        0,
                        0,
                        off.as_ref(),
                        &p,
                        sk::Transform::identity(),
                        mask.as_ref(),
                    );
                } else {
                    for layer in layers {
                        layer.render(t, dst, tr, alpha)?;
                    }
                }
            }
            Draw::Shape(p, fill, stroke) => {
                if let Some(fill) = fill {
                    let paint = with_alpha(fill, alpha);
                    dst.fill_path(p, &paint, sk::FillRule::Winding, tr, None);
                }
                if let Some((paint, s)) = stroke {
                    let paint = with_alpha(paint, alpha);
                    dst.stroke_path(p, &paint, s, tr, None);
                }
            }
            Draw::Image(image) => draw_pixmap(dst, image, tr, alpha),
            Draw::Text(text) => text.draw(dst, tr, alpha, None),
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
        Shape::Path { ops } => {
            valid(
                (2..=8192).contains(&ops.len()),
                "vector path needs 2..8192 operations",
            )?;
            let mut began = false;
            let mut p = sk::PathBuilder::new();
            for op in ops {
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

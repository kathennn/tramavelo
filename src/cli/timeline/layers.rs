//! Project-clock, screen-space layers for the experimental timeline.
use super::{asset, ensure, read_bounded, Overlay, Path, PathBuf, Title, R};
use imgdec::{codecs::png::PngDecoder, ImageDecoder};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeSet, io::Cursor};
use tramavelo::presets::Ease;

const MAX_LAYER_PIXELS: usize = 16_000_000;
const MAX_ACTIVE: usize = 12;

#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(transparent)]
pub(super) struct Safe(pub [f32; 4]);
impl Safe {
    pub(super) fn area(self, dims: [u32; 2]) -> R<Rect> {
        let [l, t, r, b] = self.0;
        ensure(
            self.0.iter().all(|v| (0. ..=45.).contains(v)) && l + r < 90. && t + b < 90.,
            "timeline safe area must leave a visible interior with each inset in 0..45 percent",
        )?;
        let [w, h] = dims.map(|v| v as f32);
        let rect = Rect {
            x0: (w * l / 100.).ceil() as i32,
            y0: (h * t / 100.).ceil() as i32,
            x1: (w * (1. - r / 100.)).floor() as i32,
            y1: (h * (1. - b / 100.)).floor() as i32,
        };
        ensure(
            rect.x0 < rect.x1 && rect.y0 < rect.y1,
            "timeline safe interior has no pixels",
        )?;
        Ok(rect)
    }
}

#[derive(Clone, Copy)]
pub(super) struct Rect {
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
}
impl Rect {
    fn from_xywh(rect: [i32; 4]) -> Self {
        let [x, y, w, h] = rect;
        Self {
            x0: x,
            y0: y,
            x1: x + w,
            y1: y + h,
        }
    }
    fn intersect(self, b: Self) -> Self {
        Self {
            x0: self.x0.max(b.x0),
            y0: self.y0.max(b.y0),
            x1: self.x1.min(b.x1),
            y1: self.y1.min(b.y1),
        }
    }
    fn contains(self, b: Self) -> bool {
        self.x0 <= b.x0 && self.y0 <= b.y0 && self.x1 >= b.x1 && self.y1 >= b.y1
    }
    pub(super) fn edges(self) -> [f32; 4] {
        [
            self.x0 as f32,
            self.y0 as f32,
            self.x1 as f32,
            self.y1 as f32,
        ]
    }
    pub(super) fn has_pixel(self, at: usize, w: usize) -> bool {
        let [x, y] = [(at % w) as i32, (at / w) as i32];
        (self.x0..self.x1).contains(&x) && (self.y0..self.y1).contains(&y)
    }
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layer {
    id: String,
    at: usize,
    count: usize,
    z: i16,
    size: [u32; 2],
    #[serde(default, skip_serializing_if = "Option::is_none")]
    clip: Option<[i32; 4]>,
    source: Art,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    parallax: Option<Parallax>,
    keys: Vec<Key>,
}
#[cfg(feature = "local-bridge")]
impl Layer {
    pub(super) fn visit_assets(&self, mut add: impl FnMut(&Path)) {
        match &self.source {
            Art::Png { path } => add(path),
            Art::Solid { .. } => (),
            Art::Label { font, .. } => add(font),
            Art::Group { items } => {
                for item in items {
                    if let Graphic::Label { font, .. } = item {
                        add(font);
                    }
                }
            }
            Art::Choices { font, a, b, .. } => {
                add(font);
                add(&a.thumbnail);
                add(&b.thumbnail);
            }
        }
    }
}

#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Art {
    Png {
        path: PathBuf,
    },
    Solid {
        rgba: [u8; 4],
    },
    Label {
        text: String,
        font: PathBuf,
        px: u32,
        color: [u8; 3],
    },
    Group {
        items: Vec<Graphic>,
    },
    Choices {
        font: PathBuf,
        px: u32,
        a: Card,
        b: Card,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        winner: Option<Winner>,
    },
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
enum Graphic {
    Rect {
        rect: [i32; 4],
        rgba: [u8; 4],
    },
    Label {
        position: [u32; 2],
        text: String,
        font: PathBuf,
        px: u32,
        color: [u8; 3],
    },
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Card {
    thumbnail: PathBuf,
    label: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Winner {
    from: usize,
    choice: Choice,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Choice {
    A,
    B,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Parallax {
    travel: [f32; 2],
    depth: f32,
}
#[derive(Clone, Copy, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    frame: usize,
    position: [f32; 2],
    #[serde(default = "one")]
    scale: f32,
    #[serde(default = "one")]
    opacity: f32,
    #[serde(default)]
    easing: Ease,
}
fn one() -> f32 {
    1.
}

pub(super) struct Stack {
    layers: Vec<Compiled>,
    dims: [u32; 2],
}
struct Compiled {
    start: usize,
    end: usize,
    z: i16,
    size: [u32; 2],
    clip: Rect,
    keys: Vec<Key>,
    parallax: Option<Parallax>,
    base: Vec<u8>,
    changed: Option<(usize, Vec<u8>)>,
}
fn png(root: &Path, path: &Path) -> R<imgdec::RgbaImage> {
    ensure(
        path.extension().and_then(|v| v.to_str()) == Some("png"),
        "timeline layer assets and thumbnails must be local PNG files",
    )?;
    let bytes = read_bounded(&asset(root, path, false)?, 16 << 20)?;
    let decoder = PngDecoder::new(Cursor::new(bytes))?;
    let (w, h) = decoder.dimensions();
    ensure(
        w > 0 && h > 0 && w <= 4096 && h <= 4096 && u64::from(w) * u64::from(h) <= 4_194_304,
        "timeline layer PNG exceeds its decoded pixel budget",
    )?;
    Ok(imgdec::DynamicImage::from_decoder(decoder)?.into_rgba8())
}
fn text(
    out: &mut [u8],
    dims: [u32; 2],
    root: &Path,
    font: &Path,
    text: &str,
    px: u32,
    loc: [u32; 2],
    color: [u8; 3],
) -> R<()> {
    let t = Title {
        at: 0,
        count: 1,
        text: text.into(),
        font: font.into(),
        px,
        x: loc[0],
        y: loc[1],
        color,
    };
    let ink = Overlay::compile(&t, root, dims[0], dims[1], 1)?;
    ensure(
        !ink.pixels.is_empty(),
        "timeline label must contain visible glyphs",
    )?;
    for (i, a) in ink.pixels {
        let at = i / 3 * 4;
        let p = &mut out[at..at + 4];
        over(p, [color[0], color[1], color[2], a]);
    }
    Ok(())
}
fn cards(
    root: &Path,
    dims: [u32; 2],
    font: &Path,
    px: u32,
    cards: [&Card; 2],
    winner: Option<Choice>,
) -> R<Vec<u8>> {
    let [w, h] = dims;
    let gap = 4;
    let cw = (w - gap) / 2;
    ensure(
        cw >= 28 && h >= px + 18 && px >= 4 && px <= 128,
        "timeline choice layer is too small for two cards and their labels",
    )?;
    let photo = h - px - 14;
    let mut output = vec![0; (w * h * 4) as usize];
    for (i, card) in cards.into_iter().enumerate() {
        let x = (cw + gap) * i as u32;
        let wins = winner.is_some_and(|o| matches!((o, i), (Choice::A, 0) | (Choice::B, 1)));
        let color = if wins {
            [249, 188, 74, 255]
        } else {
            [88, 117, 157, 255]
        };
        let mut buffer = vec![0; (cw * h * 4) as usize];
        for top in 0..h {
            for left in 0..cw {
                let edge = top < 2 || left < 2 || top >= h - 2 || left >= cw - 2;
                let at = ((top * cw + left) * 4) as usize;
                buffer[at..at + 4].copy_from_slice(&if edge { color } else { [20, 31, 48, 248] });
            }
        }
        let pic = png(root, &card.thumbnail)?;
        let ratio = ((cw - 6) as f32 / pic.width() as f32).min(photo as f32 / pic.height() as f32);
        let nx = (pic.width() as f32 * ratio).round().max(1.) as u32;
        let ny = (pic.height() as f32 * ratio).round().max(1.) as u32;
        let pic = imgdec::imageops::resize(&pic, nx, ny, imgdec::imageops::FilterType::Triangle);
        for (ax, ay, p) in pic.enumerate_pixels() {
            let at = ((((photo - ny) / 2 + 3 + ay) * cw) + ((cw - nx) / 2 + ax)) * 4;
            let dst = &mut buffer[at as usize..at as usize + 4];
            over(dst, p.0);
        }
        let marker = if i == 0 { "A" } else { "B" };
        let label = if wins {
            format!("{marker} WINS: {}", card.label)
        } else {
            format!("{marker} {}", card.label)
        };
        text(
            &mut buffer,
            [cw, h],
            root,
            font,
            &label,
            px,
            [4, photo + 5],
            if wins {
                [255, 210, 118]
            } else {
                [250, 251, 255]
            },
        )?;
        for y in 0..h {
            let dest = ((y * w + x) * 4) as usize;
            let src = (y * cw * 4) as usize;
            output[dest..dest + (cw * 4) as usize]
                .copy_from_slice(&buffer[src..src + (cw * 4) as usize]);
        }
    }
    Ok(output)
}
fn over(dst: &mut [u8], src: [u8; 4]) {
    let (f, b) = (u32::from(src[3]), u32::from(dst[3]));
    let a = f * 255 + b * (255 - f);
    if a == 0 {
        return;
    }
    for i in 0..3 {
        dst[i] =
            ((u32::from(src[i]) * f * 255 + u32::from(dst[i]) * b * (255 - f) + a / 2) / a) as u8;
    }
    dst[3] = ((a + 127) / 255) as u8;
}
fn blend(dst: &mut [u8], color: [u8; 3], a: u8) {
    let alpha = u32::from(a);
    for (c, src) in dst.iter_mut().zip(color) {
        *c = ((u32::from(*c) * (255 - alpha) + u32::from(src) * alpha + 127) / 255) as u8;
    }
}
fn pose(keys: &[Key], offset: usize, p: Option<Parallax>, count: usize) -> Key {
    let i = keys.partition_point(|k| k.frame <= offset) - 1;
    let mut k = keys[i];
    if let Some(n) = keys.get(i + 1) {
        let mix = k
            .easing
            .sample((offset - k.frame) as f32 / (n.frame - k.frame) as f32);
        let shift = |a: f32, b: f32| a + (b - a) * mix;
        k.position = [
            shift(k.position[0], n.position[0]),
            shift(k.position[1], n.position[1]),
        ];
        k.scale = shift(k.scale, n.scale);
        k.opacity = shift(k.opacity, n.opacity);
    }
    if let Some(p) = p {
        let t = offset as f32 / count.saturating_sub(1).max(1) as f32;
        for (axis, v) in k.position.iter_mut().zip(p.travel) {
            *axis += v * p.depth * Ease::Smooth.sample(t);
        }
    }
    k
}
fn bounds(p: Key, [w, h]: [u32; 2]) -> Rect {
    Rect {
        x0: p.position[0].floor() as i32,
        y0: p.position[1].floor() as i32,
        x1: (p.position[0] + w as f32 * p.scale).ceil() as i32,
        y1: (p.position[1] + h as f32 * p.scale).ceil() as i32,
    }
}
impl Stack {
    pub(super) fn compile(
        spec: &[Layer],
        root: &Path,
        dims: [u32; 2],
        total: usize,
        safe: Rect,
    ) -> R<Self> {
        ensure(spec.len() <= 48, "timeline supports at most 48 layers")?;
        let canvas = Rect::from_xywh([0, 0, dims[0] as i32, dims[1] as i32]);
        let mut ids = BTreeSet::new();
        let mut events = vec![0i16; total + 1];
        for l in spec {
            let end =
                l.at.checked_add(l.count)
                    .ok_or("timeline layer frame range overflow")?;
            ensure(
                l.count > 0 && end <= total,
                "timeline layer range must stay inside the project",
            )?;
            ensure(
                !l.id.is_empty()
                    && l.id.len() <= 64
                    && l.id
                        .bytes()
                        .all(|c| c.is_ascii_alphanumeric() || c == b'_' || c == b'-')
                    && ids.insert(&l.id),
                "invalid or duplicate timeline layer ID",
            )?;
            events[l.at] += 1;
            events[end] -= 1;
        }
        let mut active = 0;
        for delta in events {
            active += delta;
            ensure(
                active <= MAX_ACTIVE as i16,
                "timeline supports at most 12 simultaneous layers",
            )?;
        }
        let mut layers = Vec::new();
        let mut pixels = 0;
        for l in spec {
            let end = l.at + l.count;
            ensure(
                l.size.iter().all(|v| (1..=2048).contains(v)),
                "timeline layer dimensions must be 1..2048",
            )?;
            ensure((1..=128).contains(&l.keys.len())&&l.keys[0].frame==0&&l.keys.last().unwrap().frame<l.count&&l.keys.windows(2).all(|k|k[0].frame<k[1].frame)&&l.keys.iter().all(|k|k.position.iter().all(|v|(-8192. ..=8192.).contains(v))&&(0.125..=4.).contains(&k.scale)&&(0. ..=1.).contains(&k.opacity)),"timeline layer keys must start at 0 and have valid index, position, scale and opacity")?;
            ensure(
                l.parallax.is_none_or(|p| {
                    (0. ..=1.).contains(&p.depth)
                        && p.travel.iter().all(|v| (-2048. ..=2048.).contains(v))
                }),
                "invalid timeline parallax travel or depth",
            )?;
            let clip = l
                .clip
                .map(|r| -> R<Rect> {
                    ensure(
                        r.iter().all(|v| (-8192..=8192).contains(v)) && r[2] > 0 && r[3] > 0,
                        "invalid timeline layer clip rectangle",
                    )?;
                    Ok(Rect::from_xywh(r).intersect(canvas))
                })
                .transpose()?
                .unwrap_or(canvas);
            if matches!(l.source, Art::Label { .. } | Art::Choices { .. })
                || matches!(&l.source, Art::Group { items } if items.iter().any(|item|matches!(item,Graphic::Label{..})))
            {
                for i in 0..l.count {
                    let p = pose(&l.keys, i, l.parallax, l.count);
                    if p.opacity > 0. {
                        let b = bounds(p, l.size);
                        ensure(
                            safe.contains(b) && clip.contains(b),
                            format!(
                                "text layer {} leaves the safe area or clip at frame {}",
                                l.id,
                                l.at + i
                            ),
                        )?;
                    }
                }
            }
            let count = (l.size[0] * l.size[1]) as usize;
            let variants = 1 + usize::from(matches!(
                l.source,
                Art::Choices {
                    winner: Some(_),
                    ..
                }
            ));
            pixels += count * variants;
            ensure(
                pixels <= MAX_LAYER_PIXELS,
                "timeline layer cache exceeds pixel budget",
            )?;
            let (base, changed) = match &l.source {
                Art::Png { path } => {
                    let pic = png(root, path)?;
                    let [w, h] = l.size;
                    (
                        imgdec::imageops::resize(
                            &pic,
                            w,
                            h,
                            imgdec::imageops::FilterType::Triangle,
                        )
                        .into_raw(),
                        None,
                    )
                }
                Art::Solid { rgba } => (rgba.repeat(count), None),
                Art::Label {
                    text: label,
                    font,
                    px,
                    color,
                } => {
                    let mut out = vec![0; count * 4];
                    text(&mut out, l.size, root, font, label, *px, [0, 0], *color)?;
                    (out, None)
                }
                Art::Group { items } => {
                    ensure(
                        (1..=16).contains(&items.len()),
                        "timeline layer group requires 1..16 graphics",
                    )?;
                    let [w, h] = l.size;
                    let mut out = vec![0; count * 4];
                    for item in items {
                        match item {
                            Graphic::Rect { rect, rgba } => {
                                let [x, y, ww, hh] = *rect;
                                ensure(
                                    x >= 0
                                        && y >= 0
                                        && ww > 0
                                        && hh > 0
                                        && x.checked_add(ww).is_some_and(|v| v <= w as i32)
                                        && y.checked_add(hh).is_some_and(|v| v <= h as i32),
                                    "group rectangle must fit its layer",
                                )?;
                                for v in y..y + hh {
                                    for u in x..x + ww {
                                        let off = ((v as u32 * w + u as u32) * 4) as usize;
                                        over(&mut out[off..off + 4], *rgba);
                                    }
                                }
                            }
                            Graphic::Label {
                                position,
                                text: label,
                                font,
                                px,
                                color,
                            } => text(&mut out, l.size, root, font, label, *px, *position, *color)?,
                        }
                    }
                    (out, None)
                }
                Art::Choices {
                    font,
                    px,
                    a,
                    b,
                    winner,
                } => {
                    let changed = winner
                        .as_ref()
                        .map(|win| -> R<_> {
                            ensure(
                                win.from < l.count,
                                "choice winner must start within its layer",
                            )?;
                            Ok((
                                win.from,
                                cards(root, l.size, font, *px, [a, b], Some(win.choice))?,
                            ))
                        })
                        .transpose()?;
                    (cards(root, l.size, font, *px, [a, b], None)?, changed)
                }
            };
            layers.push(Compiled {
                start: l.at,
                end,
                z: l.z,
                size: l.size,
                clip,
                keys: l.keys.clone(),
                parallax: l.parallax,
                base,
                changed,
            });
        }
        layers.sort_by_key(|l| l.z);
        Ok(Self { layers, dims })
    }
    pub(super) fn draw(&self, frame: usize, rgb: &mut [u8]) {
        for l in &self.layers {
            if !(l.start..l.end).contains(&frame) {
                continue;
            }
            let i = frame - l.start;
            let p = pose(&l.keys, i, l.parallax, l.end - l.start);
            if p.opacity == 0. {
                continue;
            }
            let rect = bounds(p, l.size).intersect(l.clip);
            let [w, h] = l.size;
            let source = l
                .changed
                .as_ref()
                .filter(|(start, _)| i >= *start)
                .map_or(&l.base, |(_, v)| v);
            for y in rect.y0..rect.y1 {
                let sy = (((y as f32 + 0.5 - p.position[1]) / p.scale).floor()) as i32;
                if !(0..h as i32).contains(&sy) {
                    continue;
                }
                for x in rect.x0..rect.x1 {
                    let sx = (((x as f32 + 0.5 - p.position[0]) / p.scale).floor()) as i32;
                    if !(0..w as i32).contains(&sx) {
                        continue;
                    }
                    let s = ((sy * w as i32 + sx) * 4) as usize;
                    let d = ((y as u32 * self.dims[0] + x as u32) * 3) as usize;
                    let a = (f32::from(source[s + 3]) * p.opacity).round() as u8;
                    if a > 0 {
                        blend(
                            &mut rgb[d..d + 3],
                            [source[s], source[s + 1], source[s + 2]],
                            a,
                        );
                    }
                }
            }
        }
    }
}

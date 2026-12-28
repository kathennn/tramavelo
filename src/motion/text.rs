pub(super) mod portrait;
use super::captions::{validate_cues, Cue};
use super::format::{Align, TextStyle};
use super::{bounded, draw_pixmap, draw_solid, rounded, valid, Color, MotionResult};
use fontdue::{Font, FontSettings, Metrics};
use std::{
    collections::{BTreeMap, HashMap},
    hash::{Hash, Hasher},
    sync::Arc,
};
use tiny_skia as sk;

#[derive(Default)]
pub(super) struct Compiler {
    fonts: BTreeMap<String, Font>,
    glyphs: HashMap<(String, u16, char, Color, u64), Arc<Glyph>>,
    glyph_bytes: usize,
    placements: usize,
}
struct Glyph {
    metrics: Metrics,
    sprite: Option<sk::Pixmap>,
    /// Outline sprite and the padding it was drawn with.
    outline: Option<(sk::Pixmap, f32)>,
    /// Shadow sprite, its offset and the padding it was drawn with.
    shadow: Option<(sk::Pixmap, f32, f32, f32)>,
}

/// Outline and shadow settings, part of the glyph cache key.
#[derive(Clone, Copy, PartialEq)]
struct Fx {
    stroke: Option<(Color, f32)>,
    shadow: Option<(Color, f32, f32, f32)>,
}

impl Fx {
    fn of(s: &TextStyle) -> Self {
        Self {
            stroke: s.stroke.map(|o| (o.color, o.width)),
            shadow: s.shadow.map(|sh| (sh.color, sh.dx, sh.dy, sh.blur)),
        }
    }
    fn id(self) -> u64 {
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let bits = |v: f32| v.to_bits();
        match self.stroke {
            Some((c, w)) => {
                1u8.hash(&mut hasher);
                c.hash(&mut hasher);
                bits(w).hash(&mut hasher);
            }
            None => 0u8.hash(&mut hasher),
        }
        match self.shadow {
            Some((c, dx, dy, blur)) => {
                1u8.hash(&mut hasher);
                c.hash(&mut hasher);
                bits(dx).hash(&mut hasher);
                bits(dy).hash(&mut hasher);
                bits(blur).hash(&mut hasher);
            }
            None => 0u8.hash(&mut hasher),
        }
        hasher.finish()
    }
}
struct Placed {
    x: f32,
    y: f32,
    glyph: Arc<Glyph>,
    hot: Option<Arc<Glyph>>,
}
struct Token {
    glyphs: Vec<Placed>,
    width: f32,
}
struct Run {
    token: Token,
    x: f32,
    y: f32,
    start: u32,
    end: u32,
}
pub(super) struct Layout {
    runs: Vec<Run>,
}
struct Phrase {
    start: u32,
    end: u32,
    layout: Layout,
}
pub(super) struct Captions {
    portrait: Option<portrait::Track>,
    phrases: Vec<Phrase>,
    highlight: Color,
    pad: f32,
    size: f32,
    active_scale: f32,
}

impl Compiler {
    pub(super) fn add_font(&mut self, name: String, bytes: Vec<u8>) -> MotionResult<()> {
        valid(
            !name.is_empty() && name.len() <= 128,
            "invalid motion font alias",
        )?;
        let font = Font::from_bytes(bytes, FontSettings::default())
            .map_err(|e| format!("cannot open motion font {name}: {e}"))?;
        self.fonts.insert(name, font);
        Ok(())
    }
    fn style(&mut self, s: &TextStyle) -> MotionResult<()> {
        if s.font == "default" && !self.fonts.contains_key("default") {
            self.add_font("default".to_owned(), super::captions::DEFAULT_FONT.to_vec())?;
        }
        valid(
            self.fonts.contains_key(&s.font),
            "text references an unknown font alias",
        )?;
        valid(
            (4..=256).contains(&s.size)
                && s.max_width.is_none_or(|v| bounded(&[v]) && v > 0.)
                && s.line_height.is_none_or(|v| bounded(&[v]) && v > 0.),
            "invalid text size or line width/height",
        )?;
        valid(
            s.stroke
                .is_none_or(|o| o.width.is_finite() && (0.1..=64.).contains(&o.width)),
            "text outline width must be 0.1..=64 pixels",
        )?;
        valid(
            s.shadow.is_none_or(|sh| {
                [sh.dx, sh.dy, sh.blur]
                    .iter()
                    .all(|v| v.is_finite() && v.abs() <= 512.)
            }),
            "text shadow dx, dy and blur must be finite and within 512 pixels",
        )
    }
    fn glyph(&mut self, s: &TextStyle, c: char, color: Color) -> MotionResult<Arc<Glyph>> {
        let fx = Fx::of(s);
        let size = s.size;
        let key = (s.font.clone(), size, c, color, fx.id());
        if let Some(g) = self.glyphs.get(&key) {
            return Ok(Arc::clone(g));
        }
        valid(self.glyphs.len() < 8192, "too many distinct text glyphs")?;
        let f = &self.fonts[&s.font];
        valid(
            f.has_glyph(c) || c == ' ',
            &format!("font {} has no glyph for U+{:04X}", s.font, c as u32),
        )?;
        let m = f.metrics(c, f32::from(size));
        let bytes = m
            .width
            .checked_mul(m.height)
            .and_then(|n| n.checked_mul(4))
            .ok_or("glyph size overflow")?;
        valid(
            bytes <= 1 << 20 && bytes <= (64 << 20) - self.glyph_bytes,
            "text glyph exceeds the bitmap budget",
        )?;
        let mask = if bytes > 0 {
            f.rasterize(c, f32::from(size)).1
        } else {
            Vec::new()
        };
        let sprite = if bytes > 0 {
            Some(colorize(&mask, m.width, m.height, color).ok_or("invalid glyph pixels")?)
        } else {
            None
        };
        let outline = match (s.stroke, bytes > 0) {
            (Some(o), true) => {
                let pad = o.width.ceil();
                let (dilated, w, h) = dilate(&mask, m.width, m.height, o.width);
                let p = colorize(&dilated, w, h, o.color).ok_or("invalid outline pixels")?;
                valid(
                    (p.width() as usize * p.height() as usize * 4) <= 4 << 20,
                    "text outline exceeds the glyph bitmap budget",
                )?;
                self.glyph_bytes += p.width() as usize * p.height() as usize * 4;
                Some((p, pad))
            }
            _ => None,
        };
        let shadow = match (s.shadow, bytes > 0) {
            (Some(sh), true) => {
                let pad = sh.blur.abs().ceil().max(1.);
                let (blurred, w, h) = blur_mask(&mask, m.width, m.height, sh.blur, pad as usize);
                let p = colorize(&blurred, w, h, sh.color).ok_or("invalid shadow pixels")?;
                valid(
                    (p.width() as usize * p.height() as usize * 4) <= 4 << 20,
                    "text shadow exceeds the glyph bitmap budget",
                )?;
                self.glyph_bytes += p.width() as usize * p.height() as usize * 4;
                Some((p, sh.dx, sh.dy, pad))
            }
            _ => None,
        };
        self.glyph_bytes += bytes;
        let glyph = Arc::new(Glyph {
            metrics: m,
            sprite,
            outline,
            shadow,
        });
        self.glyphs.insert(key, Arc::clone(&glyph));
        Ok(glyph)
    }
    fn token(&mut self, s: &TextStyle, text: &str, hot: Option<Color>) -> MotionResult<Token> {
        let mut end = 0.;
        let mut prev = None;
        let mut glyphs = Vec::new();
        for c in text.chars() {
            valid(
                !c.is_control() && self.placements < 250_000,
                "invalid character or too much text",
            )?;
            if let Some(p) = prev {
                end += self.fonts[&s.font]
                    .horizontal_kern(p, c, f32::from(s.size))
                    .unwrap_or(0.);
            }
            let glyph = self.glyph(s, c, s.color)?;
            let hot = hot
                .map(|col| self.glyph(s, c, col))
                .transpose()?;
            let m = &glyph.metrics;
            let x = end + m.xmin as f32;
            let y = -(m.ymin as f32) - m.height as f32;
            end += m.advance_width;
            prev = Some(c);
            self.placements += 1;
            glyphs.push(Placed { x, y, glyph, hot });
        }
        Ok(Token { glyphs, width: end })
    }
    fn layout(&self, s: &TextStyle, lines: Vec<Vec<(Token, u32, u32)>>, reserve: f32) -> Layout {
        let space = self.fonts[&s.font]
            .metrics(' ', f32::from(s.size))
            .advance_width;
        let dy = s.line_height.unwrap_or(f32::from(s.size) * 1.25);
        let mut runs = Vec::new();
        let mut line_no = 0;
        for words in lines {
            let mut line = Vec::new();
            let mut x = 0.;
            let flush = |line: &mut Vec<(Token, f32, u32, u32)>,
                         runs: &mut Vec<Run>,
                         width: f32,
                         line_no: usize| {
                let shift = match s.align {
                    Align::Left => 0.,
                    Align::Center => -width * 0.5,
                    Align::Right => -width,
                };
                for (token, x, start, end) in line.drain(..) {
                    runs.push(Run {
                        token,
                        x: x + shift,
                        y: line_no as f32 * dy,
                        start,
                        end,
                    });
                }
            };
            for (token, start, end) in words {
                let next = if line.is_empty() { x } else { x + space + reserve };
                if !line.is_empty() && s.max_width.is_some_and(|w| next + token.width > w) {
                    flush(&mut line, &mut runs, x, line_no);
                    line_no += 1;
                    x = 0.;
                } else {
                    x = next;
                }
                let base = x;
                x += token.width;
                line.push((token, base, start, end));
            }
            flush(&mut line, &mut runs, x, line_no);
            line_no += 1;
        }
        Layout { runs }
    }
    pub(super) fn label(&mut self, s: &TextStyle, label: &str) -> MotionResult<Layout> {
        self.style(s)?;
        valid(
            !label.is_empty() && label.len() <= 4096,
            "text label must contain 1..4096 bytes",
        )?;
        let mut lines = Vec::new();
        for l in label.lines() {
            let mut chunks = Vec::new();
            if s.max_width.is_none() && !l.is_empty() {
                chunks.push((self.token(s, l, None)?, 0, 0));
            } else {
                for word in l.split_whitespace() {
                    chunks.push((self.token(s, word, None)?, 0, 0));
                }
            }
            lines.push(chunks);
        }
        Ok(self.layout(s, lines, 0.))
    }
    pub(super) fn portrait(
        &mut self,
        style: &TextStyle,
        spec: &portrait::Spec,
        pad: f32,
        cues: &[Cue],
        canvas: [u32; 2],
    ) -> MotionResult<Captions> {
        valid((0. ..=64.).contains(&pad), "invalid caption padding")?;
        validate_cues(cues)?;
        let track = portrait::Track::compile(self, style, spec, pad, cues, canvas)?;
        Ok(Captions {
            portrait: Some(track),
            phrases: Vec::new(),
            highlight: [0; 4],
            pad: 0.,
            size: 0.,
            active_scale: 1.,
        })
    }
    pub(super) fn captions(
        &mut self,
        s: &TextStyle,
        active: Color,
        highlight: Color,
        pad: f32,
        active_scale: f32,
        cues: &[Cue],
    ) -> MotionResult<Captions> {
        self.style(s)?;
        valid((0.0..=64.0).contains(&pad), "invalid caption padding")?;
        valid(
            active_scale.is_finite() && (1. ..=2.).contains(&active_scale),
            "caption active_scale must be 1..=2",
        )?;
        validate_cues(cues)?;
        let mut phrases = Vec::with_capacity(cues.len());
        for cue in cues {
            let layout = if let Some(phrase) = &cue.text {
                self.label(s, phrase)?
            } else {
                let words = cue
                    .words
                    .iter()
                    .map(|w| {
                        let (start, end) = w.start_ms.zip(w.end_ms).unwrap_or((0, 0));
                        let hot = (start < end).then_some(active);
                        Ok((self.token(s, &w.text, hot)?, start, end))
                    })
                    .collect::<MotionResult<_>>()?;
                let reserve = if highlight[3] > 0 { 2. * pad } else { 0. };
                self.layout(s, vec![words], reserve)
            };
            phrases.push(Phrase {
                start: cue.start_ms,
                end: cue.end_ms,
                layout,
            });
        }
        Ok(Captions {
            portrait: None,
            phrases,
            highlight,
            pad,
            size: f32::from(s.size),
            active_scale,
        })
    }
}

impl Layout {
    /// Draw the text in three passes: every shadow, then every outline, then
    /// every fill. Per-glyph order would paint a neighbour's outline over the
    /// previous letter.
    pub(super) fn draw(
        &self,
        dst: &mut sk::Pixmap,
        tr: sk::Transform,
        alpha: f32,
        highlight: Option<(f64, Color, f32, f32, f32)>,
    ) {
        let mut placed = Vec::new();
        for r in &self.runs {
            let active = highlight.filter(|(t, _, _, _, _)| {
                (f64::from(r.start)..f64::from(r.end)).contains(t)
            });
            let scale = active.map_or(1., |h| h.4);
            let base = if (scale - 1.).abs() > 1e-3 {
                let cx = r.x + r.token.width * 0.5;
                let cy = r.y - 0.35 * highlight.map_or(0., |h| h.3);
                tr.pre_concat(
                    sk::Transform::from_translate(cx, cy)
                        .pre_concat(sk::Transform::from_scale(scale, scale))
                        .pre_concat(sk::Transform::from_translate(-cx, -cy)),
                )
            } else {
                tr
            };
            if let Some((_, col, pad, sz, _)) = active {
                // The backing box hugs the word: it scales with the pop and keeps
                // clear of the neighbouring words.
                let pad_x = pad * 0.6;
                if let Some(path) = rounded(
                    r.x - pad_x,
                    r.y - 0.81 * sz - pad,
                    r.token.width + 2. * pad_x,
                    sz + 2. * pad,
                    pad + 3.,
                ) {
                    draw_solid(dst, &path, col, base, alpha);
                }
            }
            for g in &r.token.glyphs {
                let glyph = if active.is_some() {
                    g.hot.as_ref().unwrap_or(&g.glyph)
                } else {
                    &g.glyph
                };
                placed.push((base, r.x + g.x, r.y + g.y, glyph));
            }
        }
        for (base, x, y, glyph) in &placed {
            if let Some((sprite, dx, dy, pad)) = &glyph.shadow {
                draw_pixmap(
                    dst,
                    sprite,
                    base.pre_translate(x + dx - pad, y + dy - pad),
                    alpha,
                );
            }
        }
        for (base, x, y, glyph) in &placed {
            if let Some((sprite, pad)) = &glyph.outline {
                draw_pixmap(dst, sprite, base.pre_translate(x - pad, y - pad), alpha);
            }
        }
        for (base, x, y, glyph) in &placed {
            if let Some(p) = &glyph.sprite {
                draw_pixmap(dst, p, base.pre_translate(*x, *y), alpha);
            }
        }
    }
}
impl Captions {
    pub(super) fn fits(&self, origin: [f32; 2], rect: [f32; 4]) -> bool {
        if let Some(track) = &self.portrait {
            return track.fits(origin, rect);
        }
        let inside = |x: f32, y: f32, w: f32, h: f32| {
            x + origin[0] >= rect[0]
                && y + origin[1] >= rect[1]
                && x + origin[0] + w <= rect[2]
                && y + origin[1] + h <= rect[3]
        };
        self.phrases.iter().flat_map(|p| &p.layout.runs).all(|r| {
            (self.highlight[3] == 0
                || inside(
                    r.x - self.pad,
                    r.y - 0.81 * self.size - self.pad,
                    r.token.width + 2. * self.pad,
                    self.size + 2. * self.pad,
                ))
                && r.token.glyphs.iter().all(|g| {
                    g.glyph
                        .sprite
                        .as_ref()
                        .or_else(|| g.hot.as_ref().and_then(|h| h.sprite.as_ref()))
                        .is_none_or(|p| {
                            inside(r.x + g.x, r.y + g.y, p.width() as f32, p.height() as f32)
                        })
                })
        })
    }
    fn phrase(&self, t: f64) -> Option<&Phrase> {
        let i = self.phrases.partition_point(|p| f64::from(p.start) <= t);
        i.checked_sub(1)
            .and_then(|i| self.phrases.get(i))
            .filter(|p| t < f64::from(p.end))
    }

    pub(super) fn active_at(&self, t: f64) -> bool {
        self.portrait
            .as_ref()
            .map_or_else(|| self.phrase(t).is_some(), |p| p.active_at(t))
    }

    pub(super) fn draw(&self, t: f64, dst: &mut sk::Pixmap, tr: sk::Transform, alpha: f32) {
        if let Some(track) = &self.portrait {
            track.draw(t, dst, tr, alpha);
            return;
        }
        if let Some(p) = self.phrase(t) {
            p.layout.draw(
                dst,
                tr,
                alpha,
                Some((t, self.highlight, self.pad, self.size, self.active_scale)),
            );
        }
    }
}

fn colorize(mask: &[u8], w: usize, h: usize, color: Color) -> Option<sk::Pixmap> {
    let mut rgba = Vec::with_capacity(mask.len() * 4);
    for cov in mask {
        let a = (u32::from(*cov) * u32::from(color[3]) + 127) / 255;
        rgba.extend(
            color[..3]
                .iter()
                .map(|x| ((u32::from(*x) * a + 127) / 255) as u8),
        );
        rgba.push(a as u8);
    }
    sk::Pixmap::from_vec(
        rgba,
        sk::IntSize::from_wh(w as u32, h as u32)?,
    )
}

const FAR: f32 = 1e20;

/// One-dimensional squared distance transform (Felzenszwalb and Huttenlocher).
fn edt_1d(f: &mut [f32]) {
    let n = f.len();
    if n == 0 {
        return;
    }
    let mut d = vec![0f32; n];
    let mut v = vec![0usize; n];
    let mut z = vec![0f32; n + 1];
    let mut k = 0usize;
    v[0] = 0;
    z[0] = f32::NEG_INFINITY;
    z[1] = f32::INFINITY;
    for q in 1..n {
        let mut s = ((f[q] + (q * q) as f32) - (f[v[k]] + (v[k] * v[k]) as f32))
            / (2.0 * q as f32 - 2.0 * v[k] as f32);
        while s <= z[k] && k > 0 {
            k -= 1;
            s = ((f[q] + (q * q) as f32) - (f[v[k]] + (v[k] * v[k]) as f32))
                / (2.0 * q as f32 - 2.0 * v[k] as f32);
        }
        k += 1;
        v[k] = q;
        z[k] = s;
        z[k + 1] = f32::INFINITY;
    }
    k = 0;
    for q in 0..n {
        while z[k + 1] < q as f32 {
            k += 1;
        }
        let dq = q as f32 - v[k] as f32;
        d[q] = dq * dq + f[v[k]];
    }
    f.copy_from_slice(&d);
}

/// Grow a glyph mask by `radius` pixels, antialiased at the outer edge.
fn dilate(cov: &[u8], w: usize, h: usize, radius: f32) -> (Vec<u8>, usize, usize) {
    let pad = radius.ceil().max(0.) as usize;
    let (pw, ph) = (w + 2 * pad, h + 2 * pad);
    let mut field = vec![FAR; pw * ph];
    for y in 0..h {
        for x in 0..w {
            if cov[y * w + x] > 127 {
                field[(y + pad) * pw + x + pad] = 0.;
            }
        }
    }
    for row in 0..ph {
        edt_1d(&mut field[row * pw..(row + 1) * pw]);
    }
    let mut column = vec![0f32; ph];
    for x in 0..pw {
        for y in 0..ph {
            column[y] = field[y * pw + x];
        }
        edt_1d(&mut column);
        for y in 0..ph {
            field[y * pw + x] = column[y];
        }
    }
    let mut out = vec![0u8; pw * ph];
    for (i, value) in field.iter().enumerate() {
        let a = (radius + 0.5 - value.sqrt()).clamp(0., 1.);
        out[i] = (a * 255.) as u8;
    }
    (out, pw, ph)
}

fn box_blur(src: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    if radius == 0 {
        return src.to_vec();
    }
    let mut tmp = vec![0f32; w * h];
    let mut out = vec![0f32; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut sum = 0f32;
            let mut count = 0f32;
            let from = x.saturating_sub(radius);
            let to = (x + radius).min(w - 1);
            for xx in from..=to {
                sum += src[y * w + xx];
                count += 1.;
            }
            tmp[y * w + x] = sum / count;
        }
    }
    for x in 0..w {
        for y in 0..h {
            let mut sum = 0f32;
            let mut count = 0f32;
            let from = y.saturating_sub(radius);
            let to = (y + radius).min(h - 1);
            for yy in from..=to {
                sum += tmp[yy * w + x];
                count += 1.;
            }
            out[y * w + x] = sum / count;
        }
    }
    out
}

/// Blur a glyph mask for a soft shadow, padded so the blur is not clipped.
fn blur_mask(cov: &[u8], w: usize, h: usize, blur: f32, pad: usize) -> (Vec<u8>, usize, usize) {
    let (pw, ph) = (w + 2 * pad, h + 2 * pad);
    let mut buffer = vec![0f32; pw * ph];
    for y in 0..h {
        for x in 0..w {
            buffer[(y + pad) * pw + x + pad] = f32::from(cov[y * w + x]) / 255.;
        }
    }
    let radius = (blur.abs() * 0.6).round() as usize;
    let mut blurred = buffer;
    for _ in 0..3 {
        blurred = box_blur(&blurred, pw, ph, radius);
    }
    let out = blurred
        .into_iter()
        .map(|v| (v.clamp(0., 1.) * 255.).round() as u8)
        .collect();
    (out, pw, ph)
}

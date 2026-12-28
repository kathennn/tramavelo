//! Relative portrait placement with precomputed geometry for both word styles.
use super::{
    draw_pixmap, rounded, valid, Align, Color, Compiler, Cue, MotionResult, TextStyle, Token,
};
use crate::motion::draw_solid;
use serde::{Deserialize, Serialize};
use tiny_skia as sk;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(in crate::motion) struct Spec {
    top_percent: f32,
    #[serde(default = "margins")]
    margins_percent: [f32; 2],
    #[serde(default = "max_words")]
    max_words: usize,
    #[serde(default)]
    reserved_percent: Vec<[f32; 4]>,
    active_style: WordStyle,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    backing: Option<Color>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active_backing: Option<Color>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct WordStyle {
    font: String,
    size: u16,
    color: Color,
}
fn margins() -> [f32; 2] {
    [8., 8.]
}
fn max_words() -> usize {
    6
}

#[derive(Clone, Copy)]
struct Box2 {
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
}
impl Box2 {
    fn from(x0: f32, y0: f32, x1: f32, y1: f32) -> Self {
        Self { x0, y0, x1, y1 }
    }
    fn union(self, b: Self) -> Self {
        Self::from(
            self.x0.min(b.x0),
            self.y0.min(b.y0),
            self.x1.max(b.x1),
            self.y1.max(b.y1),
        )
    }
    fn shift(self, x: f32, y: f32) -> Self {
        Self::from(self.x0 + x, self.y0 + y, self.x1 + x, self.y1 + y)
    }
    fn pad(self, n: f32) -> Self {
        Self::from(self.x0 - n, self.y0 - n, self.x1 + n, self.y1 + n)
    }
    fn inside(self, b: Self) -> bool {
        self.x0 >= b.x0 && self.y0 >= b.y0 && self.x1 <= b.x1 && self.y1 <= b.y1
    }
    fn overlaps(self, b: Self) -> bool {
        self.x0 < b.x1 && b.x0 < self.x1 && self.y0 < b.y1 && b.y0 < self.y1
    }
    fn width(self) -> f32 {
        self.x1 - self.x0
    }
    fn draw(self, dst: &mut sk::Pixmap, tr: sk::Transform, rgba: Color, alpha: f32, pad: f32) {
        if let Some(path) = rounded(self.x0, self.y0, self.width(), self.y1 - self.y0, pad + 2.) {
            draw_solid(dst, &path, rgba, tr, alpha);
        }
    }
}
fn ink(token: &Token) -> Box2 {
    token
        .glyphs
        .iter()
        .fold(Box2::from(0., 0., token.width, 0.), |b, g| {
            g.glyph.sprite.as_ref().map_or(b, |p| {
                b.union(Box2::from(
                    g.x,
                    g.y,
                    g.x + p.width() as f32,
                    g.y + p.height() as f32,
                ))
            })
        })
}
struct Word {
    normal: Token,
    active: Option<Token>,
    b: Box2,
    normal_offset: f32,
    active_offset: f32,
    start: u32,
    end: u32,
}
impl Word {
    fn new(normal: Token, active: Option<Token>, start: u32, end: u32) -> Self {
        let a = ink(&normal);
        let b = active.as_ref().map_or(a, ink);
        let width = a.width().max(b.width());
        Self {
            normal,
            active,
            b: Box2::from(0., a.y0.min(b.y0), width, a.y1.max(b.y1)),
            normal_offset: (width - a.width()) * 0.5 - a.x0,
            active_offset: (width - b.width()) * 0.5 - b.x0,
            start,
            end,
        }
    }
}
struct Item {
    word: Word,
    x: f32,
    y: f32,
}
struct Phrase {
    start: u32,
    end: u32,
    items: Vec<Item>,
    area: Box2,
}
pub(super) struct Track {
    phrases: Vec<Phrase>,
    pad: f32,
    active_backing: Option<Color>,
    backing: Option<Color>,
}

impl Track {
    pub(super) fn compile(
        c: &mut Compiler,
        s: &TextStyle,
        spec: &Spec,
        pad: f32,
        cues: &[Cue],
        dims: [u32; 2],
    ) -> MotionResult<Self> {
        let [w, h] = dims.map(|v| v as f32);
        valid(w < h, "portrait captions require a vertical canvas")?;
        let [left, right] = spec.margins_percent;
        valid(
            (0. ..=90.).contains(&spec.top_percent)
                && (0. ..=45.).contains(&left)
                && (0. ..=45.).contains(&right)
                && (3..=6).contains(&spec.max_words)
                && spec.reserved_percent.len() <= 12,
            "invalid portrait caption top, margins, word limit or reserved region count",
        )?;
        let top = (h * spec.top_percent / 100.).ceil();
        let allowed = Box2::from(
            (w * left / 100.).ceil(),
            top,
            (w * (1. - right / 100.)).floor(),
            h,
        );
        let reserved = spec
            .reserved_percent
            .iter()
            .map(|r| {
                let [x, y, ww, hh] = *r;
                valid(
                    (0. ..=100.).contains(&x)
                        && (0. ..=100.).contains(&y)
                        && ww > 0.
                        && hh > 0.
                        && x + ww <= 100.
                        && y + hh <= 100.,
                    "invalid portrait caption reserved rectangle",
                )?;
                Ok(Box2::from(
                    w * x / 100.,
                    h * y / 100.,
                    w * (x + ww) / 100.,
                    h * (y + hh) / 100.,
                ))
            })
            .collect::<MotionResult<Vec<_>>>()?;
        let ratio = w / 360.;
        let size = |px: u16| (f32::from(px) * ratio).round().max(4.) as u16;
        let make = |font: &str, px: u16, color: Color| TextStyle {
            font: font.into(),
            size: size(px),
            color,
            align: s.align,
            max_width: None,
            line_height: None,
            stroke: None,
            shadow: None,
        };
        let normal = make(&s.font, s.size, s.color);
        let active = make(
            &spec.active_style.font,
            spec.active_style.size,
            spec.active_style.color,
        );
        valid((4..=256).contains(&s.size)&&(4..=256).contains(&spec.active_style.size)&&s.max_width.is_none(),"portrait caption sizes must be 4..256 at 360px wide; use portrait margins instead of style.max_width")?;
        c.style(&normal)?;
        c.style(&active)?;
        let pad = if spec.backing.is_some() || spec.active_backing.is_some() {
            (pad * ratio).round()
        } else {
            0.
        };
        let space = c.fonts[&normal.font]
            .metrics(' ', f32::from(normal.size))
            .advance_width
            .max(pad * 2. + 1.);
        let width = allowed.width() - pad * 2.;
        let line_spacing = (s
            .line_height
            .map_or(f32::from(normal.size) * 1.25, |n| n * ratio))
        .max(f32::from(active.size) * 1.1 + pad * 2.);
        valid(
            width > 0. && line_spacing.is_finite() && line_spacing > 0.,
            "portrait caption margins or line spacing leave no available area",
        )?;
        let mut phrases = Vec::new();
        for (i, cue) in cues.iter().enumerate() {
            let label = format!(
                "portrait caption cue {} ({}..{} ms)",
                i + 1,
                cue.start_ms,
                cue.end_ms
            );
            let mut source = Vec::new();
            if let Some(text) = &cue.text {
                for (j, line) in text.lines().enumerate() {
                    for (k, t) in line.split_whitespace().enumerate() {
                        source.push((t, 0, 0, j > 0 && k == 0));
                    }
                }
            } else {
                for w in &cue.words {
                    let (a, b) = w.start_ms.zip(w.end_ms).unwrap_or((0, 0));
                    source.push((w.text.as_str(), a, b, false));
                }
            }
            if source.is_empty() || source.len() > spec.max_words {
                return Err(format!(
                    "{label} has {} words; edit or run captions group (limit {})",
                    source.len(),
                    spec.max_words
                )
                .into());
            }
            let mut lines: Vec<(Vec<Item>, f32)> = vec![(Vec::new(), 0.)];
            for (token, start, end, new_line) in source {
                let plain = c.token(&normal, token, None)?;
                let emphasized = (start < end)
                    .then(|| c.token(&active, token, None))
                    .transpose()?;
                let word = Word::new(plain, emphasized, start, end);
                if word.b.width() > width {
                    return Err(format!(
                        "{label}: word {token:?} cannot fit between margins at either weight"
                    )
                    .into());
                }
                let (_, used) = lines.last().unwrap();
                if *used > 0. && (new_line || *used + space + word.b.width() > width) {
                    lines.push((Vec::new(), 0.));
                }
                if lines.len() > 2 {
                    return Err(format!(
                        "{label} needs more than two lines; shorten it or reduce caption sizes"
                    )
                    .into());
                }
                let (items, used) = lines.last_mut().unwrap();
                let x = if items.is_empty() { 0. } else { *used + space };
                *used = x + word.b.width();
                items.push(Item { word, x, y: 0. });
            }
            let mut items = Vec::new();
            let mut block: Option<Box2> = None;
            let mut last_bottom: Option<f32> = None;
            for (index, (line, line_width)) in lines.into_iter().enumerate() {
                let y0 = line.iter().map(|item| item.word.b.y0).fold(0., f32::min);
                let y1 = line.iter().map(|item| item.word.b.y1).fold(0., f32::max);
                let baseline = last_bottom.map_or(0., |bottom| {
                    (index as f32 * line_spacing)
                        .max(bottom + 2. * pad + 1. - y0)
                        .ceil()
                });
                last_bottom = Some(baseline + y1);
                let left = match s.align {
                    Align::Left => allowed.x0 + pad,
                    Align::Center => allowed.x0 + (allowed.width() - line_width) * 0.5,
                    Align::Right => allowed.x1 - pad - line_width,
                };
                for mut item in line {
                    item.x += left;
                    item.y = baseline;
                    let b = item.word.b.shift(item.x, item.y);
                    block = Some(block.map_or(b, |old| old.union(b)));
                    items.push(item);
                }
            }
            let area = block.ok_or("empty portrait caption phrase")?.pad(pad);
            let shift = (top - area.y0).ceil();
            let area = area.shift(0., shift);
            if !area.inside(allowed) || reserved.iter().any(|b| area.overlaps(*b)) {
                return Err(format!(
                    "{label} leaves the safe area or intersects a reserved overlay rectangle"
                )
                .into());
            }
            for item in &mut items {
                item.y += shift;
            }
            phrases.push(Phrase {
                start: cue.start_ms,
                end: cue.end_ms,
                items,
                area,
            });
        }
        Ok(Self {
            phrases,
            pad,
            active_backing: spec.active_backing,
            backing: spec.backing,
        })
    }
    fn phrase(&self, t: f64) -> Option<&Phrase> {
        let i = self.phrases.partition_point(|p| f64::from(p.start) <= t);
        i.checked_sub(1)
            .and_then(|i| self.phrases.get(i))
            .filter(|p| t < f64::from(p.end))
    }
    pub(super) fn active_at(&self, t: f64) -> bool {
        self.phrase(t).is_some()
    }
    pub(super) fn fits(&self, origin: [f32; 2], rect: [f32; 4]) -> bool {
        let [x0, y0, x1, y1] = rect;
        self.phrases.iter().all(|p| {
            p.area
                .shift(origin[0], origin[1])
                .inside(Box2::from(x0, y0, x1, y1))
        })
    }
    pub(super) fn draw(&self, t: f64, dst: &mut sk::Pixmap, tr: sk::Transform, alpha: f32) {
        let Some(p) = self.phrase(t) else { return };
        if let Some(bg) = self.backing {
            p.area.draw(dst, tr, bg, alpha, self.pad);
        }
        if let Some(bg) = self.active_backing {
            for item in &p.items {
                if item.word.active.is_some()
                    && (f64::from(item.word.start)..f64::from(item.word.end)).contains(&t)
                {
                    item.word
                        .b
                        .shift(item.x, item.y)
                        .pad(self.pad)
                        .draw(dst, tr, bg, alpha, self.pad);
                }
            }
        }
        for item in &p.items {
            let hot =
                item.word.active.as_ref().filter(|_| {
                    (f64::from(item.word.start)..f64::from(item.word.end)).contains(&t)
                });
            let (token, offset) = hot.map_or((&item.word.normal, item.word.normal_offset), |hot| {
                (hot, item.word.active_offset)
            });
            for glyph in &token.glyphs {
                if let Some(sprite) = &glyph.glyph.sprite {
                    draw_pixmap(
                        dst,
                        sprite,
                        tr.pre_translate(item.x + offset + glyph.x, item.y + glyph.y),
                        alpha,
                    );
                }
            }
        }
    }
}

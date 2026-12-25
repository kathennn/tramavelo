pub(super) mod portrait;
use super::captions::{validate_cues, Cue};
use super::format::{Align, TextStyle};
use super::{bounded, draw_pixmap, draw_solid, rounded, valid, Color, MotionResult};
use fontdue::{Font, FontSettings, Metrics};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};
use tiny_skia as sk;

#[derive(Default)]
pub(super) struct Compiler {
    fonts: BTreeMap<String, Font>,
    glyphs: HashMap<(String, u16, char, Color), Arc<Glyph>>,
    glyph_bytes: usize,
    placements: usize,
}
struct Glyph {
    metrics: Metrics,
    sprite: Option<sk::Pixmap>,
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
        )
    }
    fn glyph(&mut self, font: &str, size: u16, c: char, color: Color) -> MotionResult<Arc<Glyph>> {
        let key = (font.to_owned(), size, c, color);
        if let Some(g) = self.glyphs.get(&key) {
            return Ok(Arc::clone(g));
        }
        valid(self.glyphs.len() < 8192, "too many distinct text glyphs")?;
        let f = &self.fonts[font];
        valid(
            f.has_glyph(c) || c == ' ',
            &format!("font {font} has no glyph for U+{:04X}", c as u32),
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
        let sprite = if bytes > 0 {
            let (_, mask) = f.rasterize(c, f32::from(size));
            let mut rgba = Vec::with_capacity(bytes);
            for cov in mask {
                let a = (u32::from(cov) * u32::from(color[3]) + 127) / 255;
                rgba.extend(
                    color[..3]
                        .iter()
                        .map(|x| ((u32::from(*x) * a + 127) / 255) as u8),
                );
                rgba.push(a as u8);
            }
            Some(
                sk::Pixmap::from_vec(
                    rgba,
                    sk::IntSize::from_wh(m.width as u32, m.height as u32)
                        .ok_or("invalid glyph size")?,
                )
                .ok_or("invalid glyph pixels")?,
            )
        } else {
            None
        };
        self.glyph_bytes += bytes;
        let glyph = Arc::new(Glyph { metrics: m, sprite });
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
            let glyph = self.glyph(&s.font, s.size, c, s.color)?;
            let hot = hot
                .map(|col| self.glyph(&s.font, s.size, c, col))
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
    fn layout(&self, s: &TextStyle, lines: Vec<Vec<(Token, u32, u32)>>) -> Layout {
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
                let next = if line.is_empty() { x } else { x + space };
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
        Ok(self.layout(s, lines))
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
        })
    }
    pub(super) fn captions(
        &mut self,
        s: &TextStyle,
        active: Color,
        highlight: Color,
        pad: f32,
        cues: &[Cue],
    ) -> MotionResult<Captions> {
        self.style(s)?;
        valid((0.0..=64.0).contains(&pad), "invalid caption padding")?;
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
                self.layout(s, vec![words])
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
        })
    }
}

impl Layout {
    pub(super) fn draw(
        &self,
        dst: &mut sk::Pixmap,
        tr: sk::Transform,
        alpha: f32,
        highlight: Option<(f64, Color, f32, f32)>,
    ) {
        for r in &self.runs {
            let active =
                highlight.filter(|(t, _, _, _)| (f64::from(r.start)..f64::from(r.end)).contains(t));
            if let Some((_, col, pad, sz)) = active {
                if let Some(path) = rounded(
                    r.x - pad,
                    r.y - 0.81 * sz - pad,
                    r.token.width + 2. * pad,
                    sz + 2. * pad,
                    pad + 3.,
                ) {
                    draw_solid(dst, &path, col, tr, alpha);
                }
            }
            for g in &r.token.glyphs {
                let glyph = if active.is_some() {
                    g.hot.as_ref().unwrap_or(&g.glyph)
                } else {
                    &g.glyph
                };
                if let Some(p) = &glyph.sprite {
                    draw_pixmap(dst, p, tr.pre_translate(r.x + g.x, r.y + g.y), alpha);
                }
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
                Some((t, self.highlight, self.pad, self.size)),
            );
        }
    }
}

//! Common caption schema, importers and compositor for motion and timeline.
use super::{
    bounded,
    format::{Color, TextStyle},
    read_limited, text, valid, valid_time, Builder, MotionResult,
};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};
use tiny_skia as sk;

pub(super) const MAX_CUE_FILE: u64 = 2 << 20;
pub(super) const DEFAULT_FONT: &[u8] =
    include_bytes!("../../examples/motion/NotoSansDisplay-Bold.ttf");
/// SIL OFL notice for the bundled Noto Sans Display Bold font.
pub const FONT_LICENSE: &str = include_str!("../../examples/motion/OFL.txt");

/// Serializable settings and cue source, shared by motion and timeline projects.
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct CaptionSpec {
    pub(super) style: TextStyle,
    #[serde(default = "active")]
    pub(super) active: Color,
    #[serde(default = "highlight")]
    pub(super) highlight: Color,
    #[serde(default = "padding")]
    pub(super) pad: f32,
    /// Scale applied to the active word, without reflowing its neighbours.
    #[serde(default = "one")]
    pub(super) active_scale: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) portrait: Option<text::portrait::Spec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) cues: Option<Vec<Cue>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) file: Option<String>,
}
fn active() -> Color {
    [16, 24, 40, 255]
}
fn highlight() -> Color {
    [246, 202, 91, 255]
}
fn padding() -> f32 {
    4.
}
fn one() -> f32 {
    1.
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cue {
    pub(super) start_ms: u32,
    pub(super) end_ms: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(super) words: Vec<Word>,
}
#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Word {
    pub(super) text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) start_ms: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) end_ms: Option<u32>,
}

pub(super) fn validate_cues(cues: &[Cue]) -> MotionResult<()> {
    valid(
        (1..=2000).contains(&cues.len()),
        "captions need 1..=2000 cues",
    )?;
    let mut last = 0;
    for cue in cues {
        valid(
            last <= cue.start_ms && cue.start_ms < cue.end_ms && valid_time(cue.end_ms),
            "caption cues must have increasing times, be sorted and not overlap",
        )?;
        last = cue.end_ms;
        if let Some(text) = &cue.text {
            valid(cue.words.is_empty() && !text.trim().is_empty() && text.len() <= 4096 && text.lines().count() <= 12
                && !text.chars().any(|c| c.is_control() && c != '\n'),
                "caption phrase must have plain text (up to 4096 bytes and 12 lines) and no words array")?;
        } else {
            valid(
                (1..=128).contains(&cue.words.len()),
                "caption cue needs text or 1..=128 words",
            )?;
            let mut end = cue.start_ms;
            for word in &cue.words {
                valid(
                    !word.text.is_empty()
                        && word.text.len() <= 128
                        && !word
                            .text
                            .chars()
                            .any(|c| c.is_whitespace() || c.is_control()),
                    "caption words must be short single tokens",
                )?;
                if let Some((start, finish)) = word.start_ms.zip(word.end_ms) {
                    valid(
                        end <= start && start < finish && finish <= cue.end_ms,
                        "timed caption words must be sorted and not overlap within the cue",
                    )?;
                    end = finish;
                }
            }
        }
    }
    Ok(())
}

/// Validate JSON in the exact cue format used by the compositor.
pub fn validate_cue_json(data: &[u8]) -> MotionResult<()> {
    valid(
        data.len() <= MAX_CUE_FILE as usize,
        "caption file exceeds the byte budget",
    )?;
    let cues: Vec<Cue> = serde_json::from_slice(data)?;
    validate_cues(&cues)
}

/// Read SRT, plain WebVTT or a JSON cue array and return a validated editable
/// JSON array as UTF-8, without adding any word timing information.
pub fn convert_cues(path: &Path) -> MotionResult<Vec<u8>> {
    let cues = parse_file(path, &read_limited(path, MAX_CUE_FILE)?)?;
    let mut result = serde_json::to_vec_pretty(&cues)?;
    result.push(b'\n');
    Ok(result)
}

/// Split timed cues into editable short groups without inventing word times.
/// A boundary must be the existing start of a fully timed word.
pub fn group_cues(path: &Path, max_words: usize) -> MotionResult<Vec<u8>> {
    valid(
        (3..=6).contains(&max_words),
        "caption group --max-words must be 3..6",
    )?;
    let cues = parse_file(path, &read_limited(path, MAX_CUE_FILE)?)?;
    let mut out = Vec::new();
    for (idx, cue) in cues.into_iter().enumerate() {
        let fail = |reason: &str| {
            format!(
                "caption cue {} ({}..{} ms): {reason}",
                idx + 1,
                cue.start_ms,
                cue.end_ms
            )
        };
        if cue
            .text
            .as_ref()
            .is_some_and(|p| p.split_whitespace().count() > max_words)
        {
            return Err(fail(
                "long phrase has no word timing; split it manually or supply editable word timing",
            )
            .into());
        }
        let n = cue.words.len();
        if n <= max_words {
            out.push(cue);
            continue;
        }
        let mut best = vec![None; n + 1];
        best[n] = Some((0usize, n));
        for from in (0..n).rev() {
            for to in (from + 1..=(from + max_words).min(n)).rev() {
                if to < n
                    && cue.words[to]
                        .start_ms
                        .zip(cue.words[to].end_ms)
                        .is_none_or(|(start, _)| start <= cue.start_ms)
                {
                    continue;
                }
                let Some((suffix, _)) = best[to] else {
                    continue;
                };
                let len = to - from;
                let penalty = if len < 3 {
                    40 + (3 - len) * 10
                } else {
                    1 + (max_words - len).pow(2)
                };
                let score = penalty + suffix;
                if best[from].is_none_or(|(old, _)| score < old) {
                    best[from] = Some((score, to));
                }
            }
        }
        if best[0].is_none() {
            return Err(fail("cannot split at real word boundaries; edit this cue or mark more word starts and ends").into());
        }
        let mut cursor = 0;
        let mut start = cue.start_ms;
        while cursor < n {
            let (_, to) = best[cursor].ok_or("invalid group path")?;
            let end = if to == n {
                cue.end_ms
            } else {
                cue.words[to]
                    .start_ms
                    .ok_or("missing caption group boundary")?
            };
            out.push(Cue {
                start_ms: start,
                end_ms: end,
                text: None,
                words: cue.words[cursor..to].to_vec(),
            });
            cursor = to;
            start = end;
        }
    }
    validate_cues(&out)?;
    let mut bytes = serde_json::to_vec_pretty(&out)?;
    valid(
        bytes.len() < (MAX_CUE_FILE as usize),
        "grouped captions exceed the byte budget",
    )?;
    bytes.push(b'\n');
    Ok(bytes)
}

pub(super) fn parse_file(path: &Path, data: &[u8]) -> MotionResult<Vec<Cue>> {
    let source = std::str::from_utf8(data)?.trim_start_matches('\u{feff}');
    let cues = match path.extension().and_then(|ext| ext.to_str()) {
        Some("srt") => parse_plain(source, false)?,
        Some("vtt") => parse_plain(source, true)?,
        Some("json") => serde_json::from_str(source)?,
        _ => return Err("caption file must be .srt, .vtt or .json".into()),
    };
    validate_cues(&cues)?;
    Ok(cues)
}

fn parse_plain(s: &str, vtt: bool) -> MotionResult<Vec<Cue>> {
    let mut lines = s.lines();
    if vtt {
        let header = lines.next().unwrap_or_default();
        valid(
            header == "WEBVTT" || header.starts_with("WEBVTT ") || header.starts_with("WEBVTT\t"),
            "WebVTT requires a WEBVTT header",
        )?;
        valid(lines.next().is_some_and(|line| line.trim().is_empty()),
            "WebVTT requires a blank line after its header; timestamp maps and header metadata are unsupported")?;
    }
    let mut cues = Vec::new();
    let mut block = Vec::new();
    for line in lines.chain(std::iter::once("")) {
        if line.trim().is_empty() {
            if !block.is_empty() {
                if let Some(cue) = parse_block(&block, vtt)
                    .map_err(|e| format!("caption block after cue {}: {e}", cues.len()))?
                {
                    valid(cues.len() < 2000, "too many caption cues")?;
                    cues.push(cue);
                }
                block.clear();
            }
        } else {
            // NOTE blocks can be ignored, but the file size still bounds them.
            block.push(line);
        }
    }
    Ok(cues)
}

fn parse_block(lines: &[&str], vtt: bool) -> MotionResult<Option<Cue>> {
    if vtt
        && (lines[0] == "NOTE" || lines[0].starts_with("NOTE ") || lines[0].starts_with("NOTE\t"))
    {
        return Ok(None);
    }
    if vtt && matches!(lines[0], "STYLE" | "REGION") {
        return Err(
            "WebVTT STYLE and REGION blocks are unsupported; style captions in the project".into(),
        );
    }
    let timing = if lines[0].contains("-->") {
        0
    } else {
        valid(
            vtt || digits(lines[0].trim()),
            "SRT cue identifier must be numeric",
        )?;
        1
    };
    let line = lines
        .get(timing)
        .ok_or("caption is missing its timestamp line")?;
    let (a, b) = line
        .split_once("-->")
        .ok_or("caption timestamps must be separated by -->")?;
    let start_ms = timestamp(a.trim(), vtt)?;
    let end_ms = timestamp(b.trim(), vtt)?;
    let text = lines[timing + 1..].join("\n");
    valid(
        !text.contains(['<', '>']),
        "SRT and WebVTT import accepts plain text, not markup or voice tags",
    )?;
    let text = if vtt {
        text.replace("&nbsp;", " ")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&")
    } else {
        text
    };
    Ok(Some(Cue {
        start_ms,
        end_ms,
        text: Some(text),
        words: Vec::new(),
    }))
}

fn digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}
fn timestamp(s: &str, vtt: bool) -> MotionResult<u32> {
    const ERROR: &str = "invalid caption timestamp or unsupported cue settings";
    let (clock, ms) = s.split_once(if vtt { '.' } else { ',' }).ok_or(ERROR)?;
    let mut parts = clock.rsplit(':');
    let second = parts.next().ok_or(ERROR)?;
    let minute = parts.next().ok_or(ERROR)?;
    let hour = match parts.next() {
        Some(h) if h.len() >= 2 && digits(h) => h.parse::<u32>()?,
        None if vtt => 0,
        _ => return Err(ERROR.into()),
    };
    valid(
        parts.next().is_none()
            && second.len() == 2
            && minute.len() == 2
            && ms.len() == 3
            && digits(second)
            && digits(minute)
            && digits(ms),
        ERROR,
    )?;
    let (m, sec, milliseconds) = (
        minute.parse::<u32>()?,
        second.parse::<u32>()?,
        ms.parse::<u32>()?,
    );
    valid(m < 60 && sec < 60 && hour <= 3, ERROR)?;
    let total = ((hour * 60 + m) * 60 + sec) * 1000 + milliseconds;
    valid(
        valid_time(total),
        "caption timestamp exceeds the project time budget",
    )?;
    Ok(total)
}

/// A compiled caption track that draws through the same compositor as a motion layer.
pub struct CaptionOverlay {
    text: text::Captions,
    origin: [f32; 2],
}
impl CaptionOverlay {
    /// Loads only project-local assets. The origin is the first baseline in pixels.
    pub fn load(
        root: &Path,
        fonts: &BTreeMap<String, String>,
        spec: &CaptionSpec,
        origin: [f32; 2],
    ) -> MotionResult<Self> {
        Self::load_inner(root, fonts, spec, origin, None)
    }

    /// Compile a caption track in actual project pixels, including portrait placement.
    pub fn load_for_canvas(
        root: &Path,
        fonts: &BTreeMap<String, String>,
        spec: &CaptionSpec,
        origin: [f32; 2],
        canvas: [u32; 2],
    ) -> MotionResult<Self> {
        Self::load_inner(root, fonts, spec, origin, Some(canvas))
    }

    fn load_inner(
        root: &Path,
        fonts: &BTreeMap<String, String>,
        spec: &CaptionSpec,
        origin: [f32; 2],
        canvas: Option<[u32; 2]>,
    ) -> MotionResult<Self> {
        valid(
            spec.portrait.is_none() || origin == [0., 0.],
            "portrait captions use their own placement and require x and y to be zero",
        )?;
        valid(
            bounded(&origin),
            "caption baseline position is outside its bounds",
        )?;
        let mut build = Builder::new(root.canonicalize()?, false);
        build.canvas = canvas;
        build.fonts(fonts)?;
        Ok(Self {
            text: build.captions(spec)?,
            origin,
        })
    }

    /// Check glyphs and word highlights against a half-open pixel rectangle.
    pub fn fits_in(&self, rect: [f32; 4]) -> bool {
        self.text.fits(self.origin, rect)
    }

    /// Burn captions onto an opaque RGB8 frame at the start of the frame's interval.
    pub fn apply(
        &self,
        index: usize,
        fps: u32,
        width: u32,
        height: u32,
        rgb: &mut [u8],
    ) -> MotionResult<()> {
        let pixels = u64::from(width) * u64::from(height);
        valid(
            (1..=120).contains(&fps)
                && (1..=8_300_000).contains(&pixels)
                && u64::try_from(rgb.len())? == pixels * 3,
            "caption overlay does not match canvas or frame rate",
        )?;
        let t = index as f64 * 1000. / f64::from(fps);
        if !self.text.active_at(t) {
            return Ok(());
        }
        let mut data = Vec::with_capacity(pixels as usize * 4);
        for color in rgb.chunks_exact(3) {
            data.extend([color[0], color[1], color[2], 255]);
        }
        let mut canvas = sk::Pixmap::from_vec(
            data,
            sk::IntSize::from_wh(width, height).ok_or("invalid caption canvas")?,
        )
        .ok_or("invalid caption RGB buffer")?;
        self.text.draw(
            t,
            &mut canvas,
            sk::Transform::from_translate(self.origin[0], self.origin[1]),
            1.,
        );
        for (out, pixel) in rgb.chunks_exact_mut(3).zip(canvas.data().chunks_exact(4)) {
            out.copy_from_slice(&pixel[..3]);
        }
        Ok(())
    }
}

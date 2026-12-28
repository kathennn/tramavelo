use super::{
    format::{EffectKey, EffectSpec},
    valid, MotionResult,
};
use std::collections::VecDeque;
use tiny_skia as sk;

const MAX_BLUR_RADIUS: f32 = 32.;
const MAX_OUTLINE_WIDTH: f32 = 24.;
const MAX_MOTION_VECTOR: f32 = 96.;
const MAX_KEYS: usize = 256;

#[derive(Clone)]
pub(super) struct Strength {
    base: f32,
    start: u32,
    keys: Vec<Key>,
}

#[derive(Clone)]
struct Key {
    at_ms: u32,
    strength: f32,
    ease: super::format::Ease,
}

pub(super) enum Effect {
    Blur {
        radius: f32,
        strength: Strength,
    },
    Shadow {
        radius: f32,
        offset: [f32; 2],
        color: [u8; 4],
        strength: Strength,
    },
    Glow {
        radius: f32,
        color: [u8; 4],
        strength: Strength,
    },
    Outline {
        width: f32,
        color: [u8; 4],
        strength: Strength,
    },
    MotionBlur {
        vector: [f32; 2],
        samples: u8,
        strength: Strength,
    },
}

impl Effect {
    pub(super) fn compile(spec: EffectSpec, start: u32, end: u32) -> MotionResult<Self> {
        let compile_strength = |base, keys| Strength::compile(start, end, base, keys);
        match spec {
            EffectSpec::Blur {
                radius,
                strength,
                keys,
            } => {
                valid(
                    radius.is_finite() && (0. ..=MAX_BLUR_RADIUS).contains(&radius),
                    "motion blur effect radius must be 0..=32 px",
                )?;
                Ok(Self::Blur {
                    radius,
                    strength: compile_strength(strength, keys)?,
                })
            }
            EffectSpec::Shadow {
                radius,
                offset,
                color,
                strength,
                keys,
            } => {
                valid(
                    radius.is_finite() && (0. ..=MAX_BLUR_RADIUS).contains(&radius),
                    "motion shadow radius must be 0..=32 px",
                )?;
                valid(
                    offset
                        .iter()
                        .all(|v| v.is_finite() && v.abs() <= MAX_MOTION_VECTOR),
                    "motion shadow offset must be finite and within 96 px",
                )?;
                Ok(Self::Shadow {
                    radius,
                    offset,
                    color,
                    strength: compile_strength(strength, keys)?,
                })
            }
            EffectSpec::Glow {
                radius,
                color,
                strength,
                keys,
            } => {
                valid(
                    radius.is_finite() && (0. ..=MAX_BLUR_RADIUS).contains(&radius),
                    "motion glow radius must be 0..=32 px",
                )?;
                Ok(Self::Glow {
                    radius,
                    color,
                    strength: compile_strength(strength, keys)?,
                })
            }
            EffectSpec::Outline {
                width,
                color,
                strength,
                keys,
            } => {
                valid(
                    width.is_finite() && (0. ..=MAX_OUTLINE_WIDTH).contains(&width),
                    "motion outline width must be 0..=24 px",
                )?;
                Ok(Self::Outline {
                    width,
                    color,
                    strength: compile_strength(strength, keys)?,
                })
            }
            EffectSpec::MotionBlur {
                vector,
                samples,
                strength,
                keys,
            } => {
                valid(
                    vector
                        .iter()
                        .all(|v| v.is_finite() && v.abs() <= MAX_MOTION_VECTOR),
                    "motion blur vector must be finite and within 96 px",
                )?;
                valid(
                    (2..=16).contains(&samples),
                    "motion blur samples must be 2..=16",
                )?;
                Ok(Self::MotionBlur {
                    vector,
                    samples,
                    strength: compile_strength(strength, keys)?,
                })
            }
        }
    }

    pub(super) fn padding(&self) -> [usize; 2] {
        let blur_pad =
            |radius: f32, strength: &Strength| (radius * strength.max()).ceil() as usize * 3;
        match self {
            Self::Blur { radius, strength } => {
                let p = blur_pad(*radius, strength);
                [p, p]
            }
            Self::Shadow {
                radius,
                offset,
                strength,
                ..
            } => {
                let blur = blur_pad(*radius, strength);
                [
                    blur + (offset[0].abs() * strength.max()).ceil() as usize,
                    blur + (offset[1].abs() * strength.max()).ceil() as usize,
                ]
            }
            Self::Glow {
                radius, strength, ..
            } => {
                let p = blur_pad(*radius, strength);
                [p, p]
            }
            Self::Outline {
                width, strength, ..
            } => {
                let p = (width * strength.max()).ceil() as usize;
                [p, p]
            }
            Self::MotionBlur {
                vector, strength, ..
            } => [
                (vector[0].abs() * strength.max() * 0.5).ceil() as usize,
                (vector[1].abs() * strength.max() * 0.5).ceil() as usize,
            ],
        }
    }

    pub(super) fn apply(&self, t: f64, pixmap: &mut sk::Pixmap) -> MotionResult<()> {
        let strength = match self {
            Self::Blur { strength, .. }
            | Self::Shadow { strength, .. }
            | Self::Glow { strength, .. }
            | Self::Outline { strength, .. }
            | Self::MotionBlur { strength, .. } => strength.sample(t),
        };
        if strength <= 0. {
            return Ok(());
        }
        match self {
            Self::Blur { radius, .. } => box_blur(pixmap, (*radius * strength).ceil() as usize),
            Self::Shadow {
                radius,
                offset,
                color,
                ..
            } => {
                let alpha = shifted_alpha(
                    &alpha_channel(pixmap),
                    pixmap.width() as usize,
                    pixmap.height() as usize,
                    [offset[0] * strength, offset[1] * strength],
                );
                let mut shadow =
                    tint_alpha(&alpha, pixmap.width(), pixmap.height(), *color, strength)?;
                box_blur(&mut shadow, (*radius * strength).ceil() as usize);
                composite_under(pixmap, &shadow);
            }
            Self::Glow { radius, color, .. } => {
                let alpha = alpha_channel(pixmap);
                let mut glow =
                    tint_alpha(&alpha, pixmap.width(), pixmap.height(), *color, strength)?;
                box_blur(&mut glow, (*radius * strength).ceil() as usize);
                composite_under(pixmap, &glow);
            }
            Self::Outline { width, color, .. } => {
                let source = alpha_channel(pixmap);
                let radius = (*width * strength).ceil() as usize;
                if radius > 0 {
                    let dilated = dilate_alpha(
                        &source,
                        pixmap.width() as usize,
                        pixmap.height() as usize,
                        radius,
                    );
                    let outer: Vec<u8> = dilated
                        .iter()
                        .zip(source.iter())
                        .map(|(d, s)| d.saturating_sub(*s))
                        .collect();
                    let outline =
                        tint_alpha(&outer, pixmap.width(), pixmap.height(), *color, strength)?;
                    composite_under(pixmap, &outline);
                }
            }
            Self::MotionBlur {
                vector, samples, ..
            } => motion_blur(pixmap, *vector, *samples, strength),
        }
        Ok(())
    }
}

impl Strength {
    fn compile(start: u32, end: u32, base: f32, keys: Vec<EffectKey>) -> MotionResult<Self> {
        valid(
            base.is_finite() && (0. ..=1.).contains(&base),
            "motion effect strength must be 0..=1",
        )?;
        valid(keys.len() <= MAX_KEYS, "too many motion effect keys")?;
        let duration = end.saturating_sub(start);
        let mut previous = None;
        let mut compiled = Vec::with_capacity(keys.len());
        for key in keys {
            valid(
                key.at_ms <= duration
                    && key.strength.is_finite()
                    && (0. ..=1.).contains(&key.strength)
                    && previous.is_none_or(|time| time < key.at_ms),
                "effect keys must have ordered relative times inside the layer and strength 0..=1",
            )?;
            let at_ms = start
                .checked_add(key.at_ms)
                .ok_or("motion effect key time overflows")?;
            compiled.push(Key {
                at_ms,
                strength: key.strength,
                ease: key.ease,
            });
            previous = Some(key.at_ms);
        }
        Ok(Self {
            base,
            start,
            keys: compiled,
        })
    }

    fn sample(&self, t: f64) -> f32 {
        let i = self.keys.partition_point(|key| f64::from(key.at_ms) <= t);
        if i == 0 {
            let Some(next) = self.keys.first() else {
                return self.base;
            };
            let span = next.at_ms.saturating_sub(self.start);
            if span == 0 {
                return next.strength;
            }
            let p = ((t - f64::from(self.start)) / f64::from(span)).clamp(0., 1.) as f32;
            return mix(self.base, next.strength, next.ease.sample(p));
        }
        let previous = &self.keys[i - 1];
        let Some(next) = self.keys.get(i) else {
            return previous.strength;
        };
        let span = next.at_ms - previous.at_ms;
        let p = ((t - f64::from(previous.at_ms)) / f64::from(span)).clamp(0., 1.) as f32;
        mix(previous.strength, next.strength, next.ease.sample(p))
    }

    fn max(&self) -> f32 {
        self.keys
            .iter()
            .map(|key| key.strength)
            .fold(self.base, f32::max)
    }
}

fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn alpha_channel(pixmap: &sk::Pixmap) -> Vec<u8> {
    pixmap
        .data()
        .chunks_exact(4)
        .map(|pixel| pixel[3])
        .collect()
}

fn tint_alpha(
    alpha: &[u8],
    width: u32,
    height: u32,
    color: [u8; 4],
    strength: f32,
) -> MotionResult<sk::Pixmap> {
    let mut data = vec![0; alpha.len() * 4];
    for (mask, pixel) in alpha.iter().zip(data.chunks_exact_mut(4)) {
        let a = (f32::from(*mask) * (f32::from(color[3]) / 255.) * strength)
            .round()
            .clamp(0., 255.) as u8;
        pixel[3] = a;
        for channel in 0..3 {
            pixel[channel] = ((u32::from(color[channel]) * u32::from(a) + 127) / 255) as u8;
        }
    }
    sk::Pixmap::from_vec(
        data,
        sk::IntSize::from_wh(width, height).ok_or("invalid effect image size")?,
    )
    .ok_or_else(|| "invalid effect image pixels".into())
}

fn composite_under(pixmap: &mut sk::Pixmap, background: &sk::Pixmap) {
    let original = pixmap.clone();
    let paint = sk::PixmapPaint::default();
    let mut combined = background.clone();
    combined.draw_pixmap(
        0,
        0,
        original.as_ref(),
        &paint,
        sk::Transform::identity(),
        None,
    );
    pixmap.data_mut().copy_from_slice(combined.data());
}

fn box_blur(pixmap: &mut sk::Pixmap, radius: usize) {
    if radius == 0 {
        return;
    }
    let width = pixmap.width() as usize;
    let height = pixmap.height() as usize;
    let mut current = pixmap.data().to_vec();
    let mut horizontal = vec![0; current.len()];
    let mut output = vec![0; current.len()];
    for _ in 0..3 {
        box_pass(&current, &mut horizontal, width, height, radius, true);
        box_pass(&horizontal, &mut output, width, height, radius, false);
        std::mem::swap(&mut current, &mut output);
    }
    pixmap.data_mut().copy_from_slice(&current);
}

fn box_pass(
    source: &[u8],
    output: &mut [u8],
    width: usize,
    height: usize,
    radius: usize,
    horizontal: bool,
) {
    let line_count = if horizontal { height } else { width };
    let line_len = if horizontal { width } else { height };
    let divisor = (radius * 2 + 1) as u32;
    for line in 0..line_count {
        let mut sum = [0u32; 4];
        for position in 0..=radius.min(line_len.saturating_sub(1)) {
            let at = pixel_offset(line, position, width, horizontal);
            for channel in 0..4 {
                sum[channel] += u32::from(source[at + channel]);
            }
        }
        for position in 0..line_len {
            if position > 0 {
                let leaving = position as isize - radius as isize - 1;
                if leaving >= 0 {
                    let at = pixel_offset(line, leaving as usize, width, horizontal);
                    for channel in 0..4 {
                        sum[channel] -= u32::from(source[at + channel]);
                    }
                }
                let entering = position + radius;
                if entering < line_len {
                    let at = pixel_offset(line, entering, width, horizontal);
                    for channel in 0..4 {
                        sum[channel] += u32::from(source[at + channel]);
                    }
                }
            }
            let at = pixel_offset(line, position, width, horizontal);
            for channel in 0..4 {
                output[at + channel] = ((sum[channel] + divisor / 2) / divisor) as u8;
            }
        }
    }
}

fn pixel_offset(line: usize, position: usize, width: usize, horizontal: bool) -> usize {
    if horizontal {
        (line * width + position) * 4
    } else {
        (position * width + line) * 4
    }
}

fn shifted_alpha(source: &[u8], width: usize, height: usize, offset: [f32; 2]) -> Vec<u8> {
    let mut shifted = vec![0; source.len()];
    for y in 0..height {
        for x in 0..width {
            shifted[y * width + x] = sample_alpha(
                source,
                width,
                height,
                x as f32 - offset[0],
                y as f32 - offset[1],
            )
            .round()
            .clamp(0., 255.) as u8;
        }
    }
    shifted
}

fn sample_alpha(source: &[u8], width: usize, height: usize, x: f32, y: f32) -> f32 {
    let x0 = x.floor() as isize;
    let y0 = y.floor() as isize;
    let fx = x - x.floor();
    let fy = y - y.floor();
    let at = |px: isize, py: isize| -> f32 {
        if px < 0 || py < 0 || px >= width as isize || py >= height as isize {
            0.
        } else {
            f32::from(source[py as usize * width + px as usize])
        }
    };
    let top = at(x0, y0) * (1. - fx) + at(x0 + 1, y0) * fx;
    let bottom = at(x0, y0 + 1) * (1. - fx) + at(x0 + 1, y0 + 1) * fx;
    top * (1. - fy) + bottom * fy
}

fn dilate_alpha(source: &[u8], width: usize, height: usize, radius: usize) -> Vec<u8> {
    let mut horizontal = vec![0; source.len()];
    let mut output = vec![0; source.len()];
    max_pass(source, &mut horizontal, width, height, radius, true);
    max_pass(&horizontal, &mut output, width, height, radius, false);
    output
}

fn max_pass(
    source: &[u8],
    output: &mut [u8],
    width: usize,
    height: usize,
    radius: usize,
    horizontal: bool,
) {
    let line_count = if horizontal { height } else { width };
    let line_len = if horizontal { width } else { height };
    for line in 0..line_count {
        let mut queue: VecDeque<usize> = VecDeque::new();
        let mut next = 0usize;
        for center in 0..line_len {
            let right = (center + radius).min(line_len - 1);
            while next <= right {
                let value = source[alpha_offset(line, next, width, horizontal)];
                while queue.back().is_some_and(|&last| {
                    source[alpha_offset(line, last, width, horizontal)] <= value
                }) {
                    queue.pop_back();
                }
                queue.push_back(next);
                next += 1;
            }
            let left = center.saturating_sub(radius);
            while queue.front().is_some_and(|&first| first < left) {
                queue.pop_front();
            }
            output[alpha_offset(line, center, width, horizontal)] = source[alpha_offset(
                line,
                *queue.front().expect("nonempty max window"),
                width,
                horizontal,
            )];
        }
    }
}

fn alpha_offset(line: usize, position: usize, width: usize, horizontal: bool) -> usize {
    if horizontal {
        line * width + position
    } else {
        position * width + line
    }
}

fn motion_blur(pixmap: &mut sk::Pixmap, vector: [f32; 2], samples: u8, strength: f32) {
    if strength <= 0. || (vector[0] == 0. && vector[1] == 0.) {
        return;
    }
    let width = pixmap.width() as usize;
    let height = pixmap.height() as usize;
    let source = pixmap.data().to_vec();
    let mut output = vec![0; source.len()];
    let denominator = f32::from(samples);
    for y in 0..height {
        for x in 0..width {
            let at = (y * width + x) * 4;
            for channel in 0..4 {
                let mut sum = 0.;
                for sample in 0..samples {
                    let phase = f32::from(sample) / f32::from(samples - 1) - 0.5;
                    sum += sample_channel(
                        &source,
                        width,
                        height,
                        x as f32 + vector[0] * strength * phase,
                        y as f32 + vector[1] * strength * phase,
                        channel,
                    );
                }
                output[at + channel] = (sum / denominator).round().clamp(0., 255.) as u8;
            }
        }
    }
    pixmap.data_mut().copy_from_slice(&output);
}

fn sample_channel(
    source: &[u8],
    width: usize,
    height: usize,
    x: f32,
    y: f32,
    channel: usize,
) -> f32 {
    let x0 = x.floor() as isize;
    let y0 = y.floor() as isize;
    let fx = x - x.floor();
    let fy = y - y.floor();
    let at = |px: isize, py: isize| -> f32 {
        if px < 0 || py < 0 || px >= width as isize || py >= height as isize {
            0.
        } else {
            f32::from(source[(py as usize * width + px as usize) * 4 + channel])
        }
    };
    let top = at(x0, y0) * (1. - fx) + at(x0 + 1, y0) * fx;
    let bottom = at(x0, y0 + 1) * (1. - fx) + at(x0 + 1, y0 + 1) * fx;
    top * (1. - fy) + bottom * fy
}

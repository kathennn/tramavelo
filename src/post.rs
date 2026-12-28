//! Post-processing that a frame can run after the raster pass.
//!
//! The first piece is depth of field, which is what separates a CPU render from
//! the stylised 3D reference: a sharp foreground and a soft background. It runs
//! on the finished colour buffer plus a linear depth buffer, so it does not
//! touch the rasterizer.
//!
//! The blur happens at a reduced resolution and is blended back by the circle of
//! confusion, which is the cheap standard approximation: a full-resolution blur
//! costs about 100 ms per 1080x1920 frame on a two-core sandbox, a quarter
//! resolution one a few milliseconds.

use rayon::prelude::*;

/// Depth-of-field settings for one frame.
#[derive(Clone, Copy, Debug)]
pub struct Dof {
    /// Distance in scene units that is perfectly sharp.
    pub focus: f32,
    /// How fast focus falls off with distance. 1 is a mild lens, 8 is strong.
    pub aperture: f32,
    /// Largest blur radius in full-resolution pixels.
    pub max_radius: f32,
    /// Downscale factor for the blur pass: 2, 4 or 8.
    pub scale: u32,
}

impl Default for Dof {
    fn default() -> Self {
        Self {
            focus: 6.,
            aperture: 2.,
            max_radius: 14.,
            scale: 4,
        }
    }
}

impl Dof {
    /// Signed circle of confusion in full-resolution pixels. Zero means sharp.
    /// A non-positive or non-finite depth (sky, missing geometry) is treated as
    /// far away, which blurs it like a background.
    pub fn coc(&self, depth: f32) -> f32 {
        let max = self.max_radius.max(0.);
        if max == 0. {
            return 0.;
        }
        let depth = if depth.is_finite() && depth > 0. {
            depth
        } else {
            f32::INFINITY
        };
        if !depth.is_finite() {
            return max;
        }
        let focus = self.focus.max(0.01);
        // Normalise by the pixel's own depth, so the curve keeps growing with
        // distance instead of saturating the moment the subject leaves focus.
        let signed = (depth - focus) / depth * self.aperture;
        (signed.abs().min(1.) * max) * signed.signum()
    }

    /// Blend a blurred copy of `rgb` back over the frame, weighted per pixel by
    /// the circle of confusion. `depth` holds one linear depth per pixel.
    pub fn apply(&self, rgb: &mut [u8], depth: &[f32], w: usize, h: usize) {
        if w == 0 || h == 0 || rgb.len() < w * h * 3 || depth.len() < w * h {
            return;
        }
        let scale = self.scale.clamp(1, 8) as usize;
        let (lw, lh) = (w.div_ceil(scale), h.div_ceil(scale));
        if lw == 0 || lh == 0 || self.max_radius <= 0. {
            return;
        }
        // Downsample colour and collect the strongest circle of confusion per
        // low-resolution pixel.
        // Weighted gather: only pixels that are out of focus contribute to the
        // blurred copy. A plain average would drag the bright foreground into
        // the background and leave a halo around every silhouette.
        let mut weighted = vec![0f32; lw * lh * 3];
        let mut weights = vec![0f32; lw * lh * 3];
        weighted
            .par_chunks_mut(lw * 3)
            .zip(weights.par_chunks_mut(lw * 3))
            .enumerate()
            .for_each(|(ly, (row, wrow))| {
                for y in ly * scale..(ly * scale + scale).min(h) {
                    for x in 0..w {
                        let coc = (self.coc(depth[y * w + x]).abs() / self.max_radius).clamp(0., 1.);
                        if coc <= 0.01 {
                            continue;
                        }
                        let j = (x / scale) * 3;
                        let i = (y * w + x) * 3;
                        for c in 0..3 {
                            row[j + c] += f32::from(rgb[i + c]) * coc;
                        }
                        wrow[j] += coc;
                        wrow[j + 1] += coc;
                        wrow[j + 2] += coc;
                    }
                }
            });
        let radius = (self.max_radius / scale as f32).round().max(1.) as usize;
        let blurred = box_blur_rgb(&weighted, lw, lh, radius);
        let coverage = box_blur_rgb(&weights, lw, lh, radius);
        rgb.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
            let ly = y / scale;
            for x in 0..w {
                // The pixel's own circle of confusion, not the cell's maximum:
                // a cell-sized weight puts stair steps along every silhouette.
                let coc = (self.coc(depth[y * w + x]).abs() / self.max_radius).clamp(0., 1.);
                if coc <= 0.01 {
                    continue;
                }
                let i = x * 3;
                let j = (ly * lw + x / scale) * 3;
                let cover = coverage[j].max(1e-4);
                for c in 0..3 {
                    let a = f32::from(row[i + c]);
                    let b = blurred[j + c] / cover;
                    row[i + c] = (a + (b - a) * coc).clamp(0., 255.).round() as u8;
                }
            }
        });
    }
}

/// Three box passes per axis with a sliding window, so the radius is free.
fn box_blur_rgb(src: &[f32], w: usize, h: usize, radius: usize) -> Vec<f32> {
    let mut a = src.to_vec();
    let mut b = vec![0f32; a.len()];
    if radius == 0 {
        return a;
    }
    for _ in 0..3 {
        for y in 0..h {
            for c in 0..3 {
                let mut sum: f32 = (0..=radius.min(w - 1))
                    .map(|x| a[(y * w + x) * 3 + c])
                    .sum();
                let mut count = (radius.min(w - 1) + 1) as f32;
                for x in 0..w {
                    b[(y * w + x) * 3 + c] = sum / count;
                    if x + radius + 1 < w {
                        sum += a[(y * w + x + radius + 1) * 3 + c];
                        count += 1.;
                    }
                    if x >= radius {
                        sum -= a[(y * w + x - radius) * 3 + c];
                        count -= 1.;
                    }
                }
            }
        }
        for x in 0..w {
            for c in 0..3 {
                let mut sum: f32 = (0..=radius.min(h - 1))
                    .map(|y| b[(y * w + x) * 3 + c])
                    .sum();
                let mut count = (radius.min(h - 1) + 1) as f32;
                for y in 0..h {
                    a[(y * w + x) * 3 + c] = sum / count;
                    if y + radius + 1 < h {
                        sum += b[((y + radius + 1) * w + x) * 3 + c];
                        count += 1.;
                    }
                    if y >= radius {
                        sum -= b[((y - radius) * w + x) * 3 + c];
                        count -= 1.;
                    }
                }
            }
        }
    }
    a
}

/// Bloom: bright areas spill a soft glow over their neighbours.
///
/// This is the cheapest half of the reference look: a threshold, a blurred copy
/// at reduced resolution, and an additive composite.
#[derive(Clone, Copy, Debug)]
pub struct Bloom {
    /// Luma in 0..=255 where the glow starts. Below it nothing is added.
    pub threshold: f32,
    /// Glow radius in full-resolution pixels.
    pub radius: f32,
    /// How much of the glow is added back, 0..=4.
    pub intensity: f32,
    /// Downscale factor for the glow pass: 2, 4 or 8.
    pub scale: u32,
}

impl Default for Bloom {
    fn default() -> Self {
        Self {
            threshold: 200.,
            radius: 24.,
            intensity: 0.8,
            scale: 4,
        }
    }
}

impl Bloom {
    pub fn apply(&self, rgb: &mut [u8], w: usize, h: usize) {
        if w == 0 || h == 0 || rgb.len() < w * h * 3 || self.intensity <= 0. || self.radius <= 0. {
            return;
        }
        let scale = self.scale.clamp(1, 8) as usize;
        let (lw, lh) = (w.div_ceil(scale), h.div_ceil(scale));
        if lw == 0 || lh == 0 {
            return;
        }
        let floor = self.threshold.clamp(0., 255.);
        let span = (255. - floor).max(1.);
        let mut small = vec![0f32; lw * lh * 3];
        small
            .par_chunks_mut(lw * 3)
            .enumerate()
            .for_each(|(ly, row)| {
                let y0 = ly * scale;
                for y in y0..(y0 + scale).min(h) {
                    for x in 0..w {
                        let i = (y * w + x) * 3;
                        let j = (x / scale) * 3;
                        let (r, g, b) = (
                            f32::from(rgb[i]),
                            f32::from(rgb[i + 1]),
                            f32::from(rgb[i + 2]),
                        );
                        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
                        let weight = ((luma - floor) / span).clamp(0., 1.);
                        if weight <= 0. {
                            continue;
                        }
                        row[j] += r * weight;
                        row[j + 1] += g * weight;
                        row[j + 2] += b * weight;
                    }
                }
            });
        let area = (scale * scale) as f32;
        for v in small.iter_mut() {
            *v /= area;
        }
        let radius = (self.radius / scale as f32).round().max(1.) as usize;
        let glow = box_blur_rgb(&small, lw, lh, radius);
        let gain = self.intensity;
        rgb.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
            let ly = y / scale;
            for x in 0..w {
                let i = x * 3;
                let j = (ly * lw + x / scale) * 3;
                for c in 0..3 {
                    let v = f32::from(row[i + c]) + glow[j + c] * gain;
                    row[i + c] = v.clamp(0., 255.).round() as u8;
                }
            }
        });
    }
}

/// Colour grade: exposure, contrast, saturation, a warm/cool shift and a
/// vignette, all in one per-pixel pass.
#[derive(Clone, Copy, Debug)]
pub struct Grade {
    /// Stops of exposure, -4..=4. 0 leaves the frame alone.
    pub exposure: f32,
    /// Contrast around mid grey, 0..=3. 1 is neutral.
    pub contrast: f32,
    /// Saturation, 0..=3. 0 is greyscale, 1 is neutral.
    pub saturation: f32,
    /// Warm (positive) or cool (negative) shift, -1..=1.
    pub temperature: f32,
    /// Corner darkening, 0..=1.
    pub vignette: f32,
}

impl Default for Grade {
    fn default() -> Self {
        Self {
            exposure: 0.,
            contrast: 1.1,
            saturation: 1.1,
            temperature: 0.05,
            vignette: 0.25,
        }
    }
}

impl Grade {
    pub fn apply(&self, rgb: &mut [u8], w: usize, h: usize) {
        if w == 0 || h == 0 || rgb.len() < w * h * 3 {
            return;
        }
        let gain = 2f32.powf(self.exposure.clamp(-4., 4.));
        let contrast = self.contrast.clamp(0., 3.);
        let saturation = self.saturation.clamp(0., 3.);
        let warm = self.temperature.clamp(-1., 1.);
        let vignette = self.vignette.clamp(0., 1.);
        // Exposure, contrast and the warm/cool shift act on one channel at a
        // time, so they collapse into three 256-entry tables and the per-pixel
        // work is a lookup plus the saturation blend.
        let mut lut = [[0f32; 256]; 3];
        let shift = [1. + 0.18 * warm, 1., 1. - 0.18 * warm];
        for (c, table) in lut.iter_mut().enumerate() {
            for (v, slot) in table.iter_mut().enumerate() {
                let x = v as f32 / 255. * gain * shift[c];
                *slot = ((x - 0.5) * contrast + 0.5).clamp(0., 1.);
            }
        }
        let (cx, cy) = (w as f32 * 0.5, h as f32 * 0.5);
        let far2 = (cx * cx + cy * cy).max(1.);
        let dx2: Vec<f32> = (0..w)
            .map(|x| {
                let d = x as f32 + 0.5 - cx;
                d * d / far2
            })
            .collect();
        rgb.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
            let dy = y as f32 + 0.5 - cy;
            let dy2 = dy * dy / far2;
            for (x, px) in row.chunks_mut(3).enumerate() {
                let mut c = [
                    lut[0][px[0] as usize],
                    lut[1][px[1] as usize],
                    lut[2][px[2] as usize],
                ];
                if saturation != 1. {
                    let luma = 0.2126 * c[0] + 0.7152 * c[1] + 0.0722 * c[2];
                    for v in c.iter_mut() {
                        *v = luma + (*v - luma) * saturation;
                    }
                }
                if vignette > 0. {
                    let k = 1. - vignette * (dx2[x] + dy2).min(1.);
                    for v in c.iter_mut() {
                        *v *= k;
                    }
                }
                for (k, v) in c.iter().enumerate() {
                    px[k] = (v.clamp(0., 1.) * 255.).round() as u8;
                }
            }
        });
    }
}

/// Film grain, deterministic for a given seed so a re-render matches.
#[derive(Clone, Copy, Debug)]
pub struct Grain {
    /// Strength in 0..=64 levels of noise.
    pub amount: f32,
    pub seed: u32,
}

impl Default for Grain {
    fn default() -> Self {
        Self {
            amount: 6.,
            seed: 1,
        }
    }
}

impl Grain {
    pub fn apply(&self, rgb: &mut [u8], w: usize, h: usize) {
        if w == 0 || h == 0 || rgb.len() < w * h * 3 || self.amount <= 0. {
            return;
        }
        let amount = self.amount.clamp(0., 64.);
        let seed = self.seed;
        rgb.par_chunks_mut(w * 3).enumerate().for_each(|(y, row)| {
            for (x, px) in row.chunks_mut(3).enumerate() {
                let n = noise(x as u32, y as u32, seed) * amount;
                for slot in px.iter_mut() {
                    let v = f32::from(*slot) + n;
                    *slot = v.clamp(0., 255.).round() as u8;
                }
            }
        });
    }
}

/// Deterministic noise in -1..=1.
fn noise(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x
        .wrapping_mul(0x9E37_79B9)
        .wrapping_add(y.wrapping_mul(0x85EB_CA6B))
        .wrapping_add(seed.wrapping_mul(0xC2B2_AE35));
    h ^= h >> 15;
    h = h.wrapping_mul(0x2545_F491);
    h ^= h >> 13;
    (h as f32 / u32::MAX as f32) * 2. - 1.
}

/// A whole post stack in the order a frame should take it.
#[derive(Clone, Copy, Debug, Default)]
pub struct Stack {
    pub dof: Option<Dof>,
    pub bloom: Option<Bloom>,
    pub grade: Option<Grade>,
    pub grain: Option<Grain>,
}

impl Stack {
    /// Run every configured stage. `depth` is only needed when depth of field
    /// is set; a stack without it works on a plain RGB buffer.
    pub fn apply(&self, rgb: &mut [u8], depth: Option<&[f32]>, w: usize, h: usize) {
        if let (Some(dof), Some(depth)) = (self.dof, depth) {
            dof.apply(rgb, depth, w, h);
        }
        if let Some(bloom) = self.bloom {
            bloom.apply(rgb, w, h);
        }
        if let Some(grade) = self.grade {
            grade.apply(rgb, w, h);
        }
        if let Some(grain) = self.grain {
            grain.apply(rgb, w, h);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.dof.is_none() && self.bloom.is_none() && self.grade.is_none() && self.grain.is_none()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn frame(w: usize, h: usize) -> (Vec<u8>, Vec<f32>) {
        // Left half sharp at the focus distance, right half far away, with a
        // hard edge between them so any blur is obvious.
        let mut rgb = vec![0u8; w * h * 3];
        let mut depth = vec![0f32; w * h];
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                let sharp = x < w / 2;
                let value = if sharp { 240 } else { 40 };
                rgb[i] = value;
                rgb[i + 1] = value;
                rgb[i + 2] = value;
                depth[y * w + x] = if sharp { 6. } else { 60. };
            }
        }
        (rgb, depth)
    }

    /// A debug build runs these kernels unoptimised and a shared CI runner runs
    /// them next to other jobs, so a debug build gets a looser ceiling. It still
    /// catches accidental quadratic work; the frame budget applies to release.
    fn budget(release_ms: f64) -> f64 {
        if cfg!(debug_assertions) {
            release_ms * 5.
        } else {
            release_ms
        }
    }

    #[test]
    fn circle_of_confusion_is_zero_at_focus_and_grows_with_distance() {
        let dof = Dof::default();
        assert_eq!(dof.coc(dof.focus), 0.);
        let near = dof.coc(dof.focus * 1.2).abs();
        let far = dof.coc(dof.focus * 2.).abs();
        assert!(far > near, "{far} should exceed {near}");
        assert!(dof.coc(dof.focus * 0.5).abs() > 0., "closer than focus blurs too");
        assert_eq!(dof.coc(f32::INFINITY), dof.max_radius);
        assert_eq!(dof.coc(0.), dof.max_radius, "missing depth reads as far");
        let flat = Dof {
            max_radius: 0.,
            ..dof
        };
        assert_eq!(flat.coc(60.), 0., "zero radius disables the effect");
    }

    #[test]
    fn sharp_pixels_keep_their_value_and_far_pixels_soften() {
        let (w, h) = (160, 90);
        let (mut rgb, depth) = frame(w, h);
        let original = rgb.clone();
        let dof = Dof {
            focus: 6.,
            aperture: 2.,
            max_radius: 12.,
            scale: 4,
        };
        dof.apply(&mut rgb, &depth, w, h);
        let inside = (h / 2 * w + 10) * 3;
        assert_eq!(
            &rgb[inside..inside + 3],
            &original[inside..inside + 3],
            "pixels well inside the in-focus area are untouched"
        );
        let far = (h / 2 * w + w - 2) * 3;
        assert_eq!(rgb[far], original[far], "a flat far region keeps its value");
        // Only out-of-focus pixels feed the blur, so the bright foreground must
        // not leak across the depth edge into the background.
        let edge = (h / 2 * w + w / 2 + 1) * 3;
        assert_eq!(
            rgb[edge], original[edge],
            "the sharp foreground does not bleed into the background"
        );
    }

    #[test]
    fn a_full_frame_defocus_stays_cheap() {
        let (w, h) = (1080, 1920);
        let (mut rgb, depth) = frame(w, h);
        let dof = Dof::default();
        let start = Instant::now();
        dof.apply(&mut rgb, &depth, w, h);
        let ms = start.elapsed().as_secs_f64() * 1000.;
        println!("quarter-resolution depth of field: {ms:.1} ms for {w}x{h}");
        let limit = budget(400.);
        assert!(ms < limit, "depth of field must stay usable, took {ms} ms (limit {limit} ms)");
    }
    fn dark_frame_with_hot_spot(w: usize, h: usize) -> Vec<u8> {
        let mut rgb = vec![0u8; w * h * 3];
        for y in h / 2 - 4..h / 2 + 4 {
            for x in w / 2 - 4..w / 2 + 4 {
                let i = (y * w + x) * 3;
                rgb[i..i + 3].fill(255);
            }
        }
        rgb
    }

    #[test]
    fn bloom_only_lifts_pixels_near_a_bright_area() {
        let (w, h) = (160, 90);
        let mut rgb = dark_frame_with_hot_spot(w, h);
        let before = rgb.clone();
        Bloom {
            threshold: 200.,
            radius: 16.,
            intensity: 1.,
            scale: 4,
        }
        .apply(&mut rgb, w, h);
        let near = (h / 2 * w + w / 2 + 8) * 3;
        assert!(rgb[near] > before[near], "the glow reaches past the spot");
        let corner = 0;
        assert_eq!(rgb[corner], before[corner], "far corners stay black");
    }

    #[test]
    fn grade_lifts_exposure_and_desaturates() {
        let (w, h) = (4, 1);
        let mut rgb = vec![128u8; w * h * 3];
        Grade {
            exposure: 1.,
            contrast: 1.,
            saturation: 1.,
            temperature: 0.,
            vignette: 0.,
        }
        .apply(&mut rgb, w, h);
        assert!(rgb[0] > 200, "one stop of exposure doubles mid grey");
        let mut flat = vec![200u8, 60, 60, 200, 60, 60];
        Grade {
            exposure: 0.,
            contrast: 1.,
            saturation: 0.,
            temperature: 0.,
            vignette: 0.,
        }
        .apply(&mut flat, 2, 1);
        assert_eq!(flat[0], flat[1], "saturation 0 gives equal channels");
        assert!(flat[0] > 60, "and keeps the luma of the original colour");
    }

    #[test]
    fn grain_is_deterministic_per_seed() {
        let mut a = vec![120u8; 32 * 32 * 3];
        let mut b = a.clone();
        let mut c = a.clone();
        let grain = Grain {
            amount: 20.,
            seed: 7,
        };
        grain.apply(&mut a, 32, 32);
        grain.apply(&mut b, 32, 32);
        Grain { amount: 20., seed: 8 }.apply(&mut c, 32, 32);
        assert_eq!(a, b, "same seed, same grain");
        assert_ne!(a, c, "a different seed gives different grain");
        assert_ne!(a, vec![120u8; 32 * 32 * 3], "grain changes the frame");
    }

    #[test]
    fn defocus_smooths_detail_on_the_far_side_only() {
        let (w, h) = (160, 90);
        let mut rgb = vec![0u8; w * h * 3];
        let mut depth = vec![0f32; w * h];
        // Left half sharp with a checkerboard, right half far with the same
        // checkerboard: the far one should lose its contrast, the near one not.
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 3;
                let on = (x / 2 + y / 2) % 2 == 0;
                let v = if on { 220 } else { 30 };
                rgb[i] = v;
                rgb[i + 1] = v;
                rgb[i + 2] = v;
                depth[y * w + x] = if x < w / 2 { 6. } else { 60. };
            }
        }
        let dof = Dof {
            focus: 6.,
            aperture: 2.,
            max_radius: 12.,
            scale: 4,
        };
        dof.apply(&mut rgb, &depth, w, h);
        let spread = |x0: usize, x1: usize| {
            let mut lo = 255u8;
            let mut hi = 0u8;
            for y in 0..h {
                for x in x0..x1 {
                    let v = rgb[(y * w + x) * 3];
                    lo = lo.min(v);
                    hi = hi.max(v);
                }
            }
            hi - lo
        };
        assert!(
            spread(4, w / 2 - 8) > 150,
            "the in-focus checkerboard keeps its contrast"
        );
        assert!(
            spread(w / 2 + 8, w - 4) < 60,
            "the far checkerboard is smoothed away"
        );
    }

    #[test]
    fn a_full_post_stack_stays_inside_a_frame_budget() {
        let (w, h) = (1080, 1920);
        let (mut rgb, depth) = frame(w, h);
        let stack = Stack {
            dof: Some(Dof::default()),
            bloom: Some(Bloom::default()),
            grade: Some(Grade::default()),
            grain: Some(Grain::default()),
        };
        let start = Instant::now();
        stack.apply(&mut rgb, Some(&depth), w, h);
        let ms = start.elapsed().as_secs_f64() * 1000.;
        println!("full post stack: {ms:.1} ms for {w}x{h}");
        let limit = budget(600.);
        assert!(ms < limit, "the post stack must stay usable, took {ms} ms (limit {limit} ms)");
    }

}

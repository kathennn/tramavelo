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
        let mut small = vec![0f32; lw * lh * 3];
        let mut blur_weight = vec![0f32; lw * lh];
        for y in 0..h {
            let ly = y / scale;
            for x in 0..w {
                let lx = x / scale;
                let i = (y * w + x) * 3;
                let j = (ly * lw + lx) * 3;
                for c in 0..3 {
                    small[j + c] += f32::from(rgb[i + c]);
                }
                let coc = self.coc(depth[y * w + x]).abs() / self.max_radius;
                let cell = ly * lw + lx;
                if coc > blur_weight[cell] {
                    blur_weight[cell] = coc;
                }
            }
        }
        let area = (scale * scale) as f32;
        for v in small.iter_mut() {
            *v /= area;
        }
        let radius = (self.max_radius / scale as f32).round().max(1.) as usize;
        let blurred = box_blur_rgb(&small, lw, lh, radius);
        // Composite: a sharp pixel keeps the original, a fully defocused one
        // takes the blurred copy.
        for y in 0..h {
            let ly = y / scale;
            for x in 0..w {
                let lx = x / scale;
                let weight = blur_weight[ly * lw + lx].clamp(0., 1.);
                if weight <= 0.01 {
                    continue;
                }
                let i = (y * w + x) * 3;
                let j = (ly * lw + lx) * 3;
                for c in 0..3 {
                    let a = f32::from(rgb[i + c]);
                    rgb[i + c] = (a + (blurred[j + c] - a) * weight)
                        .clamp(0., 255.)
                        .round() as u8;
                }
            }
        }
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
        // The boundary between the two depths must bleed.
        let edge = (h / 2 * w + w / 2) * 3;
        assert_ne!(rgb[edge], original[edge], "the depth edge is blurred");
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
        assert!(ms < 400., "depth of field must stay usable, took {ms} ms");
    }
}

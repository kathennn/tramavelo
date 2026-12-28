//! Keyframed 2D camera and deterministic shake.
use super::{bounded, valid, Camera, CameraKey, MotionResult, Shake};
use crate::presets::Ease;
use tiny_skia as sk;

#[derive(Clone, Copy)]
pub(super) struct CamPose {
    pub x: f32,
    pub y: f32,
    pub zoom: f32,
    pub rotate_deg: f32,
}

impl Default for CamPose {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 0.,
            zoom: 1.,
            rotate_deg: 0.,
        }
    }
}

impl CamPose {
    fn mix(self, b: Self, t: f32) -> Self {
        let m = |a: f32, b: f32| a + (b - a) * t;
        Self {
            x: m(self.x, b.x),
            y: m(self.y, b.y),
            zoom: m(self.zoom, b.zoom),
            rotate_deg: m(self.rotate_deg, b.rotate_deg),
        }
    }
}

pub(super) struct CameraTrack {
    keys: Vec<(u32, CamPose, Ease)>,
    pivot: [f32; 2],
    shake: Option<ShakeSpec>,
}

pub(super) struct ShakeSpec {
    seed: u32,
    amplitude: f32,
    frequency: f32,
    decay_ms: u32,
    at_ms: u32,
    rotate_deg: f32,
}

pub(super) fn hash_unit(seed: u32, step: i64) -> f32 {
    let mut x = (step as u64)
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(u64::from(seed).wrapping_mul(0xD1B5_4A32_D192_ED03));
    x ^= x >> 33;
    x = x.wrapping_mul(0xFF51_AFD7_ED55_8CCD);
    x ^= x >> 29;
    ((x >> 11) as f32 / (1u64 << 53) as f32) * 2. - 1.
}

fn smooth_noise(seed: u32, x: f64) -> f32 {
    let i = x.floor();
    let f = (x - i) as f32;
    let a = hash_unit(seed, i as i64);
    let b = hash_unit(seed, i as i64 + 1);
    let s = f * f * (3. - 2. * f);
    a + (b - a) * s
}

impl ShakeSpec {
    fn at(&self, t: f64) -> (f32, f32, f32) {
        let phase = t / 1000. * f64::from(self.frequency);
        let envelope = if self.decay_ms == 0 {
            1.
        } else {
            let since = (t - f64::from(self.at_ms)).max(0.);
            (-since / f64::from(self.decay_ms)).exp() as f32
        };
        (
            smooth_noise(self.seed, phase) * self.amplitude * envelope,
            smooth_noise(self.seed ^ 0x9E37_79B9, phase) * self.amplitude * envelope,
            smooth_noise(self.seed ^ 0x85EB_CA6B, phase) * self.rotate_deg * envelope,
        )
    }
}

impl CameraTrack {
    fn at(&self, t: f64) -> CamPose {
        let i = self.keys.partition_point(|k| f64::from(k.0) <= t);
        let (at, a) = if i == 0 {
            (self.keys[0].0, self.keys[0].1)
        } else {
            (self.keys[i - 1].0, self.keys[i - 1].1)
        };
        self.keys.get(i).map_or(a, |b| {
            let span = f64::from(b.0 - at);
            let f = if span <= 0. {
                1.
            } else {
                ((t - f64::from(at)) / span).clamp(0., 1.) as f32
            };
            a.mix(b.1, b.2.sample(f))
        })
    }

    /// The transform this camera applies to a layer with the given parallax.
    pub(super) fn transform(&self, t: f64, parallax: f32) -> sk::Transform {
        let pose = self.at(t);
        let mut dx = pose.x * parallax;
        let mut dy = pose.y * parallax;
        let mut rotate = pose.rotate_deg * parallax;
        if let Some(shake) = &self.shake {
            let (sx, sy, sr) = shake.at(t);
            dx += sx * parallax;
            dy += sy * parallax;
            rotate += sr * parallax;
        }
        let scale = 1. + (pose.zoom - 1.) * parallax;
        sk::Transform::from_translate(self.pivot[0] + dx, self.pivot[1] + dy)
            .pre_concat(sk::Transform::from_rotate(rotate))
            .pre_concat(sk::Transform::from_scale(scale, scale))
            .pre_concat(sk::Transform::from_translate(-self.pivot[0], -self.pivot[1]))
    }
}

pub(super) fn build(camera: Camera, centre: [f32; 2]) -> MotionResult<CameraTrack> {
    valid(
        camera.keys.len() <= 512,
        "the camera supports at most 512 keys",
    )?;
    let pivot = camera.pivot.unwrap_or(centre);
    valid(bounded(&pivot), "invalid camera pivot")?;
    let mut keys = Vec::with_capacity(camera.keys.len().max(1));
    if camera.keys.is_empty() {
        keys.push((0, CamPose::default(), Ease::Linear));
    }
    let mut previous = None;
    for CameraKey {
        at_ms,
        x,
        y,
        zoom,
        rotate_deg,
        ease,
    } in camera.keys
    {
        valid(
            previous.is_none_or(|p| p < at_ms),
            "camera keys must be sorted and unique",
        )?;
        valid(
            bounded(&[x, y, rotate_deg]) && zoom.is_finite() && (0.05..=50.).contains(&zoom),
            "camera keys need bounded x/y/rotation and zoom 0.05..=50",
        )?;
        previous = Some(at_ms);
        keys.push((
            at_ms,
            CamPose {
                x,
                y,
                zoom,
                rotate_deg,
            },
            ease,
        ));
    }
    let shake = camera
        .shake
        .map(|s: Shake| {
            valid(
                s.amplitude.is_finite()
                    && (0. ..=2000.).contains(&s.amplitude)
                    && s.frequency.is_finite()
                    && (0.1..=60.).contains(&s.frequency)
                    && s.decay_ms <= 60_000
                    && s.rotate_deg.is_finite()
                    && s.rotate_deg.abs() <= 90.,
                "shake needs amplitude 0..=2000 px, frequency 0.1..=60 Hz, decay up to 60000 ms and rotation up to 90 deg",
            )?;
            Ok::<_, Box<dyn std::error::Error + Send + Sync>>(ShakeSpec {
                seed: s.seed,
                amplitude: s.amplitude,
                frequency: s.frequency,
                decay_ms: s.decay_ms,
                at_ms: s.at_ms.unwrap_or(0),
                rotate_deg: s.rotate_deg,
            })
        })
        .transpose()?;
    Ok(CameraTrack { keys, pivot, shake })
}

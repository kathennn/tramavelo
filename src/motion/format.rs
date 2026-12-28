use super::captions::CaptionSpec;
pub(super) use crate::presets::Ease;
use crate::presets::LayerPreset;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scene {
    pub schema: u32,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub frames: usize,
    pub background: Color,
    #[serde(default)]
    pub fonts: BTreeMap<String, String>,
    #[serde(default)]
    pub effect_presets: BTreeMap<String, Vec<EffectSpec>>,
    #[serde(default)]
    pub camera: Option<Camera>,
    pub layers: Vec<Layer>,
    pub sampled_vectors: Option<String>,
}

/// A keyframed 2D camera. Layers follow it unless they opt out with
/// `"camera": false` or scale its effect with `"parallax"`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Camera {
    #[serde(default)]
    pub keys: Vec<CameraKey>,
    pub shake: Option<Shake>,
    /// Point the zoom and rotation happen around. Defaults to the canvas centre.
    pub pivot: Option<[f32; 2]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct CameraKey {
    pub at_ms: u32,
    #[serde(default)]
    pub x: f32,
    #[serde(default)]
    pub y: f32,
    #[serde(default = "one")]
    pub zoom: f32,
    #[serde(default)]
    pub rotate_deg: f32,
    #[serde(default)]
    pub ease: Ease,
}

/// Deterministic camera shake: seeded noise, optional decay after `at_ms`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Shake {
    pub seed: u32,
    #[serde(default = "shake_amplitude")]
    pub amplitude: f32,
    #[serde(default = "shake_frequency")]
    pub frequency: f32,
    #[serde(default)]
    pub decay_ms: u32,
    pub at_ms: Option<u32>,
    #[serde(default)]
    pub rotate_deg: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Layer {
    #[serde(default)]
    pub start_ms: u32,
    pub end_ms: Option<u32>,
    #[serde(default)]
    pub transform: Pose,
    #[serde(default)]
    pub keys: Vec<Key>,
    /// Keys that omit a field keep the previous value instead of resetting it.
    #[serde(default)]
    pub keys_inherit: bool,
    #[serde(default)]
    pub presets: Vec<LayerPreset>,
    #[serde(default)]
    pub effects: Vec<EffectUse>,
    /// Anchor this layer to a glTF node, in that node's local coordinates.
    #[serde(default)]
    pub anchor: Option<AnchorSpec>,
    /// Set to false for captions and HUD layers that must not follow the camera.
    #[serde(default = "yes")]
    pub camera: bool,
    /// How much of the camera move this layer follows. 1 follows it, 0 is fixed.
    #[serde(default = "one")]
    pub parallax: f32,
    pub content: Content,
}

fn yes() -> bool {
    true
}
fn one() -> f32 {
    1.
}
fn shake_amplitude() -> f32 {
    18.
}
fn shake_frequency() -> f32 {
    6.
}

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub(super) struct Pose {
    pub x: f32,
    pub y: f32,
    pub scale_x: f32,
    pub scale_y: f32,
    pub rotate_deg: f32,
    pub opacity: f32,
}
impl Default for Pose {
    fn default() -> Self {
        Self {
            x: 0.,
            y: 0.,
            scale_x: 1.,
            scale_y: 1.,
            rotate_deg: 0.,
            opacity: 1.,
        }
    }
}

/// A keyframe that only has to name the fields it animates.
#[derive(Clone, Copy, Default, Deserialize, Serialize, PartialEq)]
#[serde(default, deny_unknown_fields)]
pub(super) struct PartialPose {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale_x: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale_y: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rotate_deg: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opacity: Option<f32>,
}
impl From<Pose> for PartialPose {
    fn from(p: Pose) -> Self {
        Self {
            x: Some(p.x),
            y: Some(p.y),
            scale_x: Some(p.scale_x),
            scale_y: Some(p.scale_y),
            rotate_deg: Some(p.rotate_deg),
            opacity: Some(p.opacity),
        }
    }
}
impl PartialPose {
    /// Absolute keys reset omitted fields, as they always have.
    pub(super) fn absolute(self) -> Pose {
        Pose {
            x: self.x.unwrap_or(0.),
            y: self.y.unwrap_or(0.),
            scale_x: self.scale_x.unwrap_or(1.),
            scale_y: self.scale_y.unwrap_or(1.),
            rotate_deg: self.rotate_deg.unwrap_or(0.),
            opacity: self.opacity.unwrap_or(1.),
        }
    }
    /// Inheriting keys keep whatever the previous pose had.
    pub(super) fn inherit(self, previous: Pose) -> Pose {
        Pose {
            x: self.x.unwrap_or(previous.x),
            y: self.y.unwrap_or(previous.y),
            scale_x: self.scale_x.unwrap_or(previous.scale_x),
            scale_y: self.scale_y.unwrap_or(previous.scale_y),
            rotate_deg: self.rotate_deg.unwrap_or(previous.rotate_deg),
            opacity: self.opacity.unwrap_or(previous.opacity),
        }
    }
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    pub at_ms: u32,
    #[serde(default)]
    pub transform: PartialPose,
    #[serde(default)]
    pub ease: Ease,
}

pub(super) type Color = [u8; 4];

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Fill {
    Solid {
        color: Color,
    },
    Linear {
        from: [f32; 2],
        to: [f32; 2],
        stops: Vec<Stop>,
    },
    Radial {
        center: [f32; 2],
        radius: f32,
        stops: Vec<Stop>,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Stop {
    pub at: f32,
    pub color: Color,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Shape {
    Rect {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        #[serde(default)]
        radius: f32,
    },
    Ellipse {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
    },
    Path {
        /// The path itself, when it does not morph.
        #[serde(default)]
        ops: Vec<Op>,
        /// Keyframed paths to morph through. Every key needs the same
        /// operations in the same order; the coordinates interpolate.
        #[serde(default)]
        morph: Option<Vec<MorphKey>>,
        /// Draw only part of the path, by arc-length fraction. Keyframable.
        trim: Option<Trim>,
    },
}

/// What a group clips its children to: a rectangle, as before, or any shape
/// with an optional feathered edge.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Clip {
    Rect([f32; 4]),
    Shape {
        shape: Shape,
        #[serde(default)]
        feather: f32,
    },
}

/// A trim range: `from`/`to` are fractions of the path length, 0..=1.
#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum Trim {
    Fixed(TrimRange),
    Keys(Vec<TrimKey>),
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TrimRange {
    pub from: f32,
    pub to: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TrimKey {
    pub at_ms: u32,
    pub from: f32,
    pub to: f32,
}

#[derive(Clone, Copy, Debug, Deserialize)]
#[serde(tag = "op", content = "p", rename_all = "snake_case")]
pub(super) enum Op {
    Move([f32; 2]),
    Line([f32; 2]),
    Quad([f32; 4]),
    Cubic([f32; 6]),
    Close,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct MorphKey {
    pub at_ms: u32,
    pub ops: Vec<Op>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Stroke {
    pub color: Color,
    pub width: f32,
    pub dash: Option<Vec<f32>>,
    /// Starting offset into the dash pattern. A number, or `{at_ms, value}` keys
    /// to march the dashes.
    pub dash_offset: Option<DashOffset>,
}

#[derive(Deserialize)]
#[serde(untagged)]
pub(super) enum DashOffset {
    Fixed(f32),
    Keys(Vec<DashKey>),
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct DashKey {
    pub at_ms: u32,
    pub value: f32,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Content {
    Group {
        layers: Vec<Layer>,
        clip: Option<Clip>,
        #[serde(default)]
        isolated: bool,
        effects: Option<Effects>,
    },
    Shape {
        shape: Shape,
        fill: Option<Fill>,
        stroke: Option<Stroke>,
    },
    Image {
        file: String,
    },
    /// Static SVG artwork, converted to native paths at load. Local files only,
    /// resolved inside the scene folder like every other asset.
    Svg {
        file: String,
        /// `[x, y, w, h]` to scale the artwork into, keeping its aspect ratio.
        fit: Option<[f32; 4]>,
    },
    Text {
        text: String,
        style: TextStyle,
    },
    /// A number that animates from `from` to `to`, formatted for a locale.
    Counter {
        style: TextStyle,
        #[serde(default)]
        from: f64,
        to: f64,
        #[serde(default)]
        from_ms: u32,
        to_ms: u32,
        #[serde(default)]
        decimals: u8,
        #[serde(default)]
        group: Grouping,
        #[serde(default)]
        prefix: String,
        #[serde(default)]
        suffix: String,
        /// Optional wrapper around the value, for example `"{{value}} juguetes"`.
        template: Option<String>,
        #[serde(default)]
        ease: Ease,
    },
    Captions(CaptionSpec),
    /// Draw one authored group many times: an explicit list or a seeded scatter.
    Instance {
        of: Box<Content>,
        #[serde(default)]
        transforms: Vec<PartialPose>,
        scatter: Option<Scatter>,
    },
    /// A deterministic burst: seeded particles with velocity, gravity and drag.
    Particles {
        of: Box<Content>,
        seed: u32,
        count: u32,
        #[serde(default)]
        start_ms: u32,
        #[serde(default = "gravity")]
        gravity: f32,
        #[serde(default)]
        drag: f32,
        #[serde(default = "lifetime")]
        lifetime_ms: u32,
        #[serde(default)]
        velocity: Option<[[f32; 2]; 2]>,
        #[serde(default)]
        scale: Option<[f32; 2]>,
        #[serde(default)]
        spin: Option<[f32; 2]>,
        #[serde(default)]
        origin: Option<[f32; 2]>,
    },
    Progress {
        width: f32,
        height: f32,
        #[serde(default)]
        radius: f32,
        track: Color,
        bar: Color,
        from_ms: u32,
        to_ms: u32,
    },
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Scatter {
    pub seed: u32,
    /// x, y, width, height of the area instances are scattered in.
    pub area: [f32; 4],
    pub count: u32,
    pub scale: Option<[f32; 2]>,
    pub rotate: Option<[f32; 2]>,
    pub opacity: Option<[f32; 2]>,
}

fn gravity() -> f32 {
    900.
}
fn lifetime() -> u32 {
    1200
}

/// Layer effects applied to a group after it is composited.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Effects {
    /// Gaussian-ish blur radius in pixels.
    #[serde(default)]
    pub blur: f32,
    pub shadow: Option<ShadowFx>,
    pub glow: Option<GlowFx>,
    #[serde(default)]
    pub blend: Blend,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct ShadowFx {
    pub color: Color,
    #[serde(default)]
    pub dx: f32,
    #[serde(default)]
    pub dy: f32,
    #[serde(default)]
    pub blur: f32,
    #[serde(default = "one")]
    pub opacity: f32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct GlowFx {
    pub color: Color,
    #[serde(default)]
    pub blur: f32,
    #[serde(default = "one")]
    pub opacity: f32,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Blend {
    #[default]
    Over,
    Multiply,
    Screen,
    Overlay,
    Darken,
    Lighten,
    Add,
}

/// Thousands separator and decimal mark for counters.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Grouping {
    #[default]
    None,
    /// Spanish: `28.800,5`
    Es,
    /// English: `28,800.5`
    En,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TextStyle {
    #[serde(default = "default_font")]
    pub font: String,
    pub size: u16,
    pub color: Color,
    #[serde(default)]
    pub align: Align,
    pub max_width: Option<f32>,
    pub line_height: Option<f32>,
    /// Outline drawn behind the fill: `{color, width}` in pixels at the authored size.
    pub stroke: Option<Outline>,
    /// Soft shadow drawn behind the glyph: `{color, dx, dy, blur}`.
    pub shadow: Option<Shadow>,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Outline {
    pub color: Color,
    pub width: f32,
}

#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Shadow {
    pub color: Color,
    #[serde(default)]
    pub dx: f32,
    #[serde(default)]
    pub dy: f32,
    #[serde(default)]
    pub blur: f32,
}

fn default_font() -> String {
    "default".to_owned()
}

#[derive(Clone, Copy, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Align {
    #[default]
    Left,
    Center,
    Right,
}

/// One entry of a layer's ordered effect stack: either an inline effect or the
/// name of an `effect_presets` entry.
#[derive(Clone, Deserialize)]
#[serde(untagged)]
pub(super) enum EffectUse {
    Preset(String),
    Inline(EffectSpec),
}

#[derive(Clone, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum EffectSpec {
    Blur {
        radius: f32,
        #[serde(default = "one")]
        strength: f32,
        #[serde(default)]
        keys: Vec<EffectKey>,
    },
    Shadow {
        radius: f32,
        offset: [f32; 2],
        color: Color,
        #[serde(default = "one")]
        strength: f32,
        #[serde(default)]
        keys: Vec<EffectKey>,
    },
    Glow {
        radius: f32,
        color: Color,
        #[serde(default = "one")]
        strength: f32,
        #[serde(default)]
        keys: Vec<EffectKey>,
    },
    Outline {
        width: f32,
        color: Color,
        #[serde(default = "one")]
        strength: f32,
        #[serde(default)]
        keys: Vec<EffectKey>,
    },
    MotionBlur {
        vector: [f32; 2],
        #[serde(default = "default_motion_blur_samples")]
        samples: u8,
        #[serde(default = "one")]
        strength: f32,
        #[serde(default)]
        keys: Vec<EffectKey>,
    },
}

/// A point on a named glTF node that a motion layer follows.
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct AnchorSpec {
    pub node: String,
    pub position: [f32; 3],
    /// Whether 3D geometry in front of the anchor hides the layer.
    #[serde(default = "depth_test_default")]
    pub depth_test: bool,
}

fn depth_test_default() -> bool {
    true
}

#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct EffectKey {
    pub at_ms: u32,
    pub strength: f32,
    #[serde(default)]
    pub ease: Ease,
}

fn default_motion_blur_samples() -> u8 {
    7
}

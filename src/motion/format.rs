use serde::Deserialize;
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
    pub layers: Vec<Layer>,
    pub sampled_vectors: Option<String>,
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
    pub content: Content,
}

#[derive(Clone, Copy, Deserialize)]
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

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    pub at_ms: u32,
    pub transform: Pose,
    #[serde(default)]
    pub ease: Ease,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Ease {
    #[default]
    Linear,
    Hold,
    Smooth,
    In,
    Out,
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
        ops: Vec<Op>,
    },
}

#[derive(Deserialize)]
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
pub(super) struct Stroke {
    pub color: Color,
    pub width: f32,
    pub dash: Option<Vec<f32>>,
}

#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Content {
    Group {
        layers: Vec<Layer>,
        clip: Option<[f32; 4]>,
        #[serde(default)]
        isolated: bool,
    },
    Shape {
        shape: Shape,
        fill: Option<Fill>,
        stroke: Option<Stroke>,
    },
    Image {
        file: String,
    },
    Text {
        text: String,
        style: TextStyle,
    },
    Captions {
        style: TextStyle,
        active: Color,
        highlight: Color,
        #[serde(default = "pad")]
        pad: f32,
        cues: Vec<Cue>,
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
fn pad() -> f32 {
    4.
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct TextStyle {
    pub font: String,
    pub size: u16,
    pub color: Color,
    #[serde(default)]
    pub align: Align,
    pub max_width: Option<f32>,
    pub line_height: Option<f32>,
}

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum Align {
    #[default]
    Left,
    Center,
    Right,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Cue {
    pub start_ms: u32,
    pub end_ms: u32,
    pub words: Vec<Word>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Word {
    pub text: String,
    pub start_ms: u32,
    pub end_ms: u32,
}

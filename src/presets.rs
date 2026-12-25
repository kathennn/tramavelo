//! Experimental schema-1 named motion and composited clip transitions.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Ease {
    #[default]
    Linear,
    Hold,
    Smooth,
    In,
    Out,
}
impl Ease {
    pub fn sample(self, t: f32) -> f32 {
        let t = t.clamp(0., 1.);
        match self {
            Self::Linear => t,
            Self::Hold => {
                if t >= 1. {
                    1.
                } else {
                    0.
                }
            }
            Self::Smooth => t * t * (3. - 2. * t),
            Self::In => t * t,
            Self::Out => 1. - (1. - t) * (1. - t),
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Direction {
    Left,
    Right,
    Up,
    Down,
}
impl Direction {
    pub fn vector(self) -> [f32; 2] {
        match self {
            Self::Left => [-1., 0.],
            Self::Right => [1., 0.],
            Self::Up => [0., -1.],
            Self::Down => [0., 1.],
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerMove {
    FadeIn,
    FadeOut,
    SlideIn,
    SlideOut,
    Pan,
    ZoomIn,
    ZoomOut,
    ParallaxReveal,
    ObjectPunchIn,
    CardIn,
    WinnerEmphasis,
}
impl LayerMove {
    pub(crate) fn uses_direction(self) -> bool {
        matches!(
            self,
            Self::SlideIn | Self::SlideOut | Self::Pan | Self::ParallaxReveal | Self::CardIn
        )
    }
    pub(crate) fn uses_scale(self) -> bool {
        matches!(
            self,
            Self::ZoomIn | Self::ZoomOut | Self::ObjectPunchIn | Self::WinnerEmphasis
        )
    }
}
#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct LayerPreset {
    pub schema: u32,
    pub name: LayerMove,
    #[serde(default)]
    pub offset_ms: u32,
    pub duration_ms: u32,
    pub easing: Option<Ease>,
    pub direction: Option<Direction>,
    pub distance_px: Option<f32>,
    pub scale: Option<f32>,
    #[serde(default)]
    pub reduced_motion: bool,
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TransitionName {
    Dissolve,
    Slide,
    DipToBlack,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Transition {
    pub schema: u32,
    pub name: TransitionName,
    pub frames: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub easing: Option<Ease>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub reduced_motion: bool,
}
fn is_false(v: &bool) -> bool {
    !v
}
impl Transition {
    pub fn validate(&self) -> Result<(), &'static str> {
        if self.schema != 1 {
            return Err("unsupported transition preset schema; expected 1");
        }
        if !(2..=600).contains(&self.frames) {
            return Err("transition preset requires 2..=600 frames");
        }
        if self.direction.is_some() && !matches!(self.name, TransitionName::Slide) {
            return Err("only the slide transition accepts a direction");
        }
        Ok(())
    }
    pub fn phase(&self, index: usize) -> f32 {
        self.easing
            .unwrap_or(Ease::Linear)
            .sample(index as f32 / (self.frames - 1) as f32)
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ShotName {
    Pan,
    ZoomIn,
    ZoomOut,
    ObjectPunchIn,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ShotPreset {
    pub schema: u32,
    pub name: ShotName,
    pub frames: usize,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub offset: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub easing: Option<Ease>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub direction: Option<Direction>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub distance_px: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scale: Option<f32>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub reduced_motion: bool,
}
fn is_zero(n: &usize) -> bool {
    *n == 0
}
impl ShotPreset {
    pub fn validate(&self, count: usize) -> Result<(), &'static str> {
        if self.schema != 1 {
            return Err("unsupported shot preset schema; expected 1");
        }
        if !(2..=600).contains(&self.frames)
            || self
                .offset
                .checked_add(self.frames)
                .is_none_or(|end| end > count)
        {
            return Err("shot preset requires 2..=600 frames and must stay inside its clip");
        }
        let pan = matches!(self.name, ShotName::Pan);
        if pan && self.scale.is_some()
            || !pan && (self.direction.is_some() || self.distance_px.is_some())
        {
            return Err(
                "shot pan accepts direction and distance; shot zoom and punch-in accept scale",
            );
        }
        if self
            .distance_px
            .is_some_and(|n| !(0. ..=3840.).contains(&n))
            || self.scale.is_some_and(|n| !(1. ..=4.).contains(&n))
        {
            return Err("shot preset distance must be 0..3840 px and scale 1..4");
        }
        if matches!(self.name, ShotName::ObjectPunchIn) && self.frames < 3 {
            return Err("shot punch-in needs at least three frames for its peak");
        }
        Ok(())
    }
    pub fn transform(&self, frame: usize) -> [f32; 3] {
        if self.reduced_motion || frame < self.offset {
            return [0., 0., 1.];
        }
        let local = (frame - self.offset).min(self.frames - 1);
        let t = local as f32 / (self.frames - 1) as f32;
        let ease = self.easing.unwrap_or(Ease::Smooth);
        let step = ease.sample(t);
        let factor = self
            .scale
            .unwrap_or(if matches!(self.name, ShotName::ObjectPunchIn) {
                1.18
            } else {
                1.25
            });
        match self.name {
            ShotName::Pan => {
                let [x, y] = self.direction.unwrap_or(Direction::Left).vector();
                let d = self.distance_px.unwrap_or(32.) * step;
                [x * d, y * d, 1.]
            }
            ShotName::ZoomIn => [0., 0., 1. + (factor - 1.) * step],
            ShotName::ZoomOut => [0., 0., 1. + (factor - 1.) * (1. - step)],
            ShotName::ObjectPunchIn => {
                // A discrete midpoint ensures the peak is visible even with an even frame count.
                let peak = (self.frames - 1) / 2;
                let pulse = if local <= peak {
                    local as f32 / peak as f32
                } else {
                    (self.frames - 1 - local) as f32 / (self.frames - 1 - peak) as f32
                };
                [0., 0., 1. + (factor - 1.) * ease.sample(pulse)]
            }
        }
    }
}

/// Machine-readable names and settings shared by CLI and future project editors.
pub fn catalog() -> Value {
    let layer = [
        LayerMove::FadeIn,
        LayerMove::FadeOut,
        LayerMove::SlideIn,
        LayerMove::SlideOut,
        LayerMove::Pan,
        LayerMove::ZoomIn,
        LayerMove::ZoomOut,
        LayerMove::ParallaxReveal,
        LayerMove::ObjectPunchIn,
        LayerMove::CardIn,
        LayerMove::WinnerEmphasis,
    ];
    let shots = [
        ShotName::Pan,
        ShotName::ZoomIn,
        ShotName::ZoomOut,
        ShotName::ObjectPunchIn,
    ];
    let transitions = [
        TransitionName::Dissolve,
        TransitionName::Slide,
        TransitionName::DipToBlack,
    ];
    json!({"schema":1,"experimental":true,
        "easing":[Ease::Linear,Ease::Hold,Ease::Smooth,Ease::In,Ease::Out],
        "directions":[Direction::Left,Direction::Right,Direction::Up,Direction::Down],
        "motion_layers":layer.map(|name|json!({"name":name,"target":"motion_layer","required":["schema","name","duration_ms"],"optional":["offset_ms","easing","reduced_motion"],"direction_and_distance":name.uses_direction(),"scale":name.uses_scale()})),
        "timeline_shots":shots.map(|name|json!({"name":name,"target":"timeline_clip_picture","required":["schema","name","frames"],"optional":["offset","easing","reduced_motion"],"direction_and_distance":matches!(name,ShotName::Pan),"scale":!matches!(name,ShotName::Pan)})),
        "transitions":transitions.map(|name|json!({"name":name,"target":"incoming_timeline_clip","required":["schema","name","frames"],"optional":["easing","reduced_motion"],"direction":matches!(name,TransitionName::Slide)}))})
}

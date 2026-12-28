use super::{
    format::{Key, Pose},
    valid, MotionResult,
};
use crate::presets::{Direction, Ease, LayerMove, LayerPreset};
use serde_json::Value;

pub(super) fn keys(
    start: u32,
    end: u32,
    base: Pose,
    presets: &[LayerPreset],
) -> MotionResult<Vec<Key>> {
    valid(
        presets.len() <= 16,
        "a motion layer supports at most 16 named presets",
    )?;
    let mut output: Vec<Key> = Vec::new();
    let mut previous = None;
    for p in presets {
        valid(p.schema == 1, "unsupported layer preset schema; expected 1")?;
        valid(
            p.duration_ms >= 2 && p.duration_ms <= 120_000,
            "layer preset duration must be 2..=120000 ms",
        )?;
        valid(
            p.direction.is_none() && p.distance_px.is_none() || p.name.uses_direction(),
            "this layer preset does not accept direction or distance",
        )?;
        valid(
            p.scale.is_none() || p.name.uses_scale(),
            "this layer preset does not accept scale",
        )?;
        let distance = p.distance_px.unwrap_or(match p.name {
            LayerMove::ParallaxReveal => 48.,
            LayerMove::CardIn => 30.,
            _ => 64.,
        });
        let scale = p.scale.unwrap_or(match p.name {
            LayerMove::WinnerEmphasis => 1.12,
            LayerMove::ObjectPunchIn => 1.18,
            _ => 1.25,
        });
        valid(
            (0. ..=3840.).contains(&distance) && (1. ..=4.).contains(&scale),
            "preset distance must be 0..3840 px and scale 1..4",
        )?;
        let first = start
            .checked_add(p.offset_ms)
            .ok_or("layer preset offset overflows")?;
        let last = first
            .checked_add(p.duration_ms)
            .ok_or("layer preset duration overflows")?;
        valid(
            last < end && previous.is_none_or(|n| first >= n),
            "layer presets must be ordered, nonoverlapping and finish before the layer end",
        )?;
        previous = Some(last);
        if p.reduced_motion {
            continue;
        }
        let easing = p.easing.unwrap_or(Ease::Smooth);
        let [dx, dy] = p
            .direction
            .unwrap_or(if matches!(p.name, LayerMove::CardIn) {
                Direction::Down
            } else {
                Direction::Left
            })
            .vector()
            .map(|d| d * distance);
        let shift = Pose {
            x: base.x + dx,
            y: base.y + dy,
            ..base
        };
        let scale_up = Pose {
            scale_x: base.scale_x * scale,
            scale_y: base.scale_y * scale,
            ..base
        };
        let hidden = Pose {
            opacity: 0.,
            ..base
        };
        let shifted_hidden = Pose {
            opacity: 0.,
            ..shift
        };
        let (from, to, pulse) = match p.name {
            LayerMove::FadeIn => (hidden, base, None),
            LayerMove::FadeOut => (base, hidden, None),
            LayerMove::SlideIn => (shift, base, None),
            LayerMove::SlideOut => (base, shift, None),
            LayerMove::Pan => (base, shift, None),
            LayerMove::ZoomIn => (base, scale_up, None),
            LayerMove::ZoomOut => (scale_up, base, None),
            LayerMove::ParallaxReveal | LayerMove::CardIn => (shifted_hidden, base, None),
            LayerMove::ObjectPunchIn | LayerMove::WinnerEmphasis => (base, base, Some(scale_up)),
        };
        if let Some(prev) = output.last().filter(|k| k.at_ms == first) {
            valid(prev.transform==from.into(),"adjacent layer presets must agree on their shared pose; leave a gap to allow a step")?;
        } else {
            output.push(Key {
                at_ms: first,
                transform: from.into(),
                ease: Ease::Hold,
            });
        }
        if let Some(pose) = pulse {
            output.push(Key {
                at_ms: first + p.duration_ms / 2,
                transform: pose.into(),
                ease: easing,
            });
        }
        output.push(Key {
            at_ms: last,
            transform: to.into(),
            ease: easing,
        });
    }
    Ok(output)
}

fn expand_layer(v: &mut Value, depth: usize, project_end_ms: u32) -> MotionResult<()> {
    valid(depth <= 16, "motion presets exceed layer nesting limits")?;
    let obj = v.as_object_mut().ok_or("motion layer must be an object")?;
    if let Some(raw) = obj.remove("presets") {
        let presets: Vec<LayerPreset> = serde_json::from_value(raw)?;
        if !presets.is_empty() {
            valid(
                obj.get("keys")
                    .is_none_or(|v| v.as_array().is_some_and(Vec::is_empty)),
                "a layer cannot mix named presets with authored transform keys",
            )?;
            let start: u32 = obj
                .get("start_ms")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?
                .unwrap_or(0);
            let end: u32 = obj
                .get("end_ms")
                .filter(|v| !v.is_null())
                .cloned()
                .map(serde_json::from_value)
                .transpose()?
                .unwrap_or(super::MAX_MS);
            let base: Pose = obj
                .get("transform")
                .cloned()
                .map(serde_json::from_value)
                .transpose()?
                .unwrap_or_default();
            let keys = keys(start, end.min(project_end_ms), base, &presets)?;
            obj.insert("keys".into(), serde_json::to_value(keys)?);
        }
    }
    if let Some(children) = obj
        .get_mut("content")
        .and_then(|v| v.get_mut("layers"))
        .and_then(Value::as_array_mut)
    {
        for child in children {
            expand_layer(child, depth + 1, project_end_ms)?;
        }
    }
    Ok(())
}

/// Expand embedded named presets into native editable transform keys.
/// Validated projects retain all fields, including paths to local assets.
pub fn expand(scene: &mut Value) -> MotionResult<()> {
    let fps = scene
        .get("fps")
        .and_then(Value::as_u64)
        .filter(|v| (1..=120).contains(v))
        .ok_or("invalid motion FPS")?;
    let frames = scene
        .get("frames")
        .and_then(Value::as_u64)
        .filter(|v| (1..=10000).contains(v))
        .ok_or("invalid motion frame count")?;
    let project_end_ms = (frames * 1000).div_ceil(fps) as u32;
    if let Some(layers) = scene.get_mut("layers").and_then(Value::as_array_mut) {
        for layer in layers {
            expand_layer(layer, 0, project_end_ms)?;
        }
    }
    Ok(())
}

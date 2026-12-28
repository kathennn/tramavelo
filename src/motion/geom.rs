//! Flattened arc-length geometry for trimmed and dashed paths.
use super::{bounded, valid, MotionResult};
use tiny_skia as sk;

/// A path flattened to polylines, with the length of each subpath.
pub(super) struct FlatPath {
    subs: Vec<Vec<[f32; 2]>>,
    lengths: Vec<f32>,
    total: f32,
}

fn steps(from: [f32; 2], c1: [f32; 2], c2: [f32; 2], to: [f32; 2]) -> usize {
    let span = (to[0] - from[0]).abs() + (to[1] - from[1]).abs();
    let bend = (c1[0] - from[0]).abs() + (c1[1] - from[1]).abs() + (c2[0] - to[0]).abs() + (c2[1] - to[1]).abs();
    ((span + bend) * 0.5).clamp(4., 96.) as usize
}

fn quad(from: [f32; 2], c: [f32; 2], to: [f32; 2], out: &mut Vec<[f32; 2]>) {
    let n = steps(from, c, c, to);
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let mt = 1. - t;
        out.push([
            mt * mt * from[0] + 2. * mt * t * c[0] + t * t * to[0],
            mt * mt * from[1] + 2. * mt * t * c[1] + t * t * to[1],
        ]);
    }
}

fn cubic(from: [f32; 2], c1: [f32; 2], c2: [f32; 2], to: [f32; 2], out: &mut Vec<[f32; 2]>) {
    let n = steps(from, c1, c2, to);
    for i in 1..=n {
        let t = i as f32 / n as f32;
        let mt = 1. - t;
        out.push([
            mt * mt * mt * from[0]
                + 3. * mt * mt * t * c1[0]
                + 3. * mt * t * t * c2[0]
                + t * t * t * to[0],
            mt * mt * mt * from[1]
                + 3. * mt * mt * t * c1[1]
                + 3. * mt * t * t * c2[1]
                + t * t * t * to[1],
        ]);
    }
}

/// Flatten a tiny-skia path into polylines with cumulative lengths.
pub(super) fn flatten(path: &sk::Path) -> MotionResult<FlatPath> {
    let mut subs: Vec<Vec<[f32; 2]>> = Vec::new();
    let mut current: Vec<[f32; 2]> = Vec::new();
    let mut start = [0f32, 0f32];
    let mut points = 0usize;
    for seg in path.segments() {
        match seg {
            sk::PathSegment::MoveTo(p) => {
                if current.len() > 1 {
                    subs.push(std::mem::take(&mut current));
                } else {
                    current.clear();
                }
                current.push([p.x, p.y]);
                start = [p.x, p.y];
            }
            sk::PathSegment::LineTo(p) => current.push([p.x, p.y]),
            sk::PathSegment::QuadTo(c, p) => {
                let from = *current.last().unwrap_or(&start);
                quad(from, [c.x, c.y], [p.x, p.y], &mut current);
            }
            sk::PathSegment::CubicTo(c1, c2, p) => {
                let from = *current.last().unwrap_or(&start);
                cubic(
                    from,
                    [c1.x, c1.y],
                    [c2.x, c2.y],
                    [p.x, p.y],
                    &mut current,
                );
            }
            sk::PathSegment::Close => {
                current.push(start);
                if current.len() > 1 {
                    subs.push(std::mem::take(&mut current));
                }
            }
        }
        points += current.len();
        valid(points <= 500_000, "trimmed path has too many points")?;
    }
    if current.len() > 1 {
        subs.push(current);
    }
    valid(!subs.is_empty(), "trim needs a path with length")?;
    let mut lengths = Vec::with_capacity(subs.len());
    let mut total = 0f32;
    for sub in &subs {
        let mut len = 0f32;
        for w in sub.windows(2) {
            len += ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
        }
        lengths.push(len);
        total += len;
    }
    valid(total > 0., "trim needs a path with length")?;
    Ok(FlatPath {
        subs,
        lengths,
        total,
    })
}

/// Build the sub-path between two arc-length fractions (0..=1).
pub(super) fn trim(flat: &FlatPath, from: f32, to: f32) -> sk::Path {
    let from = from.clamp(0., 1.) * flat.total;
    let to = to.clamp(0., 1.) * flat.total;
    let mut builder = sk::PathBuilder::new();
    let mut walked = 0f32;
    let mut started = false;
    for (sub, len) in flat.subs.iter().zip(&flat.lengths) {
        let sub_start = walked;
        let sub_end = walked + len;
        walked = sub_end;
        if sub_end < from || *len <= 0. {
            continue;
        }
        if sub_start > to {
            break;
        }
        let local_from = (from - sub_start).max(0.);
        let local_to = (to - sub_start).min(*len);
        let mut travelled = 0f32;
        let mut open = false;
        for w in sub.windows(2) {
            let seg = ((w[1][0] - w[0][0]).powi(2) + (w[1][1] - w[0][1]).powi(2)).sqrt();
            let seg_end = travelled + seg;
            if seg_end <= local_from {
                travelled = seg_end;
                continue;
            }
            if travelled >= local_to {
                break;
            }
            let t0 = ((local_from - travelled) / seg).clamp(0., 1.);
            let t1 = ((local_to - travelled) / seg).clamp(0., 1.);
            let point = |t: f32| {
                [
                    w[0][0] + (w[1][0] - w[0][0]) * t,
                    w[0][1] + (w[1][1] - w[0][1]) * t,
                ]
            };
            let a = point(t0);
            if !open {
                builder.move_to(a[0], a[1]);
                open = true;
            }
            let b = point(t1);
            builder.line_to(b[0], b[1]);
            travelled = seg_end;
        }
        started |= open;
    }
    let _ = started;
    builder
        .finish()
        .unwrap_or_else(|| sk::PathBuilder::new().finish().expect("empty path"))
}

pub(super) fn check_range(from: f32, to: f32) -> MotionResult<()> {
    valid(
        bounded(&[from, to]) && (0. ..=1.).contains(&from) && (0. ..=1.).contains(&to) && from < to,
        "trim needs 0 <= from < to <= 1",
    )
}

//! Per-coverage-sample alpha composition, separate from opaque depth writes.
use super::*;

// Bound scratch memory per active tile. Exceeding this budget returns an error;
// no fragments are silently dropped or composited in an approximate order.
const MAX_FRAGMENTS: usize = 262_144;

pub(super) struct Fragment {
    pub slot: usize,
    hit: Hit,
    alpha: f32,
}

#[inline]
fn edge64(a: Vec3, b: Vec3, x: f64, y: f64) -> f64 {
    // Evaluate shared endpoints in one order even across opposite winding.
    let (a, b, sign) = if (a.x, a.y) <= (b.x, b.y) {
        (a, b, 1.)
    } else {
        (b, a, -1.)
    };
    sign * ((f64::from(b.x) - f64::from(a.x)) * (y - f64::from(a.y))
        - (f64::from(b.y) - f64::from(a.y)) * (x - f64::from(a.x)))
}

#[inline]
fn top_left(a: Vec3, b: Vec3) -> bool {
    // Screen Y points down. Every shared edge belongs to exactly one triangle.
    b.y < a.y || (b.y == a.y && b.x > a.x)
}

pub(super) fn fragments<const N: usize>(
    view: &View,
    tris: &[Tri],
    tile: usize,
    ids: &[usize],
    opaque: &[Hit],
    asset: &Asset,
) -> Result<Vec<Fragment>, String> {
    let (x0, y0, w, h) = tile_box(tile, view.w, view.h);
    let jitters = coverage_offsets::<N>();
    let mut fragments = Vec::new();
    for &id in ids {
        let tri = &tris[id];
        let material = &asset.materials[tri.mat];
        if !matches!(material.alpha, Alpha::Blend)
            || (material.base.w <= 0. && material.rim_opacity <= 0.)
        {
            continue;
        }
        let [a, b, c] = tri.pos;
        let area = edge64(a, b, c.x.into(), c.y.into());
        if area == 0. {
            continue;
        }
        let keep = |s: Vec3, t: Vec3| {
            if area > 0. {
                top_left(s, t)
            } else {
                top_left(t, s)
            }
        };
        let include = [keep(b, c), keep(c, a), keep(a, b)];
        let [left, top, right, bottom] = tri.bbox;
        for y in top.max(y0)..bottom.min(y0 + h) {
            for x in left.max(x0)..right.min(x0 + w) {
                let row = ((y - y0) * w + x - x0) * N;
                for (k, j) in jitters.iter().enumerate() {
                    let (px, py) = (x as f64 + f64::from(j.x), y as f64 + f64::from(j.y));
                    let edges = [
                        edge64(b, c, px, py),
                        edge64(c, a, px, py),
                        edge64(a, b, px, py),
                    ];
                    if !(0..3).all(|i| {
                        if edges[i] == 0. {
                            include[i]
                        } else {
                            edges[i].signum() == area.signum()
                        }
                    }) {
                        continue;
                    }
                    let (u, v) = (edges[0] / area, edges[1] / area);
                    let inv = (f64::from(c.z)
                        + u * (f64::from(a.z) - f64::from(c.z))
                        + v * (f64::from(b.z) - f64::from(c.z)))
                        as f32;
                    let slot = row + k;
                    let depth = opaque[slot].inv;
                    if !inv.is_finite()
                        || inv <= 0.
                        || inv <= depth + depth.abs() * 8. * f32::EPSILON
                    {
                        continue;
                    }
                    let (u, v) = (u as f32, v as f32);
                    let at = interpolate(tri, u, v, inv);
                    let mut alpha = material.base.w
                        * at.c.w
                        * material
                            .base_map
                            .map(|s| tex(&asset.images[s.image], s, at.uv, false).w)
                            .unwrap_or(1.);
                    if material.rim_opacity > 0. {
                        // Grazing angles see more of the shell's thickness, so the
                        // rim term is what makes stylized glass read as glass.
                        let n = at.n.normalize_or_zero();
                        let eye = view.world.w_axis.truncate();
                        let v = (eye - at.xyz).normalize_or_zero();
                        let facing = n.dot(v).abs().clamp(0., 1.);
                        alpha = alpha * material.face_opacity
                            + material.rim_opacity * (1. - facing).powf(material.rim_falloff);
                    }
                    let alpha = alpha.clamp(0., 1.);
                    if !alpha.is_finite() || alpha <= 0. {
                        continue;
                    }
                    if fragments.len() == MAX_FRAGMENTS {
                        return Err(format!("BLEND fragment budget exceeded in tile {tile} ({MAX_FRAGMENTS}); simplify overlapping transparent geometry"));
                    }
                    fragments.push(Fragment {
                        slot,
                        hit: Hit {
                            inv,
                            u,
                            v,
                            id: id as u32,
                        },
                        alpha,
                    });
                }
            }
        }
    }
    fragments.sort_unstable_by(|a, b| {
        a.slot
            .cmp(&b.slot)
            .then_with(|| a.hit.inv.total_cmp(&b.hit.inv))
            .then_with(|| a.hit.id.cmp(&b.hit.id))
    });
    Ok(fragments)
}

fn radiance<const FAST: bool>(
    hit: Hit,
    tris: &[Tri],
    asset: &Asset,
    lights: &Lit,
    eye: Vec3,
    exposure: f32,
) -> Vec3 {
    if hit.inv <= 0. {
        return BACKGROUND;
    }
    let t = &tris[hit.id as usize];
    shade::<FAST>(
        asset,
        lights,
        &asset.materials[t.mat],
        interpolate(t, hit.u, hit.v, hit.inv),
        eye,
        exposure,
        t,
        hit.inv,
    )
}

pub(super) fn composite<const N: usize, const FAST: bool>(
    first_slot: usize,
    opaque: &[Hit],
    fragments: &[Fragment],
    interior: Option<Vec3>,
    tris: &[Tri],
    asset: &Asset,
    lights: &Lit,
    eye: Vec3,
    exposure: f32,
) -> Vec3 {
    let shared = interior.or_else(|| {
        if opaque[0].inv <= 0. || !opaque.iter().all(|h| h.inv > 0. && h.id == opaque[0].id) {
            return None;
        }
        let (mut u, mut v, mut inv) = (0., 0., 0.);
        for h in opaque {
            u += h.u;
            v += h.v;
            inv += h.inv;
        }
        let n = 1. / N as f32;
        Some(radiance::<FAST>(
            Hit {
                u: u * n,
                v: v * n,
                inv: inv * n,
                id: opaque[0].id,
            },
            tris,
            asset,
            lights,
            eye,
            exposure,
        ))
    });
    let mut at = 0;
    let mut rgb = Vec3::ZERO;
    for (i, h) in opaque.iter().enumerate() {
        let mut color =
            shared.unwrap_or_else(|| radiance::<FAST>(*h, tris, asset, lights, eye, exposure));
        while let Some(f) = fragments.get(at).filter(|f| f.slot == first_slot + i) {
            let source = radiance::<FAST>(f.hit, tris, asset, lights, eye, exposure);
            color = source * f.alpha + color * (1. - f.alpha);
            at += 1;
        }
        rgb += color;
    }
    rgb * (1. / N as f32)
}

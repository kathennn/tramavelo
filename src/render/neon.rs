//! ARM64 visibility packets. Shading and all shadow paths remain scalar.
use super::*;
use std::arch::aarch64::*;

/// Only called after runtime NEON detection. Lanes follow the scalar sample
/// order; arithmetic is kept in the same order and uses no fused multiply-add.
#[target_feature(enable = "neon")]
pub(super) unsafe fn packet25(
    view: &View,
    tris: &[Tri],
    tile: usize,
    ids: &[usize],
    asset: &Asset,
) -> Vec<Hit> {
    let coords = |horizontal: bool| {
        std::array::from_fn::<_, 7, _>(|p| {
            let a = std::array::from_fn::<_, 4, _>(|lane| {
                let j = OFFSETS25[(4 * p + lane).min(24)];
                if horizontal {
                    j.x
                } else {
                    j.y
                }
            });
            vld1q_f32(a.as_ptr())
        })
    };
    let (jx, jy) = (coords(true), coords(false));
    let (x0, y0, w, h) = tile_box(tile, view.w, view.h);
    let mut hits = vec![Hit::default(); w * h * 25];
    let eps = vdupq_n_f32(-1e-6);
    let one = vdupq_n_f32(1.);
    for &id in ids {
        let tr = &tris[id];
        let [a, b, c] = tr.pos;
        let [x, y, xx, yy] = tr.bbox;
        let material = &asset.materials[tr.mat];
        let (bx, by, cx, cy) = (
            vdupq_n_f32(b.x),
            vdupq_n_f32(b.y),
            vdupq_n_f32(c.x),
            vdupq_n_f32(c.y),
        );
        for y in y.max(y0)..yy.min(y0 + h) {
            let fy = vdupq_n_f32(y as f32);
            let yu = jy.map(|p| vmulq_n_f32(vsubq_f32(vaddq_f32(fy, p), by), c.x - b.x));
            let yv = jy.map(|p| vmulq_n_f32(vsubq_f32(vaddq_f32(fy, p), cy), a.x - c.x));
            for x in x.max(x0)..xx.min(x0 + w) {
                let idx = ((y - y0) * w + x - x0) * 25;
                let fx = vdupq_n_f32(x as f32);
                for p in 0..7 {
                    let px = vaddq_f32(fx, jx[p]);
                    let u = vmulq_n_f32(
                        vsubq_f32(yu[p], vmulq_n_f32(vsubq_f32(px, bx), c.y - b.y)),
                        tr.area,
                    );
                    let v = vmulq_n_f32(
                        vsubq_f32(yv[p], vmulq_n_f32(vsubq_f32(px, cx), a.y - c.y)),
                        tr.area,
                    );
                    let q = vsubq_f32(vsubq_f32(one, u), v);
                    let accept = vandq_u32(
                        vcgeq_f32(q, eps),
                        vandq_u32(vcgeq_f32(u, eps), vcgeq_f32(v, eps)),
                    );
                    if vmaxvq_u32(accept) == 0 {
                        continue;
                    }
                    let inv = vaddq_f32(
                        vaddq_f32(vmulq_n_f32(u, a.z), vmulq_n_f32(v, b.z)),
                        vmulq_n_f32(q, c.z),
                    );
                    let (mut mask, mut us, mut vs, mut zs) = ([0u32; 4], [0.; 4], [0.; 4], [0.; 4]);
                    vst1q_u32(mask.as_mut_ptr(), accept);
                    vst1q_f32(us.as_mut_ptr(), u);
                    vst1q_f32(vs.as_mut_ptr(), v);
                    vst1q_f32(zs.as_mut_ptr(), inv);
                    for k in 0..if p == 6 { 1 } else { 4 } {
                        let h = &mut hits[idx + p * 4 + k];
                        if mask[k] == 0
                            || zs[k].partial_cmp(&h.inv) != Some(std::cmp::Ordering::Greater)
                        {
                            continue;
                        }
                        let (u, v, inv) = (us[k], vs[k], zs[k]);
                        if let Alpha::Mask(cutoff) = material.alpha {
                            let at = interpolate(tr, u, v, inv);
                            let alpha = material.base.w
                                * at.c.w
                                * material
                                    .base_map
                                    .map(|s| tex(&asset.images[s.image], s, at.uv, false).w)
                                    .unwrap_or(1.);
                            if alpha < cutoff {
                                continue;
                            }
                        }
                        *h = Hit {
                            inv,
                            u,
                            v,
                            id: id as u32,
                        };
                    }
                }
            }
        }
    }
    hits
}

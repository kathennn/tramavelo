//! Exact-order 16-lane shading experiment. The scalar path is the reference.
use super::*;
use std::{
    arch::x86_64::*,
    ops::{Add, Div, Mul, Neg, Sub},
};

#[derive(Clone, Copy)]
struct F(__m512);
#[derive(Clone, Copy)]
struct M(__mmask16);
impl M {
    #[inline(always)]
    fn any(self) -> bool {
        self.0 != 0
    }
    #[inline(always)]
    fn and(self, b: Self) -> Self {
        Self(self.0 & b.0)
    }
    #[inline(always)]
    fn or(self, b: Self) -> Self {
        Self(self.0 | b.0)
    }
}

macro_rules! fop {
    ($t:ident,$f:ident,$i:ident) => {
        impl $t for F {
            type Output = Self;
            #[inline(always)]
            fn $f(self, b: Self) -> Self {
                Self(unsafe { $i(self.0, b.0) })
            }
        }
    };
}
fop!(Add, add, _mm512_add_ps);
fop!(Sub, sub, _mm512_sub_ps);
fop!(Mul, mul, _mm512_mul_ps);
fop!(Div, div, _mm512_div_ps);
impl Neg for F {
    type Output = Self;
    #[inline(always)]
    fn neg(self) -> Self {
        Self(unsafe { _mm512_xor_ps(self.0, _mm512_set1_ps(-0.0)) })
    }
}
impl F {
    #[inline(always)]
    fn spl(x: f32) -> Self {
        Self(unsafe { _mm512_set1_ps(x) })
    }
    #[inline(always)]
    fn load(x: [f32; 16]) -> Self {
        Self(unsafe { _mm512_loadu_ps(x.as_ptr()) })
    }
    #[inline(always)]
    fn out(self) -> [f32; 16] {
        let mut a = [0.0; 16];
        unsafe { _mm512_storeu_ps(a.as_mut_ptr(), self.0) };
        a
    }
    #[inline(always)]
    fn select(m: M, a: Self, b: Self) -> Self {
        Self(unsafe { _mm512_mask_blend_ps(m.0, b.0, a.0) })
    }
    #[inline(always)]
    fn gt(self, b: Self) -> M {
        M(unsafe { _mm512_cmp_ps_mask::<_CMP_GT_OQ>(self.0, b.0) })
    }
    #[inline(always)]
    fn ge(self, b: Self) -> M {
        M(unsafe { _mm512_cmp_ps_mask::<_CMP_GE_OQ>(self.0, b.0) })
    }
    #[inline(always)]
    fn lt(self, b: Self) -> M {
        b.gt(self)
    }
    #[inline(always)]
    fn max(self, b: Self) -> Self {
        Self(unsafe { _mm512_max_ps(self.0, b.0) })
    }
    #[inline(always)]
    fn min(self, b: Self) -> Self {
        Self(unsafe { _mm512_min_ps(self.0, b.0) })
    }
    #[inline(always)]
    fn sqrt(self) -> Self {
        Self(unsafe { _mm512_sqrt_ps(self.0) })
    }
    #[inline(always)]
    fn floor(self) -> Self {
        Self(unsafe { _mm512_roundscale_ps::<_MM_FROUND_TO_NEG_INF>(self.0) })
    }
    #[inline(always)]
    fn abs(self) -> Self {
        Self(unsafe { _mm512_andnot_ps(_mm512_set1_ps(-0.0), self.0) })
    }
    #[inline(always)]
    fn recip(self) -> Self {
        Self::spl(1.0) / self
    }
}
#[derive(Clone, Copy)]
struct P(F, F, F);
impl Add for P {
    type Output = Self;
    #[inline(always)]
    fn add(self, b: Self) -> Self {
        Self(self.0 + b.0, self.1 + b.1, self.2 + b.2)
    }
}
impl Sub for P {
    type Output = Self;
    #[inline(always)]
    fn sub(self, b: Self) -> Self {
        Self(self.0 - b.0, self.1 - b.1, self.2 - b.2)
    }
}
impl Mul<F> for P {
    type Output = Self;
    #[inline(always)]
    fn mul(self, b: F) -> Self {
        Self(self.0 * b, self.1 * b, self.2 * b)
    }
}
impl Mul for P {
    type Output = Self;
    #[inline(always)]
    fn mul(self, b: Self) -> Self {
        Self(self.0 * b.0, self.1 * b.1, self.2 * b.2)
    }
}
impl Neg for P {
    type Output = Self;
    #[inline(always)]
    fn neg(self) -> Self {
        Self(-self.0, -self.1, -self.2)
    }
}
impl P {
    #[inline(always)]
    fn spl(a: Vec3) -> Self {
        Self(F::spl(a.x), F::spl(a.y), F::spl(a.z))
    }
    #[inline(always)]
    fn load(a: [Vec3; 16]) -> Self {
        Self(
            F::load(a.map(|x| x.x)),
            F::load(a.map(|x| x.y)),
            F::load(a.map(|x| x.z)),
        )
    }
    #[inline(always)]
    fn out(self) -> [Vec3; 16] {
        let (x, y, z) = (self.0.out(), self.1.out(), self.2.out());
        std::array::from_fn(|i| Vec3::new(x[i], y[i], z[i]))
    }
    #[inline(always)]
    fn dot(self, b: Self) -> F {
        self.0 * b.0 + self.1 * b.1 + self.2 * b.2
    }
    #[inline(always)]
    fn cross(self, b: Self) -> Self {
        Self(
            self.1 * b.2 - b.1 * self.2,
            self.2 * b.0 - b.2 * self.0,
            self.0 * b.1 - b.0 * self.1,
        )
    }
    #[inline(always)]
    fn unit(self) -> Self {
        let r = self.dot(self).sqrt().recip();
        Self::select(
            r.gt(F::spl(0.)).and(r.lt(F::spl(f32::INFINITY))),
            self * r,
            Self::spl(Vec3::ZERO),
        )
    }
    #[inline(always)]
    fn select(m: M, a: Self, b: Self) -> Self {
        Self(
            F::select(m, a.0, b.0),
            F::select(m, a.1, b.1),
            F::select(m, a.2, b.2),
        )
    }
    #[inline(always)]
    fn lerp(self, b: Self, t: F) -> Self {
        self * (F::spl(1.) - t) + b * t
    }
}

#[inline(always)]
fn vis(s: &Shadow, p: P, n: P, active: M) -> F {
    let (one, zero) = (F::spl(1.), F::spl(0.));
    let to = (P::spl(s.view.world.w_axis.truncate()) - p).unit();
    let n = P::select(n.dot(to).lt(zero), -n, n);
    let m = s.view.view;
    let x = P::spl(m.x_axis.truncate());
    let y = P::spl(m.y_axis.truncate());
    let z = P::spl(m.z_axis.truncate());
    let transform = |t: P| z * t.2 + (y * t.1 + x * t.0);
    let q = P::spl(m.w_axis.truncate()) + transform(p + n * F::spl(0.008) + to * F::spl(0.002));
    let inv = F::spl(-1.) / q.2;
    let f = F::spl(s.view.f);
    let xx = F::spl(s.view.w as f32 * 0.5) + q.0 * inv * f;
    let yy = F::spl(s.view.h as f32 * 0.5) - q.1 * inv * f;
    let nv = transform(n);
    let denom = f * nv.dot(q);
    let grad = denom.abs().gt(F::spl(4.));
    // Vec2's scalar division computes each component divided by the scalar.
    let dx = F::select(grad, nv.0 / denom, zero);
    let dy = F::select(grad, -nv.1 / denom, zero);
    let span = (F::spl(s.radius) * (F::spl(0.85) + F::spl(0.15) * -q.2)).min(F::spl(5.7));
    let mut result = zero;
    let bounds = F::spl(s.view.w as f32);
    for (u, v) in [
        (0., 0.),
        (-0.60, -0.27),
        (0.35, -0.71),
        (0.67, 0.40),
        (-0.30, 0.66),
    ] {
        let sx = (xx + F::spl(u) * span).floor();
        let sy = (yy + F::spl(v) * span).floor();
        let inside = sx
            .ge(zero)
            .and(sy.ge(zero))
            .and(sx.lt(bounds))
            .and(sy.lt(bounds))
            .and(active);
        let ox = F::select(inside, sx, zero);
        let oy = F::select(inside, sy, zero);
        let index = unsafe { _mm512_cvttps_epi32((oy * bounds + ox).0) };
        // All lanes are either valid indices or precisely zero.
        let read =
            F(unsafe { _mm512_mask_i32gather_ps::<4>(zero.0, inside.0, index, s.z.as_ptr()) });
        let depth = inv + (dx * (sx + F::spl(0.5) - xx) + dy * (sy + F::spl(0.5) - yy));
        let under = M(((depth + F::spl(0.00052)).ge(read).0 & inside.0) | !inside.0);
        result = result + F::select(under, F::spl(0.2), zero);
    }
    F::select(q.2.ge(F::spl(-s.view.near)), one, result)
}

#[inline(always)]
fn direct(l: P, r: P, v: P, n: P, base: P, metal: F, ndv: F, f0: P, a2: F, k: F, ndl: F) -> P {
    let (zero, one) = (F::spl(0.), F::spl(1.));
    let h = (l + v).unit();
    let ndh = n.dot(h).max(zero);
    let voh = v.dot(h).max(zero);
    let fm = one - voh;
    let ss = fm * fm;
    let f = f0 + (P::spl(Vec3::ONE) - f0) * (ss * ss * fm);
    let d0 = ndh * ndh * (a2 - one) + one;
    let d = a2 / (F::spl(std::f32::consts::PI) * d0 * d0).max(F::spl(1e-6));
    let g = ndv / (ndv * (one - k) + k) * ndl / (ndl * (one - k) + k);
    (base * (P::spl(Vec3::ONE) - f) * (one - metal) * F::spl(1. / std::f32::consts::PI)
        + f * (d * g / (F::spl(4.) * ndl * ndv).max(F::spl(1e-5))))
        * r
        * ndl
}

pub(super) fn eligible(lights: &Lit) -> bool {
    std::arch::is_x86_feature_detected!("avx512f")
        && std::arch::is_x86_feature_detected!("avx512dq")
        && lights.punt.is_empty()
}

/// Caller established AVX-512 and the light subset with `eligible`.
#[target_feature(enable = "avx512f,avx512dq")]
pub(super) unsafe fn shade16(
    samples: &[Hit],
    tris: &[Tri],
    asset: &Asset,
    lit: &Lit,
    eye: Vec3,
    exposure: f32,
) -> [Vec3; 16] {
    let active = F::load(std::array::from_fn(|i| {
        f32::from(samples.get(i).is_some_and(|q| q.inv > 0.))
    }))
    .gt(F::spl(0.));
    let mut xyz = [Vec3::ZERO; 16];
    let mut normal = xyz;
    let mut geom = xyz;
    let mut base = xyz;
    let mut emission = xyz;
    let mut tangent = xyz;
    let mut maps = xyz;
    let mut metal = [0.; 16];
    let mut rough = metal;
    let mut flip = metal;
    let mut scale = metal;
    let mut textured = metal;
    let mut doubles = metal;
    let mut occlusion = [1.; 16];
    for (i, q) in samples.iter().take(16).enumerate() {
        if q.inv <= 0. {
            continue;
        }
        let tr = &tris[q.id as usize];
        let m = &asset.materials[tr.mat];
        let a = interpolate(tr, q.u, q.v, q.inv);
        xyz[i] = a.xyz;
        let channels = material_channels(asset, lit, m, tr.mat, a.uv, a.c, tr, q.inv);
        base[i] = channels.color;
        emission[i] = channels.emission;
        metal[i] = channels.metal;
        rough[i] = channels.rough;
        occlusion[i] = channels.occlusion;
        doubles[i] = f32::from(m.double);
        normal[i] = a.n;
        geom[i] = tr.normal;
        if let Some((s, k)) = m.normal_map {
            tangent[i] = a.t.truncate();
            flip[i] = a.t.w.signum();
            scale[i] = k;
            textured[i] = 1.;
            maps[i] =
                normal_tex::<true>(&asset.images[s.image], s, a.uv, tr, q.inv) * 2. - Vec3::ONE;
        }
    }
    let (xyz, geom, base, emission) = (
        P::load(xyz),
        P::load(geom),
        P::load(base),
        P::load(emission),
    );
    let v = (P::spl(eye) - xyz).unit();
    let bare = P::load(normal).unit();
    let double = F::load(doubles).gt(F::spl(0.));
    let bare = P::select(double.and(bare.dot(v).lt(F::spl(0.))), -bare, bare);
    let geom = P::select(geom.dot(geom).gt(F::spl(0.25)), geom, bare);
    let mask = F::load(textured).gt(F::spl(0.));
    let n = if mask.any() {
        let t = P::load(tangent);
        let t = (t - bare * bare.dot(t)).unit();
        let b = bare.cross(t) * F::load(flip);
        let map = P::load(maps);
        let scale = F::load(scale);
        let shaded = (t * (map.0 * scale) + b * (map.1 * scale) + bare * map.2).unit();
        P::select(mask, shaded, bare)
    } else {
        bare
    };
    let (metal, rough) = (F::load(metal), F::load(rough));
    let (one, zero) = (F::spl(1.), F::spl(0.));
    let mut light = base * P::spl(lit.ambient) * F::load(occlusion) * (one - F::spl(0.5) * metal);
    let ndv = n.dot(v).max(F::spl(0.001));
    let r = rough.max(F::spl(0.09)).min(one);
    let a = r * r;
    let a2 = a * a;
    let k = (rough + one) * (rough + one) * F::spl(0.125);
    let f0 = P::spl(Vec3::splat(0.04)).lerp(base, metal);
    let black = P::spl(Vec3::ZERO);
    for (a, points, shadows) in &lit.areas {
        let axis = P::spl(a.axis);
        let active = active.and(axis.dot(xyz - P::spl(a.center)).gt(zero));
        if !active.any() {
            continue;
        }
        let dirs = points.map(|q| {
            let ray = P::spl(q) - xyz;
            let dist = ray.dot(ray);
            let l = ray * dist.max(F::spl(1e-8)).sqrt().recip();
            let facing = axis.dot(-l).max(zero);
            let ndl = n.dot(l).max(zero);
            let m = active.and(facing.gt(zero)).and(ndl.ge(F::spl(1e-6)));
            (l, dist, facing, ndl, m)
        });
        let union = dirs.iter().fold(M(0), |r, x| r.or(x.4));
        if !union.any() {
            continue;
        }
        let mut shadow_result = [one; 4];
        let assignment = match shadows.len() {
            0 => [0, 0, 0, 0],
            1 => {
                shadow_result[0] = vis(&shadows[0], xyz, geom, union);
                [0, 0, 0, 0]
            }
            2 => {
                let m0 = dirs[0].4.or(dirs[2].4);
                let m1 = dirs[1].4.or(dirs[3].4);
                if m0.any() {
                    shadow_result[0] = vis(&shadows[0], xyz, geom, m0);
                }
                if m1.any() {
                    shadow_result[1] = vis(&shadows[1], xyz, geom, m1);
                }
                [0, 1, 0, 1]
            }
            n => {
                let assignment = [0, 1, 2, 3 % n];
                for (i, s) in shadows.iter().enumerate() {
                    let m = dirs
                        .iter()
                        .enumerate()
                        .filter(|(j, _)| assignment[*j] == i)
                        .fold(M(0), |r, (_, x)| r.or(x.4));
                    if m.any() {
                        shadow_result[i] = vis(s, xyz, geom, m);
                    }
                }
                assignment
            }
        };
        for (i, (l, dist, facing, ndl, m)) in dirs.into_iter().enumerate() {
            if !m.any() {
                continue;
            }
            let visibility = shadow_result[assignment[i]];
            let m = m.and(visibility.gt(zero));
            if !m.any() {
                continue;
            }
            let intensity = F::spl(a.power) * facing * visibility
                / (F::spl(4. * std::f32::consts::PI) * (dist + F::spl(0.18)));
            light = light
                + P::select(
                    m,
                    direct(
                        l,
                        P::spl(a.color) * intensity,
                        v,
                        n,
                        base,
                        metal,
                        ndv,
                        f0,
                        a2,
                        k,
                        ndl,
                    ),
                    black,
                );
        }
    }
    P::select(
        active,
        (light + emission) * F::spl(exposure),
        P::spl(Vec3::new(0.007, 0.012, 0.017)),
    )
    .out()
}

/// Stream work into 16-lane batches without changing each pixel's sum order.
#[target_feature(enable = "avx512f,avx512dq")]
pub(super) unsafe fn shade_tile<const N: usize>(
    hits: &[Hit],
    tris: &[Tri],
    asset: &Asset,
    lit: &Lit,
    eye: Vec3,
    exposure: f32,
) -> Vec<Vec3> {
    let n = hits.len() / N;
    let mut colors = vec![Vec3::ZERO; n];
    let mut interior = [false; TILE * TILE];
    let mut slots = [Hit::default(); 16];
    let mut dst = [0usize; 16];
    let mut used = 0;
    let mut push = |q: Hit, i: usize| {
        slots[used] = q;
        dst[used] = i;
        used += 1;
        if used == 16 {
            let results = unsafe { shade16(&slots, tris, asset, lit, eye, exposure) };
            // tagged interior entry is the whole result, not a term of the AA sum.
            for k in 0..16 {
                let d = dst[k];
                if d >= n {
                    colors[d - n] = results[k];
                } else {
                    colors[d] += results[k];
                }
            }
            used = 0;
        }
    };
    for (i, s) in hits.chunks_exact(N).enumerate() {
        if s[0].inv > 0. && s.iter().all(|r| r.inv > 0. && r.id == s[0].id) {
            let mut acc = Hit {
                id: s[0].id,
                ..Hit::default()
            };
            for x in s {
                acc.u += x.u;
                acc.v += x.v;
                acc.inv += x.inv;
            }
            let inv_n = 1. / N as f32;
            acc.u *= inv_n;
            acc.v *= inv_n;
            acc.inv *= inv_n;
            interior[i] = true;
            push(acc, i + n);
        } else {
            for &q in s {
                push(q, i);
            }
        }
    }
    if used > 0 {
        let results = unsafe { shade16(&slots[..used], tris, asset, lit, eye, exposure) };
        for k in 0..used {
            let d = dst[k];
            if d >= n {
                colors[d - n] = results[k];
            } else {
                colors[d] += results[k];
            }
        }
    }
    for (i, c) in colors.iter_mut().enumerate() {
        if !interior[i] {
            *c *= 1. / N as f32;
        }
    }
    colors
}

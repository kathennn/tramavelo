use glam::Vec3;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Shape {
    Box,
    Sphere(u16),
    Cylinder(u16),
    Cone(u16),
    Lathe(u16),
    Extrude(u16),
    Water(u16),
}
impl Shape {
    /// Geometry cache key: identical primitives share one mesh.
    pub(super) fn key(&self) -> String {
        match self {
            Shape::Box => "box".into(),
            Shape::Sphere(n) => format!("sphere:{n}"),
            Shape::Cylinder(n) => format!("cylinder:{n}"),
            Shape::Cone(n) => format!("cone:{n}"),
            Shape::Lathe(i) => format!("lathe:{i}"),
            Shape::Extrude(i) => format!("extrude:{i}"),
            Shape::Water(i) => format!("water:{i}"),
        }
    }
}
/// A revolution profile. `Shape::Lathe` carries an index into the scene's
/// profile table so the shape stays copyable and cacheable.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Lathe {
    /// Radius and height samples, ordered by increasing height.
    pub profile: Vec<[f32; 2]>,
    pub segments: u16,
    pub cap_start: bool,
    pub cap_end: bool,
    pub crease_deg: f32,
}
/// A 2D outline in the XY plane, extruded along Z. The outline is fanned from
/// its first point, so it has to stay convex; a concave shape needs a real
/// triangulation, which the format does not offer yet.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct Extrusion {
    pub points: Vec<[f32; 2]>,
    pub depth: f32,
    pub caps: bool,
}
/// A single connected water surface: a height field over a disc, baked so the
/// mesh has no gaps. Motion comes from rotating or lifting the whole node.
#[derive(Clone, Debug, PartialEq)]
pub(super) struct WaterShape {
    pub radius: f32,
    pub rings: u16,
    pub segments: u16,
    pub amplitude: f32,
    /// Radial waves and angular waves across the disc.
    pub radial: f32,
    pub angular: f32,
}
#[derive(Default)]
pub(super) struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub has_uv: bool,
    pub indices: Vec<u32>,
}
impl Mesh {
    fn vertex(&mut self, p: Vec3, n: Vec3) -> u32 {
        self.push(p, n, [0., 0.])
    }
    fn vertex_uv(&mut self, p: Vec3, n: Vec3, uv: [f32; 2]) -> u32 {
        self.has_uv = true;
        self.push(p, n, uv)
    }
    fn push(&mut self, p: Vec3, n: Vec3, uv: [f32; 2]) -> u32 {
        let i = self.positions.len() as u32;
        self.positions.push(p.to_array());
        self.normals.push(n.to_array());
        self.uvs.push(uv);
        i
    }
    /// Emits a triangle with the winding it is given, for surfaces whose
    /// orientation is already known. The auto-orienting path below compares
    /// against the vertex normals, which alternate on a curved height field and
    /// would leave a checkerboard of back-facing triangles.
    fn face(&mut self, a: u32, b: u32, c: u32) {
        if a == b || b == c || a == c {
            return;
        }
        self.indices.extend([a, b, c]);
    }
    fn triangle(&mut self, a: u32, b: u32, c: u32) {
        if a == b || b == c || a == c {
            return;
        }
        let p = |i| Vec3::from_array(self.positions[i as usize]);
        let n = |i| Vec3::from_array(self.normals[i as usize]);
        let orientation = (p(b) - p(a)).cross(p(c) - p(a)).dot(n(a) + n(b) + n(c));
        if orientation.abs() <= 1e-12 {
            return;
        }
        self.indices.extend(if orientation >= 0. {
            [a, b, c]
        } else {
            [a, c, b]
        });
    }
}
pub(super) fn build(
    shape: Shape,
    lathes: &[Lathe],
    extrudes: &[Extrusion],
    waters: &[WaterShape],
) -> Mesh {
    let mut m = Mesh::default();
    match shape {
        Shape::Box => {
            for n in [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z] {
                let u = if n.x.abs() > 0. { Vec3::Y } else { Vec3::X };
                let v = n.cross(u);
                let ix = [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)]
                    .map(|(a, b)| m.vertex((n + a * u + b * v) * 0.5, n));
                m.triangle(ix[0], ix[1], ix[2]);
                m.triangle(ix[0], ix[2], ix[3]);
            }
        }
        Shape::Sphere(n) => {
            let rings = n / 2;
            let top = m.vertex(Vec3::Y * 0.5, Vec3::Y);
            for r in 1..rings {
                let (radial, y) = (PI * f32::from(r) / f32::from(rings)).sin_cos();
                for k in 0..n {
                    let radial_unit = ring(k, n);
                    let normal = radial_unit * radial + Vec3::Y * y;
                    m.vertex(normal * 0.5, normal.normalize());
                }
            }
            let bottom = m.vertex(-Vec3::Y * 0.5, -Vec3::Y);
            let i = |r: u16, k: u16| 1 + u32::from((r - 1) * n + k % n);
            for k in 0..n {
                m.triangle(top, i(1, k), i(1, k + 1));
                for r in 1..rings - 1 {
                    m.triangle(i(r, k), i(r + 1, k), i(r + 1, k + 1));
                    m.triangle(i(r, k), i(r + 1, k + 1), i(r, k + 1));
                }
                m.triangle(bottom, i(rings - 1, k), i(rings - 1, k + 1));
            }
        }
        Shape::Cylinder(n) | Shape::Cone(n) => {
            let cone = matches!(shape, Shape::Cone(_));
            let side_normal = |v: Vec3| {
                if cone {
                    (v + Vec3::Y * 0.5).normalize()
                } else {
                    v
                }
            };
            for k in 0..n {
                let (a, b) = (ring(k, n), ring((k + 1) % n, n));
                let lo = -Vec3::Y * 0.5;
                let hi = Vec3::Y * 0.5;
                let mut ix = [
                    m.vertex(lo + a * 0.5, side_normal(a)),
                    m.vertex(lo + b * 0.5, side_normal(b)),
                    0,
                    0,
                ];
                if cone {
                    ix[2] = m.vertex(hi, side_normal((a + b).normalize()));
                    m.triangle(ix[0], ix[1], ix[2]);
                } else {
                    ix[2] = m.vertex(hi + b * 0.5, b);
                    ix[3] = m.vertex(hi + a * 0.5, a);
                    m.triangle(ix[0], ix[1], ix[2]);
                    m.triangle(ix[0], ix[2], ix[3]);
                }
                for y in if cone { &[-1.][..] } else { &[-1., 1.][..] } {
                    let normal = Vec3::Y * *y;
                    let center = normal * 0.5;
                    let v = [
                        m.vertex(center, normal),
                        m.vertex(center + a * 0.5, normal),
                        m.vertex(center + b * 0.5, normal),
                    ];
                    m.triangle(v[0], v[1], v[2]);
                }
            }
        }
        Shape::Lathe(index) => lathe(&mut m, &lathes[index as usize]),
        Shape::Extrude(index) => extrude(&mut m, &extrudes[index as usize]),
        Shape::Water(index) => water(&mut m, &waters[index as usize]),
    }
    m
}
/// Extrudes a convex outline from -depth/2 to +depth/2 along Z: two fanned
/// caps and one quad per edge, each edge carrying its own outward normal so the
/// silhouette stays crisp.
fn extrude(m: &mut Mesh, e: &Extrusion) {
    let half = e.depth * 0.5;
    let p = &e.points;
    let n = p.len();
    let front: Vec<u32> = p
        .iter()
        .map(|[x, y]| m.vertex(Vec3::new(*x, *y, half), Vec3::Z))
        .collect();
    let back: Vec<u32> = p
        .iter()
        .map(|[x, y]| m.vertex(Vec3::new(*x, *y, -half), -Vec3::Z))
        .collect();
    if e.caps {
        for k in 1..n - 1 {
            m.triangle(front[0], front[k], front[k + 1]);
            m.triangle(back[0], back[k + 1], back[k]);
        }
    }
    for k in 0..n {
        let j = (k + 1) % n;
        let (a, b) = (p[k], p[j]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt();
        let normal = if len > 1e-9 {
            Vec3::new(dy / len, -dx / len, 0.)
        } else {
            Vec3::Z
        };
        let i0 = m.vertex(Vec3::new(a[0], a[1], -half), normal);
        let i1 = m.vertex(Vec3::new(b[0], b[1], -half), normal);
        let i2 = m.vertex(Vec3::new(b[0], b[1], half), normal);
        let i3 = m.vertex(Vec3::new(a[0], a[1], half), normal);
        m.triangle(i0, i1, i2);
        m.triangle(i0, i2, i3);
    }
}
fn ring(k: u16, n: u16) -> Vec3 {
    let (z, x) = (TAU * f32::from(k) / f32::from(n)).sin_cos();
    Vec3::new(x, 0., z)
}
/// Revolves a profile around the Y axis. Each band between two samples carries
/// its own two rings, so a crease in the profile becomes a hard edge while a
/// smooth curve keeps averaged normals. `u` runs around the revolution and the
/// seam is duplicated at 0 and 1; `v` follows the profile's arc length.
fn lathe(m: &mut Mesh, l: &Lathe) {
    let n = usize::from(l.segments);
    let p = &l.profile;
    let bands = p.len() - 1;
    let edge: Vec<[f32; 2]> = (0..bands)
        .map(|i| {
            let (dr, dy) = (p[i + 1][0] - p[i][0], p[i + 1][1] - p[i][1]);
            let len = (dr * dr + dy * dy).sqrt();
            // Outward normal of the profile edge, in (radius, height).
            [dy / len, -dr / len]
        })
        .collect();
    let mut along = vec![0f32; p.len()];
    for i in 0..bands {
        let (dr, dy) = (p[i + 1][0] - p[i][0], p[i + 1][1] - p[i][1]);
        along[i + 1] = along[i] + (dr * dr + dy * dy).sqrt();
    }
    let total = along[bands];
    let crease = l.crease_deg.to_radians().cos();
    let smooth = |a: [f32; 2], b: [f32; 2]| a[0] * b[0] + a[1] * b[1] >= crease;
    let blend = |a: [f32; 2], b: [f32; 2]| [a[0] + b[0], a[1] + b[1]];
    let ring_at = |m: &mut Mesh, r: f32, y: f32, normal: [f32; 2], v: f32| -> Vec<u32> {
        if r <= 1e-6 {
            let axis = Vec3::Y * normal[1];
            let i = m.vertex_uv(Vec3::Y * y, axis.normalize_or_zero(), [0.5, v]);
            return vec![i; usize::from(l.segments) + 1];
        }
        (0..=usize::from(l.segments))
            .map(|k| {
                let (sin, cos) = (TAU * k as f32 / l.segments as f32).sin_cos();
                let dir = Vec3::new(cos, 0., sin);
                let normal = (dir * normal[0] + Vec3::Y * normal[1]).normalize_or_zero();
                m.vertex_uv(
                    dir * r + Vec3::Y * y,
                    normal,
                    [k as f32 / l.segments as f32, v],
                )
            })
            .collect()
    };
    for s in 0..bands {
        let here = edge[s];
        let top = if s > 0 && smooth(edge[s - 1], here) {
            blend(edge[s - 1], here)
        } else {
            here
        };
        let bottom = if s + 1 < bands && smooth(here, edge[s + 1]) {
            blend(here, edge[s + 1])
        } else {
            here
        };
        let hi = ring_at(m, p[s][0], p[s][1], top, along[s] / total);
        let lo = ring_at(m, p[s + 1][0], p[s + 1][1], bottom, along[s + 1] / total);
        for k in 0..n {
            m.triangle(hi[k], lo[k], lo[k + 1]);
            m.triangle(hi[k], lo[k + 1], hi[k + 1]);
        }
    }
    for (end, up) in [(0, false), (bands, true)] {
        let capped = if up { l.cap_end } else { l.cap_start };
        let r = p[end][0];
        if !capped || r <= 1e-6 {
            continue;
        }
        let y = p[end][1];
        let normal = if up { Vec3::Y } else { -Vec3::Y };
        let center = m.vertex_uv(Vec3::Y * y, normal, [0.5, 0.5]);
        let rim: Vec<u32> = (0..=n)
            .map(|k| {
                let (sin, cos) = (TAU * k as f32 / n as f32).sin_cos();
                m.vertex_uv(
                    Vec3::new(cos * r, y, sin * r),
                    normal,
                    [0.5 + 0.5 * cos, 0.5 + 0.5 * sin],
                )
            })
            .collect();
        for k in 0..n {
            m.triangle(center, rim[k], rim[k + 1]);
        }
    }
}

/// Height of the baked ripple at a point, tapering to zero at the wall so the
/// surface meets the vessel instead of poking through it.
fn ripple(w: &WaterShape, r: f32, theta: f32) -> f32 {
    let t = (r / w.radius).clamp(0., 1.);
    // A shallow meniscus pulls the outermost ring below the top of the volume
    // wall, so the wall's rim closes the waterline instead of sharing it with
    // the surface edge, which left a ring of jagged teeth at the silhouette.
    let meniscus = -w.radius * 0.008 * t.powi(6);
    if w.amplitude <= 0. {
        return meniscus;
    }
    // The ripple dies out well before the wall, so the surface meets the rim
    // as a flat sheet: crests poking past the far rim read as debris on the
    // waterline rather than as water.
    let edge = (t / 0.55).clamp(0., 1.);
    let taper = (1. - edge * edge).max(0.).powi(2);
    // Two crossing waves: a long swell and a shorter chop. One sine alone reads
    // as a machined groove; the pair reads as a disturbed surface.
    let swell = (std::f32::consts::TAU * (w.radial * t) + w.angular * theta).sin();
    let chop = (std::f32::consts::TAU * (w.radial * 2.7 * t - 0.35) - w.angular * 1.6 * theta
        + 1.1)
        .sin();
    w.amplitude * taper * (swell + 0.55 * chop) / 1.55 + meniscus
}
fn water(m: &mut Mesh, w: &WaterShape) {
    let rings = usize::from(w.rings).max(1);
    let segments = usize::from(w.segments).max(3);
    let height = |r: f32, theta: f32| Vec3::new(theta.cos() * r, ripple(w, r, theta), theta.sin() * r);
    let normal = |r: f32, theta: f32| {
        // Central differences on the height field.
        let e = (w.radius / segments as f32) * 0.25;
        let e = e.max(1e-4);
        let rt = (r + e).min(w.radius);
        let rb = (r - e).max(0.);
        let dr = (ripple(w, rt, theta) - ripple(w, rb, theta)) / (rt - rb).max(1e-6);
        // Bound the angular step: near the axis a fixed arc length is a huge
        // angle, and the resulting slopes would shatter the highlight.
        let step = (e / r.max(1e-3)).min(0.05);
        let dt = if r > 1e-3 {
            (ripple(w, r, theta + step) - ripple(w, r, theta - step)) / (2. * step)
        } else {
            0.
        };
        let (sin, cos) = theta.sin_cos();
        Vec3::new(-dr * cos + dt * sin / r.max(1e-3), 1., -dr * sin - dt * cos / r.max(1e-3))
            .normalize_or_zero()
    };
    // One vertex on the axis, then a grid of rings. A duplicated centre row
    // would leave zero-area triangles that shade as a dark dot.
    let mut grid = Vec::with_capacity(rings * (segments + 1));
    for k in 1..=rings {
        let r = w.radius * k as f32 / rings as f32;
        let mut row = Vec::with_capacity(segments + 1);
        for j in 0..=segments {
            let theta = TAU * j as f32 / segments as f32;
            row.push(m.vertex_uv(
                height(r, theta),
                normal(r, theta),
                [j as f32 / segments as f32, k as f32 / rings as f32],
            ));
        }
        grid.push(row);
    }
    let center = m.vertex_uv(Vec3::ZERO, Vec3::Y, [0.5, 0.5]);
    for j in 0..segments {
        // Seen from above the fan turns the same way as the quads, but its
        // first edge starts at the axis rather than at an inner ring.
        m.face(center, grid[0][j + 1], grid[0][j]);
    }
    for k in 0..rings - 1 {
        for j in 0..segments {
            let (a, b) = (grid[k][j], grid[k][j + 1]);
            let (c, d) = (grid[k + 1][j + 1], grid[k + 1][j]);
            // One consistent direction around the quad, so both triangles face
            // the same way; mixing the two diagonals left a checkerboard.
            m.face(a, b, c);
            m.face(a, c, d);
        }
    }
}

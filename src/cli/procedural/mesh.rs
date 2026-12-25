use glam::Vec3;
use std::f32::consts::{PI, TAU};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Shape {
    Box,
    Sphere(u16),
    Cylinder(u16),
    Cone(u16),
}
#[derive(Default)]
pub(super) struct Mesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub indices: Vec<u32>,
}
impl Mesh {
    fn vertex(&mut self, p: Vec3, n: Vec3) -> u32 {
        let i = self.positions.len() as u32;
        self.positions.push(p.to_array());
        self.normals.push(n.to_array());
        i
    }
    fn triangle(&mut self, a: u32, b: u32, c: u32) {
        let p = |i| Vec3::from_array(self.positions[i as usize]);
        let n = |i| Vec3::from_array(self.normals[i as usize]);
        let orientation = (p(b) - p(a)).cross(p(c) - p(a)).dot(n(a) + n(b) + n(c));
        debug_assert!(orientation.abs() > 1e-10);
        self.indices.extend(if orientation >= 0. {
            [a, b, c]
        } else {
            [a, c, b]
        });
    }
}
pub(super) fn build(shape: Shape) -> Mesh {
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
    }
    m
}
fn ring(k: u16, n: u16) -> Vec3 {
    let (z, x) = (TAU * f32::from(k) / f32::from(n)).sin_cos();
    Vec3::new(x, 0., z)
}

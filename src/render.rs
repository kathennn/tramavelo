mod blend;
mod gpu;
pub use gpu::{GpuAdapter, GpuRenderer};
#[cfg(target_arch = "aarch64")]
mod neon;
#[cfg(target_arch = "x86_64")]
mod packet;
#[cfg(target_arch = "x86_64")]
mod packet16;
use crate::{Alpha, Asset, LightKind, Material, Pose, Projection, Sampler, Texels, Wrap};
use glam::{Mat4, Vec2, Vec3, Vec4};
use rayon::prelude::*;
use serde_json::Value;
use std::{error::Error, fs::File, io::BufWriter, path::Path, sync::LazyLock, time::Instant};

type R<T> = Result<T, Box<dyn Error>>;
const TILE: usize = 32;
/// Shadow map side. The taps in `Shadow::vis` span up to six texels, so a small
/// map turns into visible blotches on curved surfaces: at 384 a sphere carries
/// patches about a dozen pixels across.
const SHADOW_MAP: usize = 1024;
const BACKGROUND: Vec3 = Vec3::new(0.007, 0.012, 0.017);
const OFFSETS: [Vec2; 4] = [
    Vec2::new(0.25, 0.25),
    Vec2::new(0.75, 0.25),
    Vec2::new(0.25, 0.75),
    Vec2::new(0.75, 0.75),
];
const fn grid_offsets<const N: usize>(side: usize) -> [Vec2; N] {
    let mut a = [Vec2::ZERO; N];
    let mut i = 0;
    while i < N {
        a[i] = Vec2::new(
            ((i % side) as f32 + 0.5) / side as f32,
            ((i / side) as f32 + 0.5) / side as f32,
        );
        i += 1;
    }
    a
}
const OFFSET_CENTER: [Vec2; 1] = [Vec2::splat(0.5)];
const OFFSETS9: [Vec2; 9] = grid_offsets(3);
const OFFSETS25: [Vec2; 25] = grid_offsets(5);

fn coverage_offsets<const N: usize>() -> &'static [Vec2; N] {
    let offsets: &[Vec2] = match N {
        1 => &OFFSET_CENTER,
        4 => &OFFSETS,
        9 => &OFFSETS9,
        25 => &OFFSETS25,
        _ => unreachable!("unsupported coverage grid"),
    };
    offsets.try_into().expect("coverage grid has N samples")
}
#[derive(Clone, Copy)]
struct View {
    world: Mat4,
    view: Mat4,
    w: usize,
    h: usize,
    f: f32,
    near: f32,
    far: f32,
}
impl View {
    fn new(world: Mat4, w: usize, h: usize, yfov: f32, near: f32, far: f32) -> Self {
        Self {
            world,
            view: world.inverse(),
            w,
            h,
            f: (h as f32 * 0.5) / (0.5 * yfov).tan(),
            near,
            far,
        }
    }
    fn project(&self, v: Vec3) -> Vec3 {
        let inv = -1. / v.z;
        Vec3::new(
            self.w as f32 * 0.5 + v.x * inv * self.f,
            self.h as f32 * 0.5 - v.y * inv * self.f,
            inv,
        )
    }
}
#[derive(Clone, Copy, Default)]
struct Vary {
    xyz: Vec3,
    n: Vec3,
    t: Vec4,
    uv: Vec2,
    c: Vec4,
    eye: Vec3,
}
impl Vary {
    fn lerp(self, b: Self, t: f32) -> Self {
        Self {
            xyz: self.xyz.lerp(b.xyz, t),
            n: self.n.lerp(b.n, t),
            t: self.t.lerp(b.t, t),
            uv: self.uv.lerp(b.uv, t),
            c: self.c.lerp(b.c, t),
            eye: self.eye.lerp(b.eye, t),
        }
    }
}
#[derive(Clone, Copy)]
struct Tri {
    pos: [Vec3; 3],
    attr: [Vary; 3],
    mat: usize,
    bbox: [usize; 4],
    normal: Vec3,
    area: f32,
}
#[derive(Clone, Copy, Default)]
struct Hit {
    inv: f32,
    u: f32,
    v: f32,
    id: u32,
}

pub struct DisplayLut {
    n: usize,
    domain: f32,
    table: Vec<Vec3>,
}
impl DisplayLut {
    pub fn read(path: &Path) -> R<Self> {
        let b = std::fs::read(path)?;
        if b.len() < 12 || &b[..4] != b"AGX1" {
            return Err("display LUT has invalid header".into());
        }
        let n = u32::from_le_bytes(b[4..8].try_into()?) as usize;
        let domain = f32::from_le_bytes(b[8..12].try_into()?);
        if !(2..=129).contains(&n)
            || b.len() != 12 + n * n * n * 12
            || !domain.is_finite()
            || domain <= 0.
        {
            return Err("invalid LUT dimensions".into());
        }
        let table = b[12..]
            .chunks_exact(12)
            .map(|c| {
                let val = |i| f32::from_le_bytes([c[i], c[i + 1], c[i + 2], c[i + 3]]);
                Vec3::new(val(0), val(4), val(8))
            })
            .collect::<Vec<_>>();
        if table.iter().any(|v| !v.is_finite()) {
            return Err("invalid non-finite color LUT sample".into());
        }
        Ok(Self { n, domain, table })
    }
    fn map(&self, color: Vec3) -> Vec3 {
        let c = (color / self.domain).clamp(Vec3::ZERO, Vec3::ONE);
        let v = Vec3::new(c.x.sqrt().sqrt(), c.y.sqrt().sqrt(), c.z.sqrt().sqrt())
            * (self.n - 1) as f32;
        let x = (v.x as usize).min(self.n - 2);
        let y = (v.y as usize).min(self.n - 2);
        let z = (v.z as usize).min(self.n - 2);
        let j = z + y * self.n + x * self.n * self.n;
        let n = self.n;
        let p = n * n;
        let dz = v.z - z as f32;
        let dy = v.y - y as f32;
        let dx = v.x - x as f32;
        let lookup = |a: usize| {
            self.table[a]
                .lerp(self.table[a + 1], dz)
                .lerp(self.table[a + n].lerp(self.table[a + n + 1], dz), dy)
        };
        lookup(j).lerp(lookup(j + p), dx)
    }
}
pub struct ReferenceLook {
    pub world: Vec3,
    pub exposure: f32,
    pub lut: Option<DisplayLut>,
    /// Opt-in sky/ground ambient. `None` keeps the flat ambient term, so an
    /// existing reference image renders exactly as before.
    pub hemispheric: Option<Hemispheric>,
}

/// Separate sky and ground ambient radiance with a roughness-dependent
/// specular response. A small, editable look: no environment map, no bounce.
#[derive(Clone, Copy, Debug)]
pub struct Hemispheric {
    pub sky: Vec3,
    pub ground: Vec3,
    /// Scale of the diffuse hemisphere response.
    pub diffuse: f32,
    /// Scale of the specular response, faded by roughness.
    pub specular: f32,
}

impl Hemispheric {
    fn at(self, direction: Vec3) -> Vec3 {
        self.ground
            .lerp(self.sky, (0.5 + 0.5 * direction.y).clamp(0., 1.))
    }
}
impl ReferenceLook {
    pub fn apply(path: &Path, areas: &mut [Area], lut: Option<DisplayLut>) -> R<Self> {
        let j: Value = serde_json::from_reader(File::open(path)?)?;
        let lights = j["area_lights"]
            .as_array()
            .ok_or("missing reference light bases")?;
        let vec = |v: &Value| -> R<Vec3> {
            let a = v.as_array().ok_or("expected vector")?;
            if a.len() < 3 {
                return Err("incomplete vector".into());
            }
            Ok(Vec3::new(
                a[0].as_f64().ok_or("invalid vector")? as f32,
                a[1].as_f64().ok_or("invalid vector")? as f32,
                a[2].as_f64().ok_or("invalid vector")? as f32,
            ))
        };
        if lights.len() != areas.len() {
            return Err("area-light count disagree with manifest".into());
        }
        for a in areas {
            let l = lights
                .iter()
                .find(|l| l["name"].as_str() == Some(&a.name))
                .ok_or("lamp mismatch with reference settings")?;
            if vec(&l["position_m_gltf"])?.distance(a.center) > 1e-3
                || vec(&l["emission_direction_gltf"])?.distance(a.axis) > 1e-3
            {
                return Err("lamp position/direction disagree with reference settings".into());
            }
            a.right = vec(&l["local_x_in_gltf_world"])?.normalize_or_zero();
            a.up = vec(&l["local_y_in_gltf_world"])?.normalize_or_zero();
        }
        let world = j["world"]["nodes"]
            .as_array()
            .ok_or("missing reference World nodes")?
            .iter()
            .find(|n| n["type"].as_str() == Some("BACKGROUND"))
            .ok_or("world must include a Background node")?;
        let radiance = vec(&world["inputs"]["Color"]["default"])?
            * (world["inputs"]["Strength"]["default"]
                .as_f64()
                .ok_or("missing World strength")? as f32);
        let exposure = (j["color_management"]["exposure_ev"]
            .as_f64()
            .ok_or("missing reference exposure")? as f32)
            .exp2();
        let hemispheric = match j.get("ambient_hemispheric") {
            None | Some(Value::Null) => None,
            Some(h) => {
                let scale = |key: &str| -> R<f32> {
                    h[key]
                        .as_f64()
                        .map(|v| v as f32)
                        .ok_or_else(|| format!("ambient_hemispheric.{key} is required").into())
                };
                let diffuse = scale("diffuse")?;
                let specular = scale("specular")?;
                if !(0. ..=16.).contains(&diffuse) || !(0. ..=16.).contains(&specular) {
                    return Err("ambient_hemispheric diffuse and specular must be 0..16".into());
                }
                Some(Hemispheric {
                    sky: vec(&h["sky"])?,
                    ground: vec(&h["ground"])?,
                    diffuse,
                    specular,
                })
            }
        };
        Ok(Self {
            world: radiance,
            exposure,
            lut,
            hemispheric,
        })
    }
}
#[derive(Clone)]
pub struct Area {
    pub name: String,
    center: Vec3,
    axis: Vec3,
    right: Vec3,
    up: Vec3,
    size: Vec2,
    color: Vec3,
    power: f32,
    disk: bool,
    casts_shadow: bool,
}
fn area_casts_shadow(l: &Value) -> R<bool> {
    for key in ["casts_shadow", "blender_casts_shadow"] {
        if let Some(value) = l.get(key) {
            return value
                .as_bool()
                .ok_or_else(|| format!("{key} must be boolean").into());
        }
    }
    Ok(true)
}
impl Area {
    pub fn from_manifest(path: &Path) -> R<Vec<Self>> {
        fn vector(value: &Value) -> R<Vec3> {
            let a = value.as_array().ok_or("expected vector")?;
            if a.len() != 3 {
                return Err("expected vec3".into());
            }
            Ok(Vec3::new(
                a[0].as_f64().ok_or("invalid x")? as f32,
                a[1].as_f64().ok_or("invalid y")? as f32,
                a[2].as_f64().ok_or("invalid z")? as f32,
            ))
        }
        let j: Value = serde_json::from_reader(File::open(path)?)?;
        let f = j["formats"]
            .as_array()
            .ok_or("missing formats")?
            .iter()
            .find(|f| f.get("camera").is_some())
            .ok_or("no shot data in manifest")?;
        let list = f["area_lights_and_proxies"]
            .as_array()
            .ok_or("missing area lights")?;
        let mut lights = Vec::new();
        for l in list {
            let center = vector(&l["position_m_gltf"])?;
            let axis = vector(&l["direction_gltf"])?.normalize_or_zero();
            let right = axis
                .cross(if axis.y.abs() > 0.98 {
                    Vec3::Z
                } else {
                    Vec3::Y
                })
                .normalize_or_zero();
            let up = right.cross(axis).normalize_or_zero();
            let disk = l["shape"].as_str() == Some("DISK");
            let sx = l["size_m"].as_f64().ok_or("missing area width")? as f32;
            let sy = if disk {
                sx
            } else {
                l["size_y_m"].as_f64().ok_or("missing area height")? as f32
            };
            lights.push(Self {
                name: l["name"].as_str().ok_or("missing light name")?.into(),
                center,
                axis,
                right,
                up,
                size: Vec2::new(sx, sy),
                color: vector(&l["linear_rgb"])?,
                power: l["power_w_blender"].as_f64().ok_or("missing lamp power")? as f32,
                disk,
                casts_shadow: area_casts_shadow(l)?,
            });
        }
        Ok(lights)
    }
    fn emitters(&self) -> [Vec3; 4] {
        let offset = if self.disk { 0.24 } else { 0.267 };
        std::array::from_fn(|i| {
            let x = if i % 2 == 0 { -offset } else { offset };
            let y = if i / 2 == 0 { -offset } else { offset };
            self.center + self.right * (x * self.size.x) + self.up * (y * self.size.y)
        })
    }
}
#[derive(Clone)]
struct Shadow {
    view: View,
    z: Vec<f32>,
    radius: f32,
}
impl Shadow {
    fn new(pose: &Pose, asset: &Asset, light: &Area, point: Vec3, size: usize) -> Self {
        let m = Mat4::from_cols(
            light.right.extend(0.),
            light.up.extend(0.),
            (-light.axis).extend(0.),
            point.extend(1.),
        );
        let view = View::new(m, size, size, 2.22, 0.065, 20.);
        let z = if asset
            .materials
            .iter()
            .any(|m| matches!(m.alpha, Alpha::Mask(_)))
        {
            let tri = geometry(&view, pose, asset, true);
            let b = Binner::new(&tri, size, size);
            let ztiles = b
                .list
                .par_iter()
                .enumerate()
                .map(|(index, ids)| {
                    tile_vis::<1>(&view, &tri, index, ids, asset)
                        .into_iter()
                        .map(|h| h.inv)
                        .collect::<Vec<_>>()
                })
                .collect::<Vec<_>>();
            let mut z = vec![0.; size * size];
            for (i, t) in ztiles.iter().enumerate() {
                blit(i, size, size, 1, t, &mut z);
            }
            z
        } else {
            shadow_depth(&view, pose, asset)
        };
        Self {
            view,
            z,
            radius: 0.8 + (light.size.x + light.size.y) * 1.78,
        }
    }
    fn vis(&self, p: Vec3, n: Vec3) -> f32 {
        let to_light = (self.view.world.w_axis.truncate() - p).normalize_or_zero();
        let n = if n.dot(to_light) < 0. { -n } else { n };
        let q = self
            .view
            .view
            .transform_point3(p + n * 0.008 + to_light * 0.002);
        if q.z >= -self.view.near {
            return 1.;
        }
        let v = self.view.project(q);
        let nv = self.view.view.transform_vector3(n);
        let denom = self.view.f * nv.dot(q);
        let gradients = if denom.abs() > 4. {
            Vec2::new(nv.x, -nv.y) / denom
        } else {
            Vec2::ZERO
        };
        let span = (self.radius * (0.85 + 0.15 * (-q.z))).min(5.7);
        let pix = self.view.w;
        let mut f = 0.;
        for (x, y) in [
            (0., 0.),
            (-0.60, -0.27),
            (0.35, -0.71),
            (0.67, 0.40),
            (-0.30, 0.66),
        ] {
            let xx = (v.x + x * span).floor() as i32;
            let yy = (v.y + y * span).floor() as i32;
            let exact =
                v.z + gradients.dot(Vec2::new(xx as f32 + 0.5 - v.x, yy as f32 + 0.5 - v.y));
            f += if xx < 0
                || yy < 0
                || xx >= pix as i32
                || yy >= pix as i32
                || self.z[yy as usize * pix + xx as usize] <= exact + 0.00052
            {
                0.2
            } else {
                0.
            };
        }
        f
    }
}
#[derive(Clone, Copy)]
struct STri {
    pos: [Vec3; 3],
    bbox: [usize; 4],
    inv_area: f32,
}
fn shadow_depth(view: &View, pose: &Pose, asset: &Asset) -> Vec<f32> {
    let push = |tris: &mut Vec<STri>, pos: [Vec3; 3]| {
        let min = pos[0].min(pos[1]).min(pos[2]);
        let max = pos[0].max(pos[1]).max(pos[2]);
        if max.x <= 0. || max.y <= 0. || min.x >= view.w as f32 || min.y >= view.h as f32 {
            return;
        }
        let area = edge(pos[0], pos[1], pos[2].x, pos[2].y);
        // One full depth texel per pixel: subpixel triangles still contribute
        // when they span a texel center, but not when their bounds miss every center.
        if area.abs() < 1e-7 {
            return;
        }
        let bbox = [
            (min.x - 0.5).ceil().max(0.) as usize,
            (min.y - 0.5).ceil().max(0.) as usize,
            (((max.x - 0.5).floor() as isize + 1).max(0) as usize).min(view.w),
            (((max.y - 0.5).floor() as isize + 1).max(0) as usize).min(view.h),
        ];
        if bbox[0] < bbox[2] && bbox[1] < bbox[3] {
            tris.push(STri {
                pos,
                bbox,
                inv_area: 1. / area,
            });
        }
    };
    let lists = pose
        .instances
        .par_iter()
        .map(|model| {
            let mut out = Vec::new();
            for p in &model.primitives {
                if matches!(asset.materials[p.material].alpha, Alpha::Blend) {
                    continue;
                }
                let mut planes = 0x3fu8;
                // Cull complete primitives against conservative perspective frustum planes.
                let dx = view.w as f32 * 0.5 / view.f;
                let dy = view.h as f32 * 0.5 / view.f;
                let verts: Vec<_> = p
                    .vertices
                    .iter()
                    .map(|v| {
                        let q = view.view.transform_point3(v.position);
                        let z = -q.z;
                        let this = (u8::from(z < view.near))
                            | (u8::from(z > view.far) << 1)
                            | (u8::from(q.x < -z * dx) << 2)
                            | (u8::from(q.x > z * dx) << 3)
                            | (u8::from(q.y < -z * dy) << 4)
                            | (u8::from(q.y > z * dy) << 5);
                        planes &= this;
                        (q, view.project(q), this)
                    })
                    .collect();
                if planes != 0 {
                    continue;
                }
                for tr in p.indices.chunks_exact(3) {
                    let a = verts[tr[0] as usize];
                    let b = verts[tr[1] as usize];
                    let c = verts[tr[2] as usize];
                    if a.2 & b.2 & c.2 != 0 {
                        continue;
                    }
                    if (a.2 | b.2 | c.2) & 3 == 0 {
                        push(&mut out, [a.1, b.1, c.1]);
                    } else {
                        let pts = [a.0, b.0, c.0].map(|q| Vary {
                            eye: q,
                            ..Vary::default()
                        });
                        let mut clipped = [Vary::default(); 7];
                        let mut final_poly = [Vary::default(); 7];
                        let n = clip(&pts, &mut clipped, view.near, true);
                        let n = clip(&clipped[..n], &mut final_poly, view.far, false);
                        for i in 1..n.saturating_sub(1) {
                            push(
                                &mut out,
                                [final_poly[0], final_poly[i], final_poly[i + 1]]
                                    .map(|q| view.project(q.eye)),
                            );
                        }
                    }
                }
            }
            out
        })
        .collect::<Vec<_>>();
    let (w, h) = (view.w, view.h);
    let (m, n) = (w.div_ceil(TILE), h.div_ceil(TILE));
    let mut lists2 = vec![Vec::new(); m * n];
    for t in lists.iter().flatten() {
        let [a, b, c, d] = t.bbox;
        for y in b / TILE..=(d - 1) / TILE {
            for x in a / TILE..=(c - 1) / TILE {
                lists2[y * m + x].push(t);
            }
        }
    }
    let tiles = lists2
        .par_iter()
        .enumerate()
        .map(|(i, list)| {
            let (x, y, tw, th) = tile_box(i, w, h);
            let mut z = vec![0.0f32; tw * th];
            for t in list {
                let [a, b, c] = t.pos;
                let inv = t.inv_area;
                let [l, top, r, bot] = t.bbox;
                for j in top.max(y)..bot.min(y + th) {
                    for i in l.max(x)..r.min(x + tw) {
                        let fx = i as f32 + 0.5;
                        let fy = j as f32 + 0.5;
                        let u = edge(b, c, fx, fy) * inv;
                        let v = edge(c, a, fx, fy) * inv;
                        let q = 1. - u - v;
                        if u >= -1e-6 && v >= -1e-6 && q >= -1e-6 {
                            let j = (j - y) * tw + i - x;
                            z[j] = z[j].max(u * a.z + v * b.z + q * c.z);
                        }
                    }
                }
            }
            z
        })
        .collect::<Vec<_>>();
    let mut depth = vec![0.; w * h];
    for (i, t) in tiles.iter().enumerate() {
        blit(i, w, h, 1, t, &mut depth);
    }
    depth
}

struct Lit {
    areas: Vec<(Area, [Vec3; 4], Vec<Shadow>)>,
    punt: Vec<(crate::Light, Vec3, Vec3)>,
    ambient: Vec3,
    hemispheric: Option<Hemispheric>,
    material_lookups: Vec<MaterialLookups>,
}
impl Lit {
    fn new(
        pose: &Pose,
        asset: &Asset,
        areas: &[Area],
        shadow_samples: usize,
        reference: Option<&ReferenceLook>,
    ) -> Self {
        let areas = areas
            .iter()
            .map(|a| {
                let points = a.emitters();
                let warm = a.color.z < 0.18;
                let n = if warm && a.axis.z > 0. && shadow_samples > 1 {
                    shadow_samples
                } else {
                    1
                };
                let shadow = if shadow_samples == 0 || !a.casts_shadow {
                    Vec::new()
                } else if n == 1 {
                    vec![Shadow::new(pose, asset, a, a.center, SHADOW_MAP)]
                } else {
                    (0..n)
                        .map(|i| Shadow::new(pose, asset, a, points[i], SHADOW_MAP))
                        .collect()
                };
                (a.clone(), points, shadow)
            })
            .collect::<Vec<_>>();
        let punt = if areas.is_empty() {
            pose.lights
                .iter()
                .map(|(_, light, m)| {
                    (
                        *light,
                        m.w_axis.truncate(),
                        -m.z_axis.truncate().normalize(),
                    )
                })
                .collect()
        } else {
            Vec::new()
        };
        let material_lookups = asset
            .materials
            .iter()
            .map(|material| MaterialLookups::for_material(&asset.images, material))
            .collect();
        Self {
            areas,
            punt,
            material_lookups,
            ambient: reference
                .map(|r| r.world + Vec3::new(0.013, 0.017, 0.022))
                .unwrap_or(Vec3::new(0.061, 0.078, 0.096)),
            hemispheric: reference.and_then(|r| r.hemispheric),
        }
    }
}
#[inline]
fn edge(a: Vec3, b: Vec3, x: f32, y: f32) -> f32 {
    (b.x - a.x) * (y - a.y) - (b.y - a.y) * (x - a.x)
}
fn geometry(view: &View, pose: &Pose, asset: &Asset, shadow: bool) -> Vec<Tri> {
    pose.instances
        .par_iter()
        .map(|model| {
            let mut out = Vec::new();
            for p in &model.primitives {
                if shadow && matches!(asset.materials[p.material].alpha, Alpha::Blend) {
                    continue;
                }
                let verts: Vec<_> = p
                    .vertices
                    .iter()
                    .map(|v| {
                        let eye = view.view.transform_point3(v.position);
                        let attr = Vary {
                            xyz: v.position,
                            n: v.normal,
                            t: v.tangent,
                            uv: v.uv,
                            c: v.color,
                            eye,
                        };
                        (attr, view.project(eye))
                    })
                    .collect();
                let material = &asset.materials[p.material];
                for tri in p.indices.chunks_exact(3) {
                    let a = verts[tri[0] as usize];
                    let b = verts[tri[1] as usize];
                    let c = verts[tri[2] as usize];
                    if [a, b, c]
                        .iter()
                        .all(|(q, _)| -q.eye.z >= view.near && -q.eye.z <= view.far)
                    {
                        push(
                            &mut out,
                            view,
                            [a.1, b.1, c.1],
                            [a.0, b.0, c.0],
                            p.material,
                            material.double || shadow,
                        );
                    } else if [a, b, c].iter().any(|(q, _)| -q.eye.z >= view.near)
                        && [a, b, c].iter().any(|(q, _)| -q.eye.z <= view.far)
                    {
                        let pts = [a.0, b.0, c.0];
                        let mut clipped = [Vary::default(); 7];
                        let mut final_poly = [Vary::default(); 7];
                        let n = clip(&pts, &mut clipped, view.near, true);
                        let n = clip(&clipped[..n], &mut final_poly, view.far, false);
                        for i in 1..n.saturating_sub(1) {
                            let v = [final_poly[0], final_poly[i], final_poly[i + 1]];
                            push(
                                &mut out,
                                view,
                                v.map(|p| view.project(p.eye)),
                                v,
                                p.material,
                                material.double || shadow,
                            );
                        }
                    }
                }
            }
            out
        })
        .collect::<Vec<_>>()
        .into_iter()
        .flatten()
        .collect()
}
fn clip(p: &[Vary], out: &mut [Vary], plane: f32, near: bool) -> usize {
    if p.is_empty() {
        return 0;
    }
    let dist = |v: Vary| {
        if near {
            -v.eye.z - plane
        } else {
            plane + v.eye.z
        }
    };
    let mut prev = *p.last().unwrap();
    let mut d0 = dist(prev);
    let mut len = 0;
    for &q in p {
        let d1 = dist(q);
        if (d0 >= 0.) != (d1 >= 0.) {
            out[len] = prev.lerp(q, d0 / (d0 - d1));
            len += 1;
        }
        if d1 >= 0. {
            out[len] = q;
            len += 1;
        }
        prev = q;
        d0 = d1;
    }
    len
}
#[inline]
fn push(out: &mut Vec<Tri>, v: &View, pos: [Vec3; 3], attr: [Vary; 3], mat: usize, both: bool) {
    let min = pos[0].min(pos[1]).min(pos[2]);
    let max = pos[0].max(pos[1]).max(pos[2]);
    if max.x <= 0. || max.y <= 0. || min.x >= v.w as f32 || min.y >= v.h as f32 {
        return;
    }
    let area = edge(pos[0], pos[1], pos[2].x, pos[2].y);
    if (!both && area >= 0.) || area.abs() < 1e-6 {
        return;
    }
    let bbox = [
        min.x.floor().max(0.) as usize,
        min.y.floor().max(0.) as usize,
        (max.x.ceil() as usize).min(v.w),
        (max.y.ceil() as usize).min(v.h),
    ];
    if bbox[0] < bbox[2] && bbox[1] < bbox[3] {
        out.push(Tri {
            pos,
            attr,
            mat,
            bbox,
            normal: (attr[1].xyz - attr[0].xyz)
                .cross(attr[2].xyz - attr[0].xyz)
                .normalize_or_zero(),
            area: 1. / area,
        });
    }
}
struct Binner {
    list: Vec<Vec<usize>>,
}
impl Binner {
    fn new(tri: &[Tri], w: usize, h: usize) -> Self {
        let m = w.div_ceil(TILE);
        let n = h.div_ceil(TILE);
        let mut list = vec![Vec::new(); m * n];
        for (id, t) in tri.iter().enumerate() {
            let [a, b, c, d] = t.bbox;
            for y in b / TILE..=(d - 1) / TILE {
                for x in a / TILE..=(c - 1) / TILE {
                    list[y * m + x].push(id);
                }
            }
        }
        Self { list }
    }
}
fn tile_box(i: usize, w: usize, h: usize) -> (usize, usize, usize, usize) {
    let pitch = w.div_ceil(TILE);
    let x = (i % pitch) * TILE;
    let y = (i / pitch) * TILE;
    (x, y, TILE.min(w - x), TILE.min(h - y))
}
fn blit<T: Copy>(i: usize, w: usize, h: usize, n: usize, src: &[T], dst: &mut [T]) {
    let (x, y, tw, th) = tile_box(i, w, h);
    for j in 0..th {
        let start = ((y + j) * w + x) * n;
        dst[start..start + tw * n].copy_from_slice(&src[j * tw * n..(j + 1) * tw * n]);
    }
}
fn tile_vis<const N: usize>(
    view: &View,
    tris: &[Tri],
    tile: usize,
    ids: &[usize],
    asset: &Asset,
) -> Vec<Hit> {
    let (x0, y0, w, h) = tile_box(tile, view.w, view.h);
    let mut hits = vec![Hit::default(); w * h * N];
    let jitters = coverage_offsets::<N>();
    for &id in ids {
        let tri = &tris[id];
        let [a, b, c] = tri.pos;
        let r = tri.area;
        let [x, y, xx, yy] = tri.bbox;
        let minx = x.max(x0);
        let maxx = xx.min(x0 + w);
        let miny = y.max(y0);
        let maxy = yy.min(y0 + h);
        for y in miny..maxy {
            for x in minx..maxx {
                let idx = ((y - y0) * w + x - x0) * N;
                for (k, j) in jitters.iter().enumerate() {
                    let fx = x as f32 + j.x;
                    let fy = y as f32 + j.y;
                    let u = edge(b, c, fx, fy) * r;
                    let v = edge(c, a, fx, fy) * r;
                    let q = 1. - u - v;
                    if u >= -1e-6 && v >= -1e-6 && q >= -1e-6 {
                        let inv = u * a.z + v * b.z + q * c.z;
                        if inv > hits[idx + k].inv {
                            let mat = &asset.materials[tri.mat];
                            if let Alpha::Mask(cutoff) = mat.alpha {
                                let at = interpolate(tri, u, v, inv);
                                let alpha = mat.base.w
                                    * at.c.w
                                    * mat
                                        .base_map
                                        .map(|s| tex(&asset.images[s.image], s, at.uv, false).w)
                                        .unwrap_or(1.);
                                if alpha < cutoff {
                                    continue;
                                }
                            }
                            hits[idx + k] = Hit {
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
    }
    hits
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum VisibilityPath {
    Scalar,
    #[cfg(target_arch = "x86_64")]
    Avx2,
    #[cfg(target_arch = "aarch64")]
    Neon,
}
impl VisibilityPath {
    fn detect<const N: usize>() -> Self {
        if N == 25 && std::env::var_os("AXIOM_PACKET").is_some_and(|v| v == "1") {
            #[cfg(target_arch = "x86_64")]
            if std::arch::is_x86_feature_detected!("avx2") {
                return Self::Avx2;
            }
            #[cfg(target_arch = "aarch64")]
            if std::arch::is_aarch64_feature_detected!("neon") {
                return Self::Neon;
            }
        }
        Self::Scalar
    }
    fn name(self) -> &'static str {
        match self {
            Self::Scalar => "scalar",
            #[cfg(target_arch = "x86_64")]
            Self::Avx2 => "avx2",
            #[cfg(target_arch = "aarch64")]
            Self::Neon => "neon",
        }
    }
    fn tile<const N: usize>(
        self,
        view: &View,
        tris: &[Tri],
        tile: usize,
        ids: &[usize],
        asset: &Asset,
    ) -> Vec<Hit> {
        match self {
            Self::Scalar => tile_vis::<N>(view, tris, tile, ids, asset),
            // SAFETY: detect requires 25 samples and the corresponding runtime CPU feature.
            #[cfg(target_arch = "x86_64")]
            Self::Avx2 => unsafe { packet25_avx2(view, tris, tile, ids, asset) },
            #[cfg(target_arch = "aarch64")]
            Self::Neon => unsafe { neon::packet25(view, tris, tile, ids, asset) },
        }
    }
}
#[cfg(target_arch = "x86_64")]
#[target_feature(enable = "avx2")]
unsafe fn packet25_avx2(
    view: &View,
    tris: &[Tri],
    tile: usize,
    ids: &[usize],
    asset: &Asset,
) -> Vec<Hit> {
    use std::arch::x86_64::*;
    struct Jitters {
        x: [__m256; 4],
        y: [__m256; 4],
    }
    let coords = |horizontal: bool| {
        std::array::from_fn::<_, 4, _>(|p| {
            let a = std::array::from_fn::<_, 8, _>(|l| {
                let j = OFFSETS25[(8 * p + l).min(24)];
                if horizontal {
                    j.x
                } else {
                    j.y
                }
            });
            _mm256_loadu_ps(a.as_ptr())
        })
    };
    let j = Jitters {
        x: coords(true),
        y: coords(false),
    };
    let (x0, y0, w, h) = tile_box(tile, view.w, view.h);
    let mut hits = vec![Hit::default(); w * h * 25];
    let eps = _mm256_set1_ps(-1e-6);
    let one = _mm256_set1_ps(1.);
    for &id in ids {
        let tr = &tris[id];
        let [a, b, c] = tr.pos;
        let [x, y, xx, yy] = tr.bbox;
        let mat = &asset.materials[tr.mat];
        let r = _mm256_set1_ps(tr.area);
        let az = _mm256_set1_ps(a.z);
        let bz = _mm256_set1_ps(b.z);
        let cz = _mm256_set1_ps(c.z);
        let (bx, by, cx, cy) = (
            _mm256_set1_ps(b.x),
            _mm256_set1_ps(b.y),
            _mm256_set1_ps(c.x),
            _mm256_set1_ps(c.y),
        );
        let (du_x, du_y, dv_x, dv_y) = (
            _mm256_set1_ps(c.x - b.x),
            _mm256_set1_ps(c.y - b.y),
            _mm256_set1_ps(a.x - c.x),
            _mm256_set1_ps(a.y - c.y),
        );
        for y in y.max(y0)..yy.min(y0 + h) {
            let fy = _mm256_set1_ps(y as f32);
            let yu =
                j.y.map(|p| _mm256_mul_ps(du_x, _mm256_sub_ps(_mm256_add_ps(fy, p), by)));
            let yv =
                j.y.map(|p| _mm256_mul_ps(dv_x, _mm256_sub_ps(_mm256_add_ps(fy, p), cy)));
            for x in x.max(x0)..xx.min(x0 + w) {
                let idx = ((y - y0) * w + x - x0) * 25;
                let fx = _mm256_set1_ps(x as f32);
                for p in 0..4 {
                    let px = _mm256_add_ps(fx, j.x[p]);
                    let u = _mm256_mul_ps(
                        _mm256_sub_ps(yu[p], _mm256_mul_ps(du_y, _mm256_sub_ps(px, bx))),
                        r,
                    );
                    let v = _mm256_mul_ps(
                        _mm256_sub_ps(yv[p], _mm256_mul_ps(dv_y, _mm256_sub_ps(px, cx))),
                        r,
                    );
                    let q = _mm256_sub_ps(_mm256_sub_ps(one, u), v);
                    let m = _mm256_and_ps(
                        _mm256_cmp_ps::<_CMP_GE_OQ>(q, eps),
                        _mm256_and_ps(
                            _mm256_cmp_ps::<_CMP_GE_OQ>(u, eps),
                            _mm256_cmp_ps::<_CMP_GE_OQ>(v, eps),
                        ),
                    );
                    let mut bits = _mm256_movemask_ps(m) as u32 & if p == 3 { 1 } else { 255 };
                    if bits == 0 {
                        continue;
                    }
                    let inv = _mm256_add_ps(
                        _mm256_add_ps(_mm256_mul_ps(u, az), _mm256_mul_ps(v, bz)),
                        _mm256_mul_ps(q, cz),
                    );
                    let mut us = [0.; 8];
                    let mut vs = [0.; 8];
                    let mut zs = [0.; 8];
                    _mm256_storeu_ps(us.as_mut_ptr(), u);
                    _mm256_storeu_ps(vs.as_mut_ptr(), v);
                    _mm256_storeu_ps(zs.as_mut_ptr(), inv);
                    while bits != 0 {
                        let k = bits.trailing_zeros() as usize;
                        bits &= bits - 1;
                        let h = &mut hits[idx + p * 8 + k];
                        let inv = zs[k];
                        if inv > h.inv {
                            let (u, v) = (us[k], vs[k]);
                            if let Alpha::Mask(cutoff) = mat.alpha {
                                let at = interpolate(tr, u, v, inv);
                                let alpha = mat.base.w
                                    * at.c.w
                                    * mat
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
    }
    hits
}
#[inline]
fn interpolate(tri: &Tri, u: f32, v: f32, inv: f32) -> Vary {
    let w = 1. - u - v;
    let w0 = u * tri.pos[0].z / inv;
    let w1 = v * tri.pos[1].z / inv;
    let w2 = w * tri.pos[2].z / inv;
    let [a, b, c] = tri.attr;
    Vary {
        xyz: a.xyz * w0 + b.xyz * w1 + c.xyz * w2,
        n: a.n * w0 + b.n * w1 + c.n * w2,
        t: a.t * w0 + b.t * w1 + c.t * w2,
        uv: a.uv * w0 + b.uv * w1 + c.uv * w2,
        c: a.c * w0 + b.c * w1 + c.c * w2,
        eye: Vec3::ZERO,
    }
}
#[inline]
fn srgb(x: f32) -> f32 {
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}
// The source channels are bytes at every mip level. Preserve the scalar
// transfer function (including f32 rounding) while evaluating it just 256 times.
/// Diagnostic control for the minification work: `TRAMAVELO_TEXTURE_LEVEL0=1`
/// samples base colour at level 0, which is what the engine did before the
/// linear-light colour chain existed.
static LEVEL0_TEXTURES: LazyLock<bool> =
    LazyLock::new(|| std::env::var_os("TRAMAVELO_TEXTURE_LEVEL0").is_some_and(|v| v != "0"));
static SRGB_BYTE: LazyLock<[f32; 256]> =
    LazyLock::new(|| std::array::from_fn(|byte| srgb(byte as f32 * (1. / 255.))));
#[inline]
fn to_srgb(x: f32) -> f32 {
    if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    }
}
fn tex(img: &Texels, s: Sampler, uv: Vec2, color: bool) -> Vec4 {
    tex_level::<false>(img, s, uv, color, 0)
}
fn tex_level<const FAST: bool>(
    img: &Texels,
    s: Sampler,
    uv: Vec2,
    color: bool,
    lod: usize,
) -> Vec4 {
    let chain = if color {
        img.color_mips.as_ref().unwrap_or(&img.mips)
    } else {
        &img.mips
    };
    let (w, h, rgba) = if lod == 0 {
        (img.w, img.h, &img.rgba)
    } else {
        let m = &chain[(lod - 1).min(chain.len() - 1)];
        (m.w, m.h, &m.rgba)
    };
    TextureTaps::new::<FAST>(s, uv, w, h).sample(rgba, color)
}

#[derive(Clone, Copy)]
enum TextureTaps {
    Nearest(usize),
    Linear {
        indices: [usize; 4],
        dx: f32,
        dy: f32,
    },
}
impl TextureTaps {
    #[inline]
    fn new<const FAST: bool>(s: Sampler, uv: Vec2, w: usize, h: usize) -> Self {
        let z = uv * s.scale;
        let uv = if FAST && s.rotation == 0.0 {
            z + s.offset
        } else {
            let (sin, cos) = s.rotation.sin_cos();
            Vec2::new(z.x * cos - z.y * sin, z.x * sin + z.y * cos) + s.offset
        };
        let wrap = |t: i32, n: i32, m: Wrap| match m {
            Wrap::Clamp => t.clamp(0, n - 1),
            Wrap::Repeat if (n as u32).is_power_of_two() => t & (n - 1),
            Wrap::Repeat => t.rem_euclid(n),
            Wrap::Mirror => {
                let q = t.rem_euclid(n * 2);
                q.min(2 * n - 1 - q)
            }
        };
        let px = uv.x * w as f32;
        let py = uv.y * h as f32;
        if !s.linear {
            let x = wrap(px.floor() as i32, w as i32, s.u) as usize;
            let y = wrap(py.floor() as i32, h as i32, s.v) as usize;
            return Self::Nearest(y * w + x);
        }
        let x = px - 0.5;
        let y = py - 0.5;
        let a = x.floor() as i32;
        let b = y.floor() as i32;
        let x0 = wrap(a, w as i32, s.u) as usize;
        let x1 = wrap(a + 1, w as i32, s.u) as usize;
        let row0 = wrap(b, h as i32, s.v) as usize * w;
        let row1 = wrap(b + 1, h as i32, s.v) as usize * w;
        Self::Linear {
            indices: [row0 + x0, row0 + x1, row1 + x0, row1 + x1],
            dx: x - a as f32,
            dy: y - b as f32,
        }
    }
    #[inline]
    fn sample(self, rgba: &[[u8; 4]], color: bool) -> Vec4 {
        let srgb = color.then(|| &*SRGB_BYTE);
        let at = |i: usize| {
            let [r, g, b, a] = rgba[i];
            if let Some(table) = srgb {
                Vec4::new(
                    table[r as usize],
                    table[g as usize],
                    table[b as usize],
                    a as f32 * (1. / 255.),
                )
            } else {
                Vec4::new(r as f32, g as f32, b as f32, a as f32) * (1. / 255.)
            }
        };
        match self {
            Self::Nearest(i) => at(i),
            Self::Linear {
                indices: [a, b, c, d],
                dx,
                dy,
            } => at(a).lerp(at(b), dx).lerp(at(c).lerp(at(d), dx), dy),
        }
    }
}

// Only images sampled through identical UV/filter/wrap math can share a footprint.
fn same_sampler_coordinates(a: Sampler, b: Sampler) -> bool {
    a.linear == b.linear
        && std::mem::discriminant(&a.u) == std::mem::discriminant(&b.u)
        && std::mem::discriminant(&a.v) == std::mem::discriminant(&b.v)
        && a.scale.to_array().map(f32::to_bits) == b.scale.to_array().map(f32::to_bits)
        && a.offset.to_array().map(f32::to_bits) == b.offset.to_array().map(f32::to_bits)
        && a.rotation.to_bits() == b.rotation.to_bits()
}
fn same_texture_lookup(a: Sampler, b: Sampler) -> bool {
    a.image == b.image && same_sampler_coordinates(a, b)
}

struct MaterialLookups {
    base_orm_taps: bool,
    base_emission_value: bool,
    packed_orm_ao: bool,
}
impl MaterialLookups {
    fn for_material(images: &[Texels], m: &Material) -> Self {
        let base_orm_taps = match (m.base_map, m.orm_map) {
            (Some(base), Some(orm)) if same_sampler_coordinates(base, orm) => {
                let (a, b) = (&images[base.image], &images[orm.image]);
                (a.w, a.h) == (b.w, b.h)
            }
            _ => false,
        };
        Self {
            base_orm_taps,
            base_emission_value: matches!((m.base_map, m.emissive_map), (Some(a), Some(b)) if same_texture_lookup(a, b)),
            packed_orm_ao: matches!((m.orm_map, m.ao_map), (Some(a), Some((b, _))) if same_texture_lookup(a, b)),
        }
    }
}

/// Screen-space size of one texel in uv units, from the triangle's uv gradient.
fn uv_footprint(img: &Texels, s: Sampler, uv: Vec2, t: &Tri, inv: f32) -> f32 {
    let [a, b, c] = t.pos;
    let d0 = Vec2::new(b.y - c.y, c.x - b.x) * t.area;
    let d1 = Vec2::new(c.y - a.y, a.x - c.x) * t.area;
    let d2 = -d0 - d1;
    let [u0, u1, u2] = t.attr.map(|v| v.uv - uv);
    let px = (u0 * (d0.x * a.z) + u1 * (d1.x * b.z) + u2 * (d2.x * c.z)) / inv;
    let py = (u0 * (d0.y * a.z) + u1 * (d1.y * b.z) + u2 * (d2.y * c.z)) / inv;
    let uvsize = Vec2::new(img.w as f32, img.h as f32) * s.scale.abs();
    (px * uvsize)
        .length_squared()
        .max((py * uvsize).length_squared())
}

/// Base colour under minification, with the level chosen from the footprint
/// and blended between levels. Colour is filtered in linear light, so a mip
/// average does not darken a mixed edge the way a byte average does.
fn base_tex<const FAST: bool>(img: &Texels, s: Sampler, uv: Vec2, t: &Tri, inv: f32) -> Vec4 {
    let footprint = uv_footprint(img, s, uv, t, inv);
    let levels = img.color_mips.as_ref().map(|c| c.len()).unwrap_or(img.mips.len());
    if FAST && footprint <= 0.5 {
        return tex_level::<FAST>(img, s, uv, true, 0);
    }
    let lod = (0.5 * footprint.max(1e-7).log2() + 0.28).clamp(0., levels as f32);
    let i = lod as usize;
    let first = tex_level::<FAST>(img, s, uv, true, i);
    if i >= levels || lod.fract() < 0.04 {
        return first;
    }
    first.lerp(tex_level::<FAST>(img, s, uv, true, i + 1), lod.fract())
}

fn normal_tex<const FAST: bool>(img: &Texels, s: Sampler, uv: Vec2, t: &Tri, inv: f32) -> Vec3 {
    let footprint = uv_footprint(img, s, uv, t, inv);
    // log2(0.5) gives -1, so all smaller footprints already clamp to exactly zero.
    if FAST && footprint <= 0.5 {
        return tex_level::<FAST>(img, s, uv, false, 0).truncate();
    }
    let lod = (0.5 * footprint.max(1e-7).log2() + 0.28).clamp(0., img.mips.len() as f32);
    let i = lod as usize;
    let first = tex_level::<FAST>(img, s, uv, false, i);
    if i >= img.mips.len() || lod.fract() < 0.04 {
        return first.truncate();
    }
    first
        .lerp(tex_level::<FAST>(img, s, uv, false, i + 1), lod.fract())
        .truncate()
}

fn film(c: Vec3) -> Vec3 {
    // Gentle, neutral highlight compression; distinct from Blender AgX.
    let c = c.max(Vec3::ZERO);
    let peak = c.max_element();
    let start = 0.67;
    let curve = if peak > start {
        1. - (1. - start) * (1. - start) / (peak + 1. - 2. * start)
    } else {
        peak
    };
    let c = c * (curve / peak.max(1e-8));
    let sat = if peak > 0.85 {
        ((peak - 0.85) / (peak + 0.6)) * 0.72
    } else {
        0.
    };
    c.lerp(Vec3::splat(curve), sat)
}
fn direct(base: Vec3, metal: f32, rough: f32, n: Vec3, v: Vec3, l: Vec3, r: Vec3) -> Vec3 {
    let ndl = n.dot(l).max(0.);
    if ndl < 1e-6 {
        return Vec3::ZERO;
    }
    let h = (l + v).normalize_or_zero();
    let ndv = n.dot(v).max(0.001);
    let ndh = n.dot(h).max(0.);
    let voh = v.dot(h).max(0.);
    let f0 = Vec3::splat(0.04).lerp(base, metal);
    let fm = 1. - voh;
    let ss = fm * fm;
    let f = f0 + (Vec3::ONE - f0) * (ss * ss * fm);
    let a = rough.clamp(0.09, 1.).powi(2);
    let a2 = a * a;
    let d0 = ndh * ndh * (a2 - 1.) + 1.;
    let d = a2 / (std::f32::consts::PI * d0 * d0).max(1e-6);
    let k = (rough + 1.) * (rough + 1.) * 0.125;
    let g = ndv / (ndv * (1. - k) + k) * ndl / (ndl * (1. - k) + k);
    (base * (Vec3::ONE - f) * (1. - metal) * (1. / std::f32::consts::PI)
        + f * (d * g / (4. * ndl * ndv).max(1e-5)))
        * r
        * ndl
}
#[derive(Clone, Copy)]
struct Terms {
    f0: Vec3,
    ndv: f32,
    a2: f32,
    k: f32,
}
impl Terms {
    fn new(base: Vec3, metal: f32, rough: f32, n: Vec3, v: Vec3) -> Self {
        let a = rough.clamp(0.09, 1.).powi(2);
        Self {
            f0: Vec3::splat(0.04).lerp(base, metal),
            ndv: n.dot(v).max(0.001),
            a2: a * a,
            k: (rough + 1.) * (rough + 1.) * 0.125,
        }
    }
}
#[inline(always)]
fn direct_fast(base: Vec3, metal: f32, n: Vec3, v: Vec3, l: Vec3, r: Vec3, t: Terms) -> Vec3 {
    let ndl = n.dot(l).max(0.);
    if ndl < 1e-6 {
        return Vec3::ZERO;
    }
    let h = (l + v).normalize_or_zero();
    let ndh = n.dot(h).max(0.);
    let voh = v.dot(h).max(0.);
    let fm = 1. - voh;
    let ss = fm * fm;
    let f = t.f0 + (Vec3::ONE - t.f0) * (ss * ss * fm);
    let d0 = ndh * ndh * (t.a2 - 1.) + 1.;
    let d = t.a2 / (std::f32::consts::PI * d0 * d0).max(1e-6);
    let g = t.ndv / (t.ndv * (1. - t.k) + t.k) * ndl / (ndl * (1. - t.k) + t.k);
    (base * (Vec3::ONE - f) * (1. - metal) * (1. / std::f32::consts::PI)
        + f * (d * g / (4. * ndl * t.ndv).max(1e-5)))
        * r
        * ndl
}

struct MaterialChannels {
    color: Vec3,
    metal: f32,
    rough: f32,
    occlusion: f32,
    emission: Vec3,
}

#[inline]
fn material_channels(
    asset: &Asset,
    lit: &Lit,
    m: &Material,
    index: usize,
    uv: Vec2,
    color: Vec4,
    tri: &Tri,
    inv: f32,
) -> MaterialChannels {
    let lookups = &lit.material_lookups[index];
    // A minified opaque base colour reads the linear-light chain; everything
    // else keeps the combined fetch and the byte-averaged levels it uses now.
    let minified = m.base_map.filter(|s| {
        !*LEVEL0_TEXTURES
            && matches!(m.alpha, Alpha::Opaque)
            && uv_footprint(&asset.images[s.image], *s, uv, tri, inv) > 0.5
    });
    if let Some(s) = minified {
        let base_texel = base_tex::<false>(&asset.images[s.image], s, uv, tri, inv);
        let orm = m
            .orm_map
            .map(|o| tex(&asset.images[o.image], o, uv, false))
            .unwrap_or(Vec4::ONE);
        let color = (m.base * color * base_texel).truncate();
        let occlusion = m
            .ao_map
            .map(|(a, k)| {
                let ao = if lookups.packed_orm_ao {
                    orm.x
                } else {
                    tex(&asset.images[a.image], a, uv, false).x
                };
                1. - (1. - ao) * k
            })
            .unwrap_or(1.);
        let emission = m.emissive
            * if lookups.base_emission_value {
                base_texel.truncate()
            } else {
                m.emissive_map
                    .map(|e| tex(&asset.images[e.image], e, uv, true).truncate())
                    .unwrap_or(Vec3::ONE)
            };
        return MaterialChannels {
            color,
            metal: m.metal * orm.z,
            rough: m.rough * orm.y,
            occlusion,
            emission,
        };
    }
    let (base_texel, orm) = match (m.base_map, m.orm_map) {
        (Some(base), Some(orm)) if lookups.base_orm_taps => {
            let (a, b) = (&asset.images[base.image], &asset.images[orm.image]);
            let taps = TextureTaps::new::<false>(base, uv, a.w, a.h);
            (taps.sample(&a.rgba, true), taps.sample(&b.rgba, false))
        }
        (base, orm) => (
            base.map(|s| tex(&asset.images[s.image], s, uv, true))
                .unwrap_or(Vec4::ONE),
            orm.map(|s| tex(&asset.images[s.image], s, uv, false))
                .unwrap_or(Vec4::ONE),
        ),
    };
    let base = if m.base_map.is_some() {
        (m.base * color) * base_texel
    } else {
        m.base * color
    };
    let metal = m.metal * orm.z;
    let rough = m.rough * orm.y;
    let occlusion = m
        .ao_map
        .map(|(s, k)| {
            let ao = if lookups.packed_orm_ao {
                orm.x
            } else {
                tex(&asset.images[s.image], s, uv, false).x
            };
            1. - (1. - ao) * k
        })
        .unwrap_or(1.);
    let color = base.truncate();
    let emission = m.emissive
        * if lookups.base_emission_value {
            base_texel.truncate()
        } else {
            m.emissive_map
                .map(|s| tex(&asset.images[s.image], s, uv, true).truncate())
                .unwrap_or(Vec3::ONE)
        };
    MaterialChannels {
        color,
        metal,
        rough,
        occlusion,
        emission,
    }
}

fn shade<const FAST: bool>(
    asset: &Asset,
    lit: &Lit,
    m: &Material,
    a: Vary,
    eye: Vec3,
    exposure: f32,
    tri: &Tri,
    inv: f32,
) -> Vec3 {
    let MaterialChannels {
        color,
        metal,
        rough,
        occlusion,
        emission,
    } = material_channels(asset, lit, m, tri.mat, a.uv, a.c, tri, inv);
    let mut normal = a.n.normalize_or_zero();
    let v = (eye - a.xyz).normalize_or_zero();
    if m.double && normal.dot(v) < 0. {
        normal = -normal;
    }
    // Bias the shadow lookup along the normal the surface is actually shaded
    // with. A face normal is piecewise constant, so on a curved mesh the bias
    // jumps from triangle to triangle and leaves blotches on the surface.
    let geom = if normal.length_squared() > 0.25 {
        normal
    } else {
        tri.normal
    };
    if let Some((s, scale)) = m.normal_map {
        let t = (a.t.truncate() - normal * normal.dot(a.t.truncate())).normalize_or_zero();
        let b = normal.cross(t) * a.t.w.signum();
        let map = normal_tex::<FAST>(&asset.images[s.image], s, a.uv, tri, inv) * 2. - Vec3::ONE;
        normal = (t * (map.x * scale) + b * (map.y * scale) + normal * map.z).normalize_or_zero();
    }
    let ambient = match lit.hemispheric {
        Some(h) => {
            // Diffuse comes from the hemisphere the normal faces; the specular
            // lobe reflects the view and fades with roughness, which is what
            // separates a polished metal from a rough one under ambient light.
            let reflected = (normal * 2. * normal.dot(v) - v).normalize_or_zero();
            h.at(normal) * h.diffuse * (1. - metal)
                + h.at(reflected) * h.specular * (1. - rough).powi(2) * (0.15 + 0.85 * metal)
        }
        None => lit.ambient,
    };
    let mut light = color * ambient * occlusion * (1. - 0.5 * metal);
    let terms = if FAST {
        Some(Terms::new(color, metal, rough, normal, v))
    } else {
        None
    };
    let brdf = |ray: Vec3, radiance: Vec3| {
        if let Some(t) = terms {
            direct_fast(color, metal, normal, v, ray, radiance, t)
        } else {
            direct(color, metal, rough, normal, v, ray, radiance)
        }
    };
    for (area, points, shadow) in &lit.areas {
        if FAST && points.iter().all(|p| normal.dot(*p - a.xyz) < -0.0001) {
            continue;
        }
        if area.axis.dot(a.xyz - area.center) <= 0.0 {
            continue;
        }
        let common = if shadow.len() == 1 {
            shadow[0].vis(a.xyz, geom)
        } else {
            1.
        };
        if common <= 0. {
            continue;
        }
        for (i, p) in points.iter().enumerate() {
            let ray = *p - a.xyz;
            let dist = ray.length_squared();
            let l = ray * dist.max(1e-8).sqrt().recip();
            let facing = area.axis.dot(-l).max(0.);
            if facing <= 0. || normal.dot(l) <= 0. {
                continue;
            }
            let visibility = if shadow.len() > 1 {
                shadow[i % shadow.len()].vis(a.xyz, geom)
            } else {
                common
            };
            if visibility <= 0. {
                continue;
            }
            // Rectangle/disk point quadrature of a one-sided cosine emitter.
            let intensity =
                area.power * facing * visibility / (4. * std::f32::consts::PI * (dist + 0.18));
            light += brdf(l, area.color * intensity);
        }
    }
    for (l, p, axis) in &lit.punt {
        let d = *p - a.xyz;
        let r = d.length_squared();
        let ray = if matches!(l.kind, LightKind::Directional) {
            -*axis
        } else {
            d.normalize_or_zero()
        };
        let fall = if matches!(l.kind, LightKind::Directional) {
            1.
        } else {
            1. / (r + 0.2)
        };
        let cone = if let LightKind::Spot { inner, outer } = l.kind {
            (((-ray).dot(*axis) - outer.cos()) / (inner.cos() - outer.cos()).max(1e-4))
                .clamp(0., 1.)
        } else {
            1.
        };
        let range = l
            .range
            .map(|x| (1. - (r / x / x).powi(2)).clamp(0., 1.))
            .unwrap_or(1.);
        light += brdf(ray, l.color * (l.intensity * 0.019 * fall * cone * range));
    }
    (light + emission) * exposure
}

pub fn frame(
    asset: &Asset,
    pose: &Pose,
    areas: &[Area],
    w: usize,
    h: usize,
    shadow_samples: usize,
    exposure: f32,
) -> R<Vec<u8>> {
    frame_with_look(asset, pose, areas, w, h, shadow_samples, exposure, None)
}
/// Render a CPU shot using the fixed balanced profile for cinematic sequence
/// authoring, independently of the legacy environment-based profile selector.
pub fn frame_balanced(
    asset: &Asset,
    pose: &Pose,
    width: usize,
    height: usize,
    exposure: f32,
) -> R<Vec<u8>> {
    frame_variant::<9, false>(asset, pose, &[], width, height, 2, exposure, None, None)
        .map(|(pixels, _, _)| pixels)
}

pub fn frame_with_look(
    asset: &Asset,
    pose: &Pose,
    areas: &[Area],
    w: usize,
    h: usize,
    shadow_samples: usize,
    exposure: f32,
    reference: Option<&ReferenceLook>,
) -> R<Vec<u8>> {
    frame_with_paths(
        asset,
        pose,
        areas,
        w,
        h,
        shadow_samples,
        exposure,
        reference,
    )
    .map(|(rgb, _)| rgb)
}

#[derive(Clone, Copy, Debug)]
pub struct RenderPaths {
    /// Opaque/masked main-view coverage, excluding shadow maps and BLEND.
    pub visibility: &'static str,
    /// Main opaque/masked shading plan. Some samples may still use scalar.
    pub shading: &'static str,
    /// A scalar transparency pass is configured if the asset declares BLEND.
    pub transparency: Option<&'static str>,
    /// Tiles with primary opaque visibility dispatched to Vulkan.
    pub gpu_tiles: usize,
    /// Tiles rasterized on the CPU because they contain alpha-mask geometry.
    pub mask_cpu_tiles: usize,
}

pub fn frame_with_paths(
    asset: &Asset,
    pose: &Pose,
    areas: &[Area],
    w: usize,
    h: usize,
    shadow_samples: usize,
    exposure: f32,
    reference: Option<&ReferenceLook>,
) -> R<(Vec<u8>, RenderPaths)> {
    let (rgb, paths, _) = frame_dispatch(
        asset,
        pose,
        areas,
        w,
        h,
        shadow_samples,
        exposure,
        reference,
    )?;
    Ok((rgb, paths))
}

/// Render a frame and keep the linear depth of every pixel.
///
/// Depth is what a post pass needs: depth of field, fog, or anything that has
/// to know how far a pixel is. The background comes back as infinity.
/// Render one frame at an explicit coverage-sample count, so a caller can offer
/// a quality selector without the environment variable the CLI uses.
pub fn frame_with_quality(
    asset: &Asset,
    pose: &Pose,
    areas: &[Area],
    w: usize,
    h: usize,
    shadow_samples: usize,
    exposure: f32,
    reference: Option<&ReferenceLook>,
    coverage_samples: usize,
) -> R<(Vec<u8>, RenderPaths)> {
    let (rgb, paths, _) = match coverage_samples {
        4 => frame_variant::<4, false>(asset, pose, areas, w, h, shadow_samples, exposure, reference, None),
        9 => frame_variant::<9, false>(asset, pose, areas, w, h, shadow_samples, exposure, reference, None),
        25 => frame_variant::<25, false>(asset, pose, areas, w, h, shadow_samples, exposure, reference, None),
        _ => return Err("supported coverage counts: 4, 9 or 25".into()),
    }?;
    Ok((rgb, paths))
}

pub fn frame_with_depth(
    asset: &Asset,
    pose: &Pose,
    areas: &[Area],
    w: usize,
    h: usize,
    shadow_samples: usize,
    exposure: f32,
    reference: Option<&ReferenceLook>,
) -> R<(Vec<u8>, Vec<f32>)> {
    let (rgb, _, depth) = frame_dispatch(
        asset,
        pose,
        areas,
        w,
        h,
        shadow_samples,
        exposure,
        reference,
    )?;
    Ok((rgb, depth))
}

fn frame_dispatch(
    asset: &Asset,
    pose: &Pose,
    areas: &[Area],
    w: usize,
    h: usize,
    shadow_samples: usize,
    exposure: f32,
    reference: Option<&ReferenceLook>,
) -> R<(Vec<u8>, RenderPaths, Vec<f32>)> {
    let spp = std::env::var("AXIOM_SPP")
        .ok()
        .and_then(|v| v.parse::<usize>().ok())
        .unwrap_or(4);
    let fast = std::env::var_os("AXIOM_EXACT_FAST").is_some_and(|v| v == "1");
    match (spp, fast) {
        (4, false) => frame_variant::<4, false>(
            asset,
            pose,
            areas,
            w,
            h,
            shadow_samples,
            exposure,
            reference,
            None,
        ),
        (4, true) => frame_variant::<4, true>(
            asset,
            pose,
            areas,
            w,
            h,
            shadow_samples,
            exposure,
            reference,
            None,
        ),
        (9, false) => frame_variant::<9, false>(
            asset,
            pose,
            areas,
            w,
            h,
            shadow_samples,
            exposure,
            reference,
            None,
        ),
        (9, true) => frame_variant::<9, true>(
            asset,
            pose,
            areas,
            w,
            h,
            shadow_samples,
            exposure,
            reference,
            None,
        ),
        (25, false) => frame_variant::<25, false>(
            asset,
            pose,
            areas,
            w,
            h,
            shadow_samples,
            exposure,
            reference,
            None,
        ),
        (25, true) => frame_variant::<25, true>(
            asset,
            pose,
            areas,
            w,
            h,
            shadow_samples,
            exposure,
            reference,
            None,
        ),
        _ => Err("supported coverage counts: 4, 9 or 25".into()),
    }
}
/// Render opaque visibility with an experimental Vulkan adapter and run the
/// existing CPU lighting, shadows, masked tiles and transparency unchanged.
pub fn frame_with_gpu(
    gpu: &GpuRenderer,
    asset: &Asset,
    pose: &Pose,
    areas: &[Area],
    w: usize,
    h: usize,
    shadow_samples: usize,
    exposure: f32,
    reference: Option<&ReferenceLook>,
    spp: usize,
) -> R<(Vec<u8>, RenderPaths)> {
    if !(16..=3840).contains(&w) || !(16..=3840).contains(&h) || w * h > 8_300_000 {
        return Err("GPU output resolution outside size/pixel limit".into());
    }
    match spp {
        4 => frame_variant::<4, false>(
            asset,
            pose,
            areas,
            w,
            h,
            shadow_samples,
            exposure,
            reference,
            Some(gpu),
        )
        .map(|(rgb, paths, _)| (rgb, paths)),
        9 => frame_variant::<9, false>(
            asset,
            pose,
            areas,
            w,
            h,
            shadow_samples,
            exposure,
            reference,
            Some(gpu),
        )
        .map(|(rgb, paths, _)| (rgb, paths)),
        25 => frame_variant::<25, false>(
            asset,
            pose,
            areas,
            w,
            h,
            shadow_samples,
            exposure,
            reference,
            Some(gpu),
        )
        .map(|(rgb, paths, _)| (rgb, paths)),
        _ => Err("supported coverage counts: 4, 9 or 25".into()),
    }
}
fn frame_variant<const N: usize, const FAST: bool>(
    asset: &Asset,
    pose: &Pose,
    areas: &[Area],
    w: usize,
    h: usize,
    shadow_samples: usize,
    exposure: f32,
    reference: Option<&ReferenceLook>,
    gpu: Option<&GpuRenderer>,
) -> R<(Vec<u8>, RenderPaths, Vec<f32>)> {
    let has_blend = asset
        .materials
        .iter()
        .any(|m| matches!(m.alpha, Alpha::Blend));
    let (_, camera, mat) = pose.cameras.first().ok_or("no camera exported in scene")?;
    let Projection::Perspective {
        yfov,
        aspect,
        near,
        far,
    } = *camera
    else {
        return Err("only perspective render cameras supported".into());
    };
    if aspect.is_some_and(|a| (a - w as f32 / h as f32).abs() > 0.02) {
        return Err("output aspect does not match export camera".into());
    }
    let begin = Instant::now();
    let view = View::new(*mat, w, h, yfov, near, far.unwrap_or(10000.));
    let tris = geometry(&view, pose, asset, false);
    let geometry_done = Instant::now();
    let exposure = exposure * reference.map(|r| r.exposure).unwrap_or(1.0);
    let lut = reference.and_then(|x| x.lut.as_ref());
    let lights = Lit::new(pose, asset, areas, shadow_samples, reference);
    let lights_done = Instant::now();
    let b = Binner::new(&tris, w, h);
    let eye = view.world.w_axis.truncate();
    let profile = std::env::var_os("AXIOM_PROFILE").is_some();
    let visibility = if gpu.is_some() {
        VisibilityPath::Scalar
    } else {
        VisibilityPath::detect::<N>()
    };
    #[cfg(feature = "gpu")]
    let gpu_frame = gpu
        .map(|device| gpu::GpuFrame::<N>::new(device, &view, &tris, &b, asset))
        .transpose()?;
    #[cfg(feature = "gpu")]
    let (gpu_tiles, mask_cpu_tiles) = gpu_frame
        .as_ref()
        .map(|frame| {
            use gpu::TileKind::*;
            (
                frame.kinds.iter().filter(|k| **k == OpaqueGpu).count(),
                frame.kinds.iter().filter(|k| **k == MaskCpu).count(),
            )
        })
        .unwrap_or_default();
    #[cfg(not(feature = "gpu"))]
    let (gpu_tiles, mask_cpu_tiles) = (0, 0);
    #[cfg(target_arch = "x86_64")]
    let shade_packet = FAST
        && N == 25
        && std::env::var_os("AXIOM_SHADE_PACKET").is_some_and(|v| v == "1")
        && packet::eligible(&lights);
    #[cfg(target_arch = "x86_64")]
    let tile_batch = shade_packet && std::env::var_os("AXIOM_BATCH_TILE").is_some_and(|v| v == "1");
    #[cfg(target_arch = "x86_64")]
    let tile_batch16 = FAST
        && N == 25
        && std::env::var_os("AXIOM_BATCH16").is_some_and(|v| v == "1")
        && packet16::eligible(&lights);
    #[cfg(target_arch = "x86_64")]
    let shading = if tile_batch16 {
        "avx512_tile"
    } else if tile_batch {
        "avx2_tile"
    } else if shade_packet {
        "avx2_edges"
    } else {
        "scalar"
    };
    #[cfg(not(target_arch = "x86_64"))]
    let shading = "scalar";
    let paths = RenderPaths {
        visibility: match (gpu_tiles, mask_cpu_tiles) {
            (0, 0) => visibility.name(),
            (0, _) => "scalar-mask",
            (_, 0) => "gpu-vulkan",
            (_, _) => "gpu-vulkan+scalar-mask",
        },
        shading,
        gpu_tiles,
        mask_cpu_tiles,
        transparency: has_blend.then_some("scalar"),
    };
    if profile {
        eprintln!(
            "profile_backend visibility={} shading={}",
            paths.visibility, paths.shading
        );
    }
    if profile && has_blend {
        eprintln!("profile_transparency visibility=scalar shading=scalar sort=per_sample");
    }
    let histogram = std::env::var_os("AXIOM_COUNTS").is_some_and(|v| v == "1");
    let process_tile = |i: usize, ids: &[usize], gpu_ids: Option<&[u32]>| -> Result<_, String> {
        let vt = profile.then(Instant::now);
        let opaque_ids: Vec<_> = if has_blend {
            ids.iter()
                .copied()
                .filter(|&id| !matches!(asset.materials[tris[id].mat].alpha, Alpha::Blend))
                .collect()
        } else {
            Vec::new()
        };
        let depth_ids = if has_blend { &opaque_ids[..] } else { &ids[..] };
        #[cfg(feature = "gpu")]
        let hits = if let Some(winners) = gpu_ids {
            gpu::hits_from_ids::<N>(&view, &tris, i, winners)?
        } else {
            visibility.tile::<N>(&view, &tris, i, depth_ids, asset)
        };
        #[cfg(not(feature = "gpu"))]
        let hits = {
            let _ = gpu_ids;
            visibility.tile::<N>(&view, &tris, i, depth_ids, asset)
        };
        let transparent = if has_blend && opaque_ids.len() < ids.len() {
            blend::fragments::<N>(&view, &tris, i, ids, &hits, asset)?
        } else {
            Vec::new()
        };
        let mut next_fragment = 0;
        let sh = profile.then(Instant::now);
        let mut rgb = Vec::with_capacity(hits.len() / N * 3);
        // One linear depth per pixel: the mean of the covered samples, so a
        // silhouette edge reads at the surface it belongs to. No coverage is
        // the background, which is infinitely far for a post pass.
        let mut dep: Vec<f32> = Vec::with_capacity(hits.len() / N);
        let mut counts = [0usize; 6];
        #[cfg(target_arch = "x86_64")]
        let batched = if tile_batch16 {
            Some(unsafe { packet16::shade_tile::<N>(&hits, &tris, asset, &lights, eye, exposure) })
        } else {
            tile_batch.then(|| unsafe {
                packet::shade_tile::<N>(&hits, &tris, asset, &lights, eye, exposure)
            })
        };
        #[cfg(not(target_arch = "x86_64"))]
        let batched: Option<Vec<Vec3>> = None;
        for (pixel, s) in hits.chunks_exact(N).enumerate() {
            if histogram {
                let has = s.iter().filter(|r| r.inv > 0.).count();
                let same = has == N && s.iter().all(|r| r.id == s[0].id);
                let samples = if same { 1 } else { has };
                counts[0] += usize::from(same);
                counts[1] += usize::from(!same && has > 0);
                counts[2] += samples;
                counts[3] += usize::from(has == 0);
                if has > 0 {
                    for a in s.iter().filter(|r| r.inv > 0.).take(samples) {
                        let m = &asset.materials[tris[a.id as usize].mat];
                        counts[4] += usize::from(m.normal_map.is_some());
                        counts[5] += usize::from(m.base_map.is_some());
                    }
                }
            }
            let first = next_fragment;
            while transparent
                .get(next_fragment)
                .is_some_and(|f| f.slot < (pixel + 1) * N)
            {
                next_fragment += 1;
            }
            let color = if next_fragment > first {
                let shared = if s[0].inv > 0. && s.iter().all(|h| h.inv > 0. && h.id == s[0].id) {
                    batched.as_ref().map(|c| c[pixel])
                } else {
                    None
                };
                blend::composite::<N, FAST>(
                    pixel * N,
                    s,
                    &transparent[first..next_fragment],
                    shared,
                    &tris,
                    asset,
                    &lights,
                    eye,
                    exposure,
                )
            } else if let Some(c) = &batched {
                c[pixel]
            } else if s[0].inv > 0. && s.iter().all(|r| r.inv > 0. && r.id == s[0].id) {
                // Interior color is shaded at the mean of the covered subsamples once.
                let tr = &tris[s[0].id as usize];
                let mut u = 0.;
                let mut v = 0.;
                let mut inv = 0.;
                for q in s {
                    u += q.u;
                    v += q.v;
                    inv += q.inv;
                }
                shade::<FAST>(
                    asset,
                    &lights,
                    &asset.materials[tr.mat],
                    interpolate(
                        tr,
                        u * (1. / N as f32),
                        v * (1. / N as f32),
                        inv * (1. / N as f32),
                    ),
                    eye,
                    exposure,
                    tr,
                    inv * (1. / N as f32),
                )
            } else {
                let mut c = Vec3::ZERO;
                #[cfg(target_arch = "x86_64")]
                if shade_packet {
                    for batch in s.chunks(8) {
                        if batch.len() == 8 {
                            // SAFETY: feature and subset checked once at frame setup.
                            let colored = unsafe {
                                packet::shade8(batch, &tris, asset, &lights, eye, exposure)
                            };
                            for color in colored {
                                c += color;
                            }
                        } else {
                            for q in batch {
                                if q.inv > 0. {
                                    let tr = &tris[q.id as usize];
                                    c += shade::<FAST>(
                                        asset,
                                        &lights,
                                        &asset.materials[tr.mat],
                                        interpolate(tr, q.u, q.v, q.inv),
                                        eye,
                                        exposure,
                                        tr,
                                        q.inv,
                                    );
                                } else {
                                    c += BACKGROUND;
                                }
                            }
                        }
                    }
                } else {
                    for q in s {
                        if q.inv > 0. {
                            let tr = &tris[q.id as usize];
                            c += shade::<FAST>(
                                asset,
                                &lights,
                                &asset.materials[tr.mat],
                                interpolate(tr, q.u, q.v, q.inv),
                                eye,
                                exposure,
                                tr,
                                q.inv,
                            );
                        } else {
                            c += BACKGROUND;
                        }
                    }
                }
                #[cfg(not(target_arch = "x86_64"))]
                for q in s {
                    if q.inv > 0. {
                        let tr = &tris[q.id as usize];
                        c += shade::<FAST>(
                            asset,
                            &lights,
                            &asset.materials[tr.mat],
                            interpolate(tr, q.u, q.v, q.inv),
                            eye,
                            exposure,
                            tr,
                            q.inv,
                        );
                    } else {
                        c += BACKGROUND;
                    }
                }
                c * (1. / N as f32)
            };
            let mut inv_sum = 0.;
            let mut covered = 0u32;
            for q in s {
                if q.inv > 0. {
                    inv_sum += q.inv;
                    covered += 1;
                }
            }
            dep.push(if covered == 0 || inv_sum <= 0. {
                f32::INFINITY
            } else {
                covered as f32 / inv_sum
            });
            let display = if let Some(lut) = lut {
                lut.map(color)
            } else {
                let c = film(color);
                Vec3::new(
                    to_srgb(c.x.clamp(0., 1.)),
                    to_srgb(c.y.clamp(0., 1.)),
                    to_srgb(c.z.clamp(0., 1.)),
                )
            };
            for x in display.to_array() {
                rgb.push((x.clamp(0., 1.) * 255. + 0.5) as u8);
            }
        }
        let (v, s) = if let (Some(vt), Some(sh)) = (vt, sh) {
            (
                sh.duration_since(vt).as_secs_f64() * 1000.,
                sh.elapsed().as_secs_f64() * 1000.,
            )
        } else {
            (0., 0.)
        };
        Ok((rgb, dep, v, s, counts))
    };
    let cpu_tiles = || {
        b.list
            .par_iter()
            .enumerate()
            .map(|(i, ids)| process_tile(i, ids, None))
            .collect::<Result<Vec<_>, String>>()
    };
    #[cfg(not(feature = "gpu"))]
    let tiles = cpu_tiles()?;
    #[cfg(feature = "gpu")]
    let tiles = if let Some(frame) = gpu_frame {
        let mut tiles = Vec::with_capacity(b.list.len());
        let mut gpu_ms = 0.;
        let stride = TILE * TILE * N;
        let mut start = 0;
        while start < b.list.len() {
            let end = start + frame.batch_len(start);
            let batch = &b.list[start..end];
            let kinds = &frame.kinds[start..end];
            let begin = Instant::now();
            let winners = if kinds.contains(&gpu::TileKind::OpaqueGpu) {
                Some(frame.dispatch(start, batch.len())?)
            } else {
                None
            };
            gpu_ms += begin.elapsed().as_secs_f64() * 1000.;
            let result: Result<Vec<_>, String> = batch
                .par_iter()
                .enumerate()
                .map(|(i, ids)| {
                    let gpu_ids = match kinds[i] {
                        gpu::TileKind::OpaqueGpu => winners
                            .as_ref()
                            .map(|rows| &rows[i * stride..(i + 1) * stride]),
                        _ => None,
                    };
                    process_tile(start + i, ids, gpu_ids)
                })
                .collect();
            tiles.extend(result?);
            start = end;
        }
        if profile {
            eprintln!("gpu_dispatch_and_readback_ms={gpu_ms:.2} gpu_tiles={gpu_tiles} scalar_mask_tiles={mask_cpu_tiles}");
        }
        tiles
    } else {
        cpu_tiles()?
    };
    let mut out = vec![0; w * h * 3];
    let mut depth = vec![f32::INFINITY; w * h];
    for (i, (t, d, _, _, _)) in tiles.iter().enumerate() {
        blit(i, w, h, 3, t, &mut out);
        blit(i, w, h, 1, d, &mut depth);
    }
    if profile {
        let (v, s) = tiles
            .iter()
            .fold((0., 0.), |(a, b), (_, _, v, s, _)| (a + v, b + s));
        eprintln!("profile_tile_worker_sum_ms triangle_visibility={v:.2} surface_and_srgb={s:.2}");
    }
    if histogram {
        let sums = tiles
            .iter()
            .fold([0usize; 6], |mut totals, (_, _, _, _, add)| {
                for i in 0..6 {
                    totals[i] += add[i];
                }
                totals
            });
        eprintln!("shade_calls={sums:?} [same triangle px, mixed px, shaded locations, empty px, normal map calls, base map calls]");
    }
    if profile {
        eprintln!("camera_visible_triangles={} geometry_ms={:.2} lighting_prep_ms={:.2} visibility_and_surface_ms={:.2} render_ms={:.2}",tris.len(),geometry_done.duration_since(begin).as_secs_f64()*1000.,lights_done.duration_since(geometry_done).as_secs_f64()*1000.,lights_done.elapsed().as_secs_f64()*1000.,begin.elapsed().as_secs_f64()*1000.);
    }
    Ok((out, paths, depth))
}
pub fn save(path: &Path, w: usize, h: usize, rgb: &[u8]) -> R<()> {
    let mut enc = png::Encoder::new(BufWriter::new(File::create(path)?), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgb);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut out = enc.write_header()?;
    out.write_image_data(rgb)?;
    out.finish()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn srgb_lookup_matches_transfer_function_for_every_byte() {
        for (byte, value) in SRGB_BYTE.iter().enumerate() {
            assert_eq!(value.to_bits(), srgb(byte as f32 * (1. / 255.)).to_bits());
        }
    }

    #[test]
    fn material_reuse_keeps_data_and_color_paths_separate() {
        let make_image = |w, h, base| Texels {
            w,
            h,
            rgba: (0..w * h)
                .map(|i| [base + i as u8 * 3, 128, 61, 193])
                .collect(),
            mips: Vec::new(),
            color_mips: None,
        };
        let images = [
            make_image(2, 3, 44),
            make_image(2, 3, 83),
            make_image(3, 2, 74),
        ];
        let base = Sampler {
            image: 0,
            u: Wrap::Mirror,
            v: Wrap::Clamp,
            scale: Vec2::new(0.75, 1.25),
            offset: Vec2::new(0.25, -0.12),
            rotation: 0.23,
            linear: true,
        };
        let orm = Sampler { image: 1, ..base };
        let mut m = Material {
            name: String::new(),
            base: Vec4::ONE,
            base_map: Some(base),
            normal_map: None,
            orm_map: Some(orm),
            ao_map: Some((orm, 0.8)),
            metal: 0.5,
            rough: 0.5,
            alpha: Alpha::Opaque,
            double: false,
            emissive: Vec3::ONE,
            emissive_map: Some(base),
            face_opacity: 1.,
            rim_opacity: 0.,
            rim_falloff: 2.,
        };
        let plan = MaterialLookups::for_material(&images, &m);
        assert!(plan.base_orm_taps && plan.base_emission_value && plan.packed_orm_ao);
        for linear in [true, false] {
            let a = Sampler { linear, ..base };
            let b = Sampler { linear, ..orm };
            for uv in [Vec2::ZERO, Vec2::splat(0.5), Vec2::new(-0.6, 1.3)] {
                let taps = TextureTaps::new::<false>(a, uv, 2, 3);
                assert_eq!(
                    taps.sample(&images[0].rgba, true),
                    tex(&images[0], a, uv, true)
                );
                assert_eq!(
                    taps.sample(&images[1].rgba, false),
                    tex(&images[1], b, uv, false)
                );
                assert_ne!(
                    taps.sample(&images[1].rgba, true),
                    taps.sample(&images[1].rgba, false)
                );
            }
        }
        m.orm_map = Some(Sampler { image: 2, ..orm });
        m.emissive_map = Some(Sampler {
            v: Wrap::Repeat,
            ..base
        });
        let plan = MaterialLookups::for_material(&images, &m);
        assert!(!plan.base_orm_taps && !plan.base_emission_value && !plan.packed_orm_ao);
    }

    #[test]
    fn packed_material_requires_equal_lookup_parameters() {
        let a = Sampler {
            image: 0,
            u: Wrap::Repeat,
            v: Wrap::Clamp,
            scale: Vec2::ONE,
            offset: Vec2::ZERO,
            rotation: 0.,
            linear: true,
        };
        assert!(same_texture_lookup(a, a));
        assert!(!same_texture_lookup(a, Sampler { image: 1, ..a }));
        assert!(!same_texture_lookup(
            a,
            Sampler {
                u: Wrap::Mirror,
                ..a
            }
        ));
        assert!(!same_texture_lookup(
            a,
            Sampler {
                v: Wrap::Repeat,
                ..a
            }
        ));
        assert!(!same_texture_lookup(a, Sampler { linear: false, ..a }));
        assert!(!same_texture_lookup(a, Sampler { rotation: 0.5, ..a }));
        assert!(!same_texture_lookup(
            a,
            Sampler {
                scale: Vec2::splat(2.),
                ..a
            }
        ));
        assert!(!same_texture_lookup(
            a,
            Sampler {
                offset: Vec2::splat(0.1),
                ..a
            }
        ));
    }
}

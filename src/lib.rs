pub mod compatibility;
pub mod motion;
pub mod post;
pub mod presets;
pub mod render;
use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec4};
use gltf::{
    animation::{util::ReadOutputs, Interpolation},
    buffer, image,
    mesh::Mode,
};
use std::{fmt, fs, path::Path};

#[derive(Debug)]
pub struct Error(String);
impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Error {}
fn err(s: impl Into<String>) -> Error {
    Error(s.into())
}

type Result<T> = std::result::Result<T, Error>;
#[derive(Clone, Copy)]
struct Trs {
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
}
impl Trs {
    fn mat(self) -> Mat4 {
        Mat4::from_scale_rotation_translation(self.scale, self.rotation, self.translation)
    }
}
#[derive(Clone, Copy)]
enum Local {
    Matrix(Mat4),
    Trs(Trs),
}
impl Local {
    fn mat(self) -> Mat4 {
        match self {
            Self::Matrix(m) => m,
            Self::Trs(t) => t.mat(),
        }
    }
    fn trs_mut(&mut self) -> Result<&mut Trs> {
        match self {
            Self::Trs(t) => Ok(t),
            Self::Matrix(_) => Err(err("animated matrix transform: use baked TRS")),
        }
    }
}
struct Node {
    local: Local,
    parent: Option<usize>,
    mesh: Option<usize>,
    skin: Option<usize>,
    camera: Option<usize>,
    light: Option<usize>,
    name: String,
}
struct Skin {
    joints: Vec<usize>,
    bind: Vec<Mat4>,
}
#[derive(Clone, Copy)]
pub struct Vertex {
    pub position: Vec3,
    pub normal: Vec3,
    pub uv: Vec2,
    pub color: Vec4,
    pub tangent: Vec4,
    joints: [u16; 4],
    weights: Vec4,
}
pub struct Primitive {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub material: usize,
    skin_data: bool,
}
struct Mesh(Vec<Primitive>);
struct Anim {
    name: String,
    min: f32,
    max: f32,
    channels: Vec<Channel>,
}
struct Channel {
    node: usize,
    times: Vec<f32>,
    values: Values,
    method: Interpolation,
}
enum Values {
    Translation(Vec<Vec3>),
    Rotation(Vec<Vec4>),
    Scale(Vec<Vec3>),
}
#[derive(Clone, Copy, Debug)]
pub enum Projection {
    Perspective {
        yfov: f32,
        aspect: Option<f32>,
        near: f32,
        far: Option<f32>,
    },
    Orthographic {
        xmag: f32,
        ymag: f32,
        near: f32,
        far: f32,
    },
}
#[derive(Clone, Copy, Debug)]
pub enum LightKind {
    Directional,
    Point,
    Spot { inner: f32, outer: f32 },
}
#[derive(Clone, Copy, Debug)]
pub struct Light {
    pub kind: LightKind,
    pub color: Vec3,
    pub intensity: f32,
    pub range: Option<f32>,
}
#[derive(Clone, Copy, Debug)]
pub enum Wrap {
    Clamp,
    Mirror,
    Repeat,
}
#[derive(Clone, Copy, Debug)]
pub struct Sampler {
    pub image: usize,
    pub u: Wrap,
    pub v: Wrap,
    pub scale: Vec2,
    pub offset: Vec2,
    pub rotation: f32,
    pub linear: bool,
}
#[derive(Clone, Copy, Debug)]
pub enum Alpha {
    Opaque,
    Mask(f32),
    Blend,
}
#[derive(Clone, Debug)]
pub struct Material {
    pub name: String,
    pub base: Vec4,
    pub base_map: Option<Sampler>,
    pub normal_map: Option<(Sampler, f32)>,
    pub orm_map: Option<Sampler>,
    pub ao_map: Option<(Sampler, f32)>,
    pub metal: f32,
    pub rough: f32,
    pub alpha: Alpha,
    pub double: bool,
    pub emissive: Vec3,
    pub emissive_map: Option<Sampler>,
    /// Tramavelo extension `TRAMAVELO_rim_opacity`: multiplies the blended
    /// face alpha. 1 (the default) leaves the glTF alpha untouched.
    pub face_opacity: f32,
    /// Alpha added where the surface turns away from the eye, which is how a
    /// stylized glass shell stays clear face-on and opaque at its silhouette.
    /// 0 (the default) is plain glTF blending.
    pub rim_opacity: f32,
    /// Exponent of the rim ramp. Larger keeps the rim inside a thinner band.
    pub rim_falloff: f32,
}
#[derive(Debug)]
pub struct Mip {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<[u8; 4]>,
}
#[derive(Debug)]
pub struct Texels {
    pub w: usize,
    pub h: usize,
    pub rgba: Vec<[u8; 4]>,
    pub mips: Vec<Mip>,
    /// Minification levels for a colour slot, averaged in linear light. A
    /// byte average of sRGB values darkens a mixed edge; this chain does not.
    /// `None` for images that only feed data slots, which stay byte-averaged.
    pub color_mips: Option<Vec<Mip>>,
}
pub struct Asset {
    nodes: Vec<Node>,
    roots: Vec<usize>,
    mesh: Vec<Mesh>,
    skins: Vec<Skin>,
    anims: Vec<Anim>,
    projections: Vec<Projection>,
    lights: Vec<Light>,
    pub materials: Vec<Material>,
    pub images: Vec<Texels>,
}
impl Asset {
    /// Resolve a uniquely named glTF node to its animated world transform.
    pub fn node_world_transform(
        &self,
        pose: &Pose,
        name: &str,
    ) -> std::result::Result<Mat4, Error> {
        if pose.transform.len() != self.nodes.len() {
            return Err(err("pose does not belong to this glTF asset"));
        }
        if name.is_empty() {
            return Err(err("glTF anchor node name must not be empty"));
        }
        let mut found = None;
        for (index, node) in self.nodes.iter().enumerate() {
            if node.name == name {
                if found.is_some() {
                    return Err(err(format!("glTF anchor node name '{name}' is ambiguous")));
                }
                found = Some(index);
            }
        }
        let index = found.ok_or_else(|| err(format!("unknown glTF anchor node '{name}'")))?;
        Ok(pose.transform[index])
    }
}

pub struct Pose {
    pub transform: Vec<Mat4>,
    pub instances: Vec<Instance>,
    pub cameras: Vec<(String, Projection, Mat4)>,
    pub lights: Vec<(String, Light, Mat4)>,
}
pub struct Instance {
    pub name: String,
    pub primitives: Vec<Primitive>,
}

fn read_glb_file(path: &Path) -> Result<Vec<u8>> {
    const MAX_FILE: u64 = 256 * 1024 * 1024;
    let before = fs::metadata(path).map_err(|e| err(format!("{}: {e}", path.display())))?;
    if !before.is_file() || before.len() > MAX_FILE {
        return Err(err("input must be a regular GLB file under 256 MiB"));
    }
    use std::io::Read;
    let mut file = Vec::with_capacity(before.len() as usize);
    fs::File::open(path)
        .and_then(|f| f.take(MAX_FILE + 1).read_to_end(&mut file))
        .map_err(|e| err(e.to_string()))?;
    if file.len() as u64 > MAX_FILE || !file.starts_with(b"glTF") {
        return Err(err("expected a self-contained GLB under 256 MiB"));
    }
    Ok(file)
}

impl Asset {
    pub fn read(path: &Path) -> Result<Self> {
        Self::from_glb(&read_glb_file(path)?)
    }
    /// Read a self-contained binary glTF from memory using the same checks as `read`.
    pub fn from_glb(file: &[u8]) -> Result<Self> {
        if file.len() > 256 * 1024 * 1024 || !file.starts_with(b"glTF") {
            return Err(err("expected a self-contained GLB under 256 MiB"));
        }
        preflight(file)?;
        let (doc, buffers, images) = gltf::import_slice(file).map_err(|e| err(e.to_string()))?;
        Self::from_parts(doc, buffers, images)
    }
    fn from_parts(
        doc: gltf::Document,
        buffers: Vec<buffer::Data>,
        images: Vec<image::Data>,
    ) -> Result<Self> {
        for ext in doc.extensions_required() {
            if !matches!(
                ext,
                "KHR_lights_punctual" | "KHR_materials_emissive_strength" | "KHR_texture_transform"
            ) {
                return Err(err(format!("required extension not yet supported: {ext}")));
            }
        }
        if doc.scenes().len() != 1 {
            return Err(err("gate requires exactly one scene"));
        }
        let roots = doc
            .default_scene()
            .or_else(|| doc.scenes().next())
            .ok_or_else(|| err("no glTF scene"))?
            .nodes()
            .map(|n| n.index())
            .collect();
        let read = |b: gltf::Buffer<'_>| Some(buffers[b.index()].0.as_slice());
        let mut nodes: Vec<_> = doc
            .nodes()
            .map(|n| {
                let local = match n.transform() {
                    gltf::scene::Transform::Matrix { matrix } => {
                        Local::Matrix(Mat4::from_cols_array_2d(&matrix))
                    }
                    gltf::scene::Transform::Decomposed {
                        translation,
                        rotation,
                        scale,
                    } => Local::Trs(Trs {
                        translation: translation.into(),
                        rotation: Quat::from_array(rotation).normalize(),
                        scale: scale.into(),
                    }),
                };
                Node {
                    local,
                    parent: None,
                    mesh: n.mesh().map(|s| s.index()),
                    skin: n.skin().map(|s| s.index()),
                    camera: n.camera().map(|s| s.index()),
                    light: n.light().map(|s| s.index()),
                    name: n.name().unwrap_or("unnamed").into(),
                }
            })
            .collect();
        for n in doc.nodes() {
            for c in n.children() {
                if nodes[c.index()].parent.replace(n.index()).is_some() {
                    return Err(err("node has multiple parents"));
                }
            }
        }
        let mut mesh = Vec::new();
        for m in doc.meshes() {
            let mut primitives = Vec::new();
            for p in m.primitives() {
                if p.mode() != Mode::Triangles {
                    return Err(err("non-triangle primitive"));
                }
                if p.morph_targets().len() > 0 {
                    return Err(err(
                        "morph targets not yet supported; do not drop them silently",
                    ));
                }
                let r = p.reader(read);
                let verts: Vec<Vec3> = r
                    .read_positions()
                    .ok_or_else(|| err("missing POSITION"))?
                    .map(Vec3::from)
                    .collect();
                let count = verts.len();
                let indices: Vec<u32> = r
                    .read_indices()
                    .map(|s| s.into_u32().collect())
                    .unwrap_or_else(|| (0..count as u32).collect());
                if count == 0
                    || indices.len() % 3 != 0
                    || indices.iter().any(|&x| x as usize >= count)
                {
                    return Err(err("invalid triangle indices or empty primitive"));
                }
                let ns: Vec<_> = r
                    .read_normals()
                    .map(|s| s.map(Vec3::from).collect())
                    .unwrap_or_else(|| smooth_normals(&verts, &indices));
                let t: Vec<Vec4> = r
                    .read_tangents()
                    .map(|s| s.map(Vec4::from).collect())
                    .unwrap_or_else(|| vec![Vec4::ZERO; count]);
                let uv: Vec<Vec2> = r
                    .read_tex_coords(0)
                    .map(|s| s.into_f32().map(Vec2::from).collect())
                    .unwrap_or_else(|| vec![Vec2::ZERO; count]);
                let rgb: Vec<Vec4> = r
                    .read_colors(0)
                    .map(|s| s.into_rgba_f32().map(Vec4::from).collect())
                    .unwrap_or_else(|| vec![Vec4::ONE; count]);
                let nj = r.read_joints(0);
                let nw = r.read_weights(0);
                if nj.is_some() != nw.is_some()
                    || r.read_joints(1).is_some()
                    || r.read_weights(1).is_some()
                {
                    return Err(err("only matching JOINTS_0/WEIGHTS_0, up to 4 influences"));
                }
                let skin_data = nj.is_some();
                let js: Vec<_> = nj
                    .map(|s| s.into_u16().collect())
                    .unwrap_or_else(|| vec![[0; 4]; count]);
                let ws: Vec<Vec4> = nw
                    .map(|s| s.into_f32().map(Vec4::from).collect())
                    .unwrap_or_else(|| vec![Vec4::X; count]);
                if [ns.len(), t.len(), uv.len(), rgb.len(), js.len(), ws.len()]
                    .iter()
                    .any(|&n| n != count)
                {
                    return Err(err("inconsistent vertex attribute counts"));
                }
                let vertices = (0..count)
                    .map(|i| {
                        let sum = ws[i].element_sum();
                        let weights = if sum > 1e-8 { ws[i] / sum } else { Vec4::ZERO };
                        Vertex {
                            position: verts[i],
                            normal: ns[i],
                            uv: uv[i],
                            color: rgb[i],
                            tangent: t[i],
                            joints: js[i],
                            weights,
                        }
                    })
                    .collect();
                primitives.push(Primitive {
                    vertices,
                    indices,
                    material: p.material().index().unwrap_or(doc.materials().len()),
                    skin_data,
                });
            }
            mesh.push(Mesh(primitives));
        }
        let mut skins = Vec::new();
        for skin in doc.skins() {
            let joints: Vec<_> = skin.joints().map(|j| j.index()).collect();
            let bind: Vec<_> = skin
                .reader(read)
                .read_inverse_bind_matrices()
                .map(|i| i.map(|a| Mat4::from_cols_array_2d(&a)).collect())
                .unwrap_or_else(|| vec![Mat4::IDENTITY; joints.len()]);
            if joints.len() != bind.len() {
                return Err(err("invalid inverse bind matrix count"));
            }
            skins.push(Skin { joints, bind });
        }
        let mut anims = Vec::new();
        for animation in doc.animations() {
            let mut anim = Anim {
                name: animation.name().unwrap_or("unnamed").into(),
                min: f32::INFINITY,
                max: f32::NEG_INFINITY,
                channels: Vec::new(),
            };
            for ch in animation.channels() {
                let r = ch.reader(read);
                let times: Vec<f32> = r
                    .read_inputs()
                    .ok_or_else(|| err("empty animation input"))?
                    .collect();
                if times.is_empty()
                    || times.iter().any(|t| !t.is_finite() || *t < 0.0)
                    || times.windows(2).any(|a| a[0] >= a[1])
                {
                    return Err(err(
                        "animation inputs not strictly increasing nonnegative seconds",
                    ));
                }
                let method = ch.sampler().interpolation();
                let (values, count) = match r
                    .read_outputs()
                    .ok_or_else(|| err("empty animation output"))?
                {
                    ReadOutputs::Translations(i) => {
                        let v: Vec<_> = i.map(Vec3::from).collect();
                        let n = v.len();
                        (Values::Translation(v), n)
                    }
                    ReadOutputs::Scales(i) => {
                        let v: Vec<_> = i.map(Vec3::from).collect();
                        let n = v.len();
                        (Values::Scale(v), n)
                    }
                    ReadOutputs::Rotations(i) => {
                        let v: Vec<_> = i.into_f32().map(Vec4::from).collect();
                        let n = v.len();
                        (Values::Rotation(v), n)
                    }
                    ReadOutputs::MorphTargetWeights(_) => {
                        return Err(err("animated morph weights not yet supported"))
                    }
                };
                if count
                    != times.len()
                        * if method == Interpolation::CubicSpline {
                            3
                        } else {
                            1
                        }
                {
                    return Err(err("animation input/output lengths disagree"));
                }
                anim.min = anim.min.min(times[0]);
                anim.max = anim.max.max(*times.last().unwrap());
                anim.channels.push(Channel {
                    node: ch.target().node().index(),
                    times,
                    values,
                    method,
                });
            }
            anims.push(anim);
        }
        let projections = doc
            .cameras()
            .map(|c| match c.projection() {
                gltf::camera::Projection::Perspective(p) => Projection::Perspective {
                    yfov: p.yfov(),
                    aspect: p.aspect_ratio(),
                    near: p.znear(),
                    far: p.zfar(),
                },
                gltf::camera::Projection::Orthographic(p) => Projection::Orthographic {
                    xmag: p.xmag(),
                    ymag: p.ymag(),
                    near: p.znear(),
                    far: p.zfar(),
                },
            })
            .collect();
        let lights = doc
            .lights()
            .into_iter()
            .flatten()
            .map(|l| Light {
                kind: match l.kind() {
                    gltf::khr_lights_punctual::Kind::Directional => LightKind::Directional,
                    gltf::khr_lights_punctual::Kind::Point => LightKind::Point,
                    gltf::khr_lights_punctual::Kind::Spot {
                        inner_cone_angle,
                        outer_cone_angle,
                    } => LightKind::Spot {
                        inner: inner_cone_angle,
                        outer: outer_cone_angle,
                    },
                },
                color: l.color().into(),
                intensity: l.intensity(),
                range: l.range(),
            })
            .collect();
        let mut materials = doc
            .materials()
            .map(parse_material)
            .collect::<Result<Vec<_>>>()?;
        materials.push(Material {
            name: "glTF default".into(),
            base: Vec4::ONE,
            base_map: None,
            normal_map: None,
            orm_map: None,
            ao_map: None,
            metal: 1.,
            rough: 1.,
            alpha: Alpha::Opaque,
            double: false,
            emissive: Vec3::ZERO,
            emissive_map: None,
            face_opacity: 1.,
            rim_opacity: 0.,
            rim_falloff: 2.,
        });
        let color_images: std::collections::BTreeSet<usize> = materials
            .iter()
            .filter_map(|m| m.base_map.map(|s| s.image))
            .collect();
        let images = images
            .into_iter()
            .enumerate()
            .map(|(i, img)| texels(img, color_images.contains(&i)))
            .collect::<Result<Vec<_>>>()?;
        Ok(Self {
            nodes,
            roots,
            mesh,
            skins,
            anims,
            projections,
            lights,
            materials,
            images,
        })
    }
    pub fn clips(&self) -> impl Iterator<Item = (&str, f32, f32)> {
        self.anims.iter().map(|a| (a.name.as_str(), a.min, a.max))
    }
    pub fn summary(&self) -> String {
        let anims: Vec<_> = self
            .anims
            .iter()
            .map(|a| format!("{} {:.3}..{:.3}s", a.name, a.min, a.max))
            .collect();
        let cameras: Vec<_> = self
            .nodes
            .iter()
            .filter(|n| n.camera.is_some())
            .map(|n| n.name.as_str())
            .collect();
        format!("{} nodes, {} meshes, {} skins, {} materials including default, {} embedded images, {} punctual lights; cameras {:?}; animations {:?}",self.nodes.len(),self.mesh.len(),self.skins.len(),self.materials.len(),self.images.len(),self.lights.len(),cameras,anims)
    }
    pub fn pose(&self, animation: Option<usize>, seconds: f32) -> Result<Pose> {
        if !seconds.is_finite() {
            return Err(err("non-finite sample time"));
        }
        let mut loc: Vec<_> = self.nodes.iter().map(|n| n.local).collect();
        if let Some(index) = animation {
            for c in &self
                .anims
                .get(index)
                .ok_or_else(|| err("unknown animation index"))?
                .channels
            {
                let t = loc[c.node].trs_mut()?;
                c.assign(t, seconds);
            }
        }
        let mut transforms = vec![Mat4::IDENTITY; loc.len()];
        let mut marks = vec![0; loc.len()];
        fn visit(
            i: usize,
            loc: &[Local],
            parents: &[Node],
            marks: &mut [u8],
            world: &mut [Mat4],
        ) -> Result<Mat4> {
            if marks[i] == 1 {
                return Err(err("cycle in node transforms"));
            }
            if marks[i] == 2 {
                return Ok(world[i]);
            }
            marks[i] = 1;
            let m = if let Some(p) = parents[i].parent {
                visit(p, loc, parents, marks, world)? * loc[i].mat()
            } else {
                loc[i].mat()
            };
            if !m.is_finite() {
                return Err(err(format!("non-finite world transform on node {i}")));
            }
            world[i] = m;
            marks[i] = 2;
            Ok(m)
        }
        for i in 0..loc.len() {
            visit(i, &loc, &self.nodes, &mut marks, &mut transforms)?;
        }
        let mut active = vec![false; loc.len()];
        let mut children = vec![Vec::new(); loc.len()];
        for (i, n) in self.nodes.iter().enumerate() {
            if let Some(p) = n.parent {
                children[p].push(i);
            }
        }
        let mut next = self.roots.clone();
        while let Some(n) = next.pop() {
            if !active[n] {
                active[n] = true;
                next.extend(children[n].iter().copied());
            }
        }
        let mut out = Pose {
            transform: transforms,
            instances: Vec::new(),
            cameras: Vec::new(),
            lights: Vec::new(),
        };
        for (i, n) in self.nodes.iter().enumerate() {
            if !active[i] {
                continue;
            }
            let transform = out.transform[i];
            if let Some(c) = n.camera {
                out.cameras
                    .push((n.name.clone(), self.projections[c], transform));
            }
            if let Some(l) = n.light {
                out.lights.push((n.name.clone(), self.lights[l], transform));
            }
            if let Some(m) = n.mesh {
                let mut primitives = Vec::new();
                for p in &self.mesh[m].0 {
                    let mut verts = p.vertices.clone();
                    if let Some(s) = n.skin {
                        if !p.skin_data {
                            return Err(err(format!("node {i} has a skin but no vertex weights")));
                        }
                        let skin = &self.skins[s];
                        // World-space palette = joint world transform × inverse bind.
                        // Positions are emitted in world space, so do not apply mesh world a second time.
                        let palette: Vec<_> = skin
                            .joints
                            .iter()
                            .zip(&skin.bind)
                            .map(|(j, b)| out.transform[*j] * b)
                            .collect();
                        for v in &mut verts {
                            let mut matrix = Mat4::ZERO;
                            let weights = v.weights.to_array();
                            if v.weights.element_sum() < 0.9 || !v.weights.is_finite() {
                                return Err(err("invalid skin weights"));
                            }
                            for (j, w) in v.joints.into_iter().zip(weights) {
                                if w > 0.0 {
                                    matrix += *palette.get(j as usize).ok_or_else(|| {
                                        err("vertex references nonexistent joint")
                                    })? * w;
                                }
                            }
                            transform_vertex(v, matrix)?;
                        }
                    } else {
                        for v in &mut verts {
                            transform_vertex(v, transform)?;
                        }
                    }
                    primitives.push(Primitive {
                        vertices: verts,
                        indices: p.indices.clone(),
                        material: p.material,
                        skin_data: false,
                    });
                }
                out.instances.push(Instance {
                    name: n.name.clone(),
                    primitives,
                });
            }
        }
        Ok(out)
    }
}

fn preflight(file: &[u8]) -> Result<()> {
    use std::io::Cursor;
    let gltf = gltf::Gltf::from_slice(file).map_err(|e| err(e.to_string()))?;
    let blob = gltf
        .blob
        .as_deref()
        .ok_or_else(|| err("GLB is missing its binary buffer"))?;
    let doc = &gltf.document;
    if doc.buffers().len() != 1
        || doc
            .buffers()
            .any(|b| !matches!(b.source(), buffer::Source::Bin))
    {
        return Err(err("only the internal GLB binary buffer is supported"));
    }
    if doc.nodes().len() > 8192
        || doc.meshes().len() > 8192
        || doc.images().len() > 128
        || doc.animations().len() > 128
        || doc.accessors().len() > 65536
    {
        return Err(err("GLB node/mesh/image/clip/accessor budget exceeded"));
    }
    for v in doc.views() {
        if v.offset()
            .checked_add(v.length())
            .is_none_or(|high| high > blob.len())
        {
            return Err(err(format!(
                "buffer view {} exceeds GLB binary buffer",
                v.index()
            )));
        }
    }
    for a in doc.accessors() {
        if a.sparse().is_some() {
            return Err(err(format!(
                "accessor {} is sparse; export dense attributes",
                a.index()
            )));
        }
        let v = a
            .view()
            .ok_or_else(|| err(format!("accessor {} has no buffer view", a.index())))?;
        let stride = v.stride().unwrap_or(a.size());
        let end = a
            .count()
            .checked_sub(1)
            .and_then(|n| n.checked_mul(stride))
            .and_then(|n| n.checked_add(a.size()))
            .and_then(|n| n.checked_add(a.offset()));
        if stride < a.size() || end.is_none_or(|n| n > v.length()) {
            return Err(err(format!(
                "accessor {} exceeds its buffer view",
                a.index()
            )));
        }
    }
    let parent_nodes = doc.nodes().len();
    let mut parents = vec![None; parent_nodes];
    for n in doc.nodes() {
        for c in n.children() {
            if parents[c.index()].replace(n.index()).is_some() {
                return Err(err("node has multiple parents"));
            }
        }
    }
    for mut i in 0..parent_nodes {
        for depth in 0..=128 {
            if let Some(p) = parents[i] {
                if depth == 128 {
                    return Err(err("node hierarchy exceeds 128 levels or contains a cycle"));
                }
                i = p;
            } else {
                break;
            }
        }
    }
    let mut pos = 0usize;
    let mut tri = 0usize;
    for m in doc.meshes() {
        for p in m.primitives() {
            let n = p
                .get(&gltf::Semantic::Positions)
                .ok_or_else(|| err("mesh missing POSITION"))?
                .count();
            pos = pos.saturating_add(n);
            tri = tri.saturating_add(p.indices().map(|i| i.count()).unwrap_or(n) / 3);
        }
    }
    if pos > 2_000_000 || tri > 3_000_000 {
        return Err(err(
            "GLB exceeds 2 million vertex or 3 million triangle budget",
        ));
    }
    let mut pixels = 0u64;
    for im in doc.images() {
        let gltf::image::Source::View { view, mime_type } = im.source() else {
            return Err(err(format!(
                "image {}: expected an embedded buffer view",
                im.index()
            )));
        };
        let format = match mime_type {
            "image/png" => imgdec::ImageFormat::Png,
            "image/jpeg" => imgdec::ImageFormat::Jpeg,
            _ => {
                return Err(err(format!(
                    "image {}: unsupported embedded MIME type",
                    im.index()
                )))
            }
        };
        let lo = view.offset();
        let hi = lo
            .checked_add(view.length())
            .ok_or_else(|| err("image buffer view overflow"))?;
        let bytes = blob
            .get(lo..hi)
            .ok_or_else(|| err("image buffer view exceeds GLB binary buffer"))?;
        let (w, h) = imgdec::ImageReader::with_format(Cursor::new(bytes), format)
            .into_dimensions()
            .map_err(|e| err(format!("image {}: {e}", im.index())))?;
        pixels = pixels.saturating_add(u64::from(w) * u64::from(h));
        if w > 8192 || h > 8192 || pixels > 64_000_000 {
            return Err(err(format!(
                "image {}: exceeds 8192 edge or 64 MP aggregate texture budget",
                im.index()
            )));
        }
    }
    Ok(())
}

fn transform_vertex(v: &mut Vertex, m: Mat4) -> Result<()> {
    let linear = Mat3::from_mat4(m);
    let det = linear.determinant();
    if !det.is_finite() || det.abs() < 1e-10 {
        return Err(err("singular vertex transform"));
    }
    v.position = m.transform_point3(v.position);
    v.normal = (linear.inverse().transpose() * v.normal).normalize_or_zero();
    let t = (linear * v.tangent.truncate()).normalize_or_zero();
    v.tangent = t.extend(v.tangent.w * det.signum());
    Ok(())
}
fn smooth_normals(p: &[Vec3], indices: &[u32]) -> Vec<Vec3> {
    let mut n = vec![Vec3::ZERO; p.len()];
    for t in indices.chunks_exact(3) {
        let a = t[0] as usize;
        let b = t[1] as usize;
        let c = t[2] as usize;
        let w = (p[b] - p[a]).cross(p[c] - p[a]);
        n[a] += w;
        n[b] += w;
        n[c] += w;
    }
    n.iter_mut().for_each(|x| *x = x.normalize_or_zero());
    n
}
impl Channel {
    fn assign(&self, t: &mut Trs, seconds: f32) {
        let end = self.times.len() - 1;
        let a = self
            .times
            .partition_point(|&x| x <= seconds)
            .saturating_sub(1)
            .min(end);
        let b = (a + 1).min(end);
        let gap = self.times[b] - self.times[a];
        let s = if gap == 0. {
            0.
        } else {
            ((seconds - self.times[a]) / gap).clamp(0., 1.)
        };
        let hold = self.method == Interpolation::Step || a == b;
        match &self.values {
            Values::Translation(vals) => t.translation = sample(vals, self.method, a, b, s, gap),
            Values::Scale(vals) => t.scale = sample(vals, self.method, a, b, s, gap),
            Values::Rotation(vals) => {
                let q = |v: Vec4| Quat::from_array(v.to_array()).normalize();
                t.rotation = if self.method == Interpolation::CubicSpline {
                    q(sample(vals, self.method, a, b, s, gap))
                } else if hold {
                    q(vals[a])
                } else {
                    q(vals[a]).slerp(q(vals[b]), s)
                };
            }
        }
    }
}
trait Curve:
    Copy
    + std::ops::Add<Output = Self>
    + std::ops::Sub<Output = Self>
    + std::ops::Mul<f32, Output = Self>
{
}
impl Curve for Vec3 {}
impl Curve for Vec4 {}
fn sample<V: Curve>(v: &[V], i: Interpolation, a: usize, b: usize, s: f32, dt: f32) -> V {
    match i {
        Interpolation::Step => v[a],
        Interpolation::Linear => v[a] + (v[b] - v[a]) * s,
        Interpolation::CubicSpline => {
            let (s2, s3) = (s * s, s * s * s);
            v[3 * a + 1] * (2. * s3 - 3. * s2 + 1.)
                + v[3 * a + 2] * (dt * (s3 - 2. * s2 + s))
                + v[3 * b + 1] * (-2. * s3 + 3. * s2)
                + v[3 * b] * (dt * (s3 - s2))
        }
    }
}
fn wrap(w: gltf::texture::WrappingMode) -> Wrap {
    match w {
        gltf::texture::WrappingMode::ClampToEdge => Wrap::Clamp,
        gltf::texture::WrappingMode::MirroredRepeat => Wrap::Mirror,
        gltf::texture::WrappingMode::Repeat => Wrap::Repeat,
    }
}
fn texture(t: gltf::Texture<'_>, uv: u32) -> Result<Sampler> {
    if uv != 0 {
        return Err(err(
            "only TEXCOORD_0 is supported in the first importer gate",
        ));
    }
    let s = t.sampler();
    Ok(Sampler {
        image: t.source().index(),
        u: wrap(s.wrap_s()),
        v: wrap(s.wrap_t()),
        scale: Vec2::ONE,
        offset: Vec2::ZERO,
        rotation: 0.,
        linear: !matches!(s.mag_filter(), Some(gltf::texture::MagFilter::Nearest)),
    })
}
fn info(t: gltf::texture::Info<'_>) -> Result<Sampler> {
    let transform = t.texture_transform();
    let mut s = texture(
        t.texture(),
        transform
            .as_ref()
            .and_then(|a| a.tex_coord())
            .unwrap_or(t.tex_coord()),
    )?;
    if let Some(k) = transform {
        s.scale = k.scale().into();
        s.offset = k.offset().into();
        s.rotation = k.rotation();
    }
    Ok(s)
}
fn parse_material(m: gltf::Material<'_>) -> Result<Material> {
    let p = m.pbr_metallic_roughness();
    let alpha = match m.alpha_mode() {
        gltf::material::AlphaMode::Opaque => Alpha::Opaque,
        gltf::material::AlphaMode::Mask => Alpha::Mask(m.alpha_cutoff().unwrap_or(0.5)),
        gltf::material::AlphaMode::Blend => Alpha::Blend,
    };
    let (face_opacity, rim_opacity, rim_falloff) = rim_opacity(m.extensions())?;
    Ok(Material {
        name: m.name().unwrap_or("unnamed").into(),
        base: p.base_color_factor().into(),
        base_map: p.base_color_texture().map(info).transpose()?,
        normal_map: m
            .normal_texture()
            .map(|t| texture(t.texture(), t.tex_coord()).map(|s| (s, t.scale())))
            .transpose()?,
        orm_map: p.metallic_roughness_texture().map(info).transpose()?,
        ao_map: m
            .occlusion_texture()
            .map(|t| texture(t.texture(), t.tex_coord()).map(|s| (s, t.strength())))
            .transpose()?,
        metal: p.metallic_factor(),
        rough: p.roughness_factor(),
        alpha,
        double: m.double_sided(),
        emissive: Vec3::from(m.emissive_factor()) * m.emissive_strength().unwrap_or(1.),
        emissive_map: m.emissive_texture().map(info).transpose()?,
        face_opacity,
        rim_opacity,
        rim_falloff,
    })
}
fn rim_opacity(e: Option<&serde_json::Map<String, serde_json::Value>>) -> Result<(f32, f32, f32)> {
    let Some(v) = e.and_then(|e| e.get("TRAMAVELO_rim_opacity")) else {
        return Ok((1., 0., 2.));
    };
    let number = |k: &str, d: f32| -> Result<f32> {
        match v.get(k) {
            None => Ok(d),
            Some(x) => x
                .as_f64()
                .map(|x| x as f32)
                .ok_or_else(|| err(format!("TRAMAVELO_rim_opacity.{k} must be a number"))),
        }
    };
    let (face, rim, falloff) = (
        number("face", 1.)?,
        number("rim", 0.)?,
        number("falloff", 2.)?,
    );
    if !(0. ..=1.).contains(&face)
        || !(0. ..=1.).contains(&rim)
        || !(0.05 ..=64.).contains(&falloff)
    {
        return Err(err(
            "TRAMAVELO_rim_opacity needs face and rim in 0..1 and falloff in 0.05..64",
        ));
    }
    Ok((face, rim, falloff))
}
fn linear_byte(b: u8) -> f32 {
    let x = b as f32 * (1. / 255.);
    if x <= 0.04045 {
        x / 12.92
    } else {
        ((x + 0.055) / 1.055).powf(2.4)
    }
}
fn encode_linear(x: f32) -> u8 {
    let x = x.clamp(0., 1.);
    let s = if x <= 0.003_130_8 {
        x * 12.92
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    };
    (s * 255.).round() as u8
}
fn texels(img: image::Data, color: bool) -> Result<Texels> {
    use gltf::image::Format as F;
    let channels = match img.format {
        F::R8 => 1,
        F::R8G8 => 2,
        F::R8G8B8 => 3,
        F::R8G8B8A8 => 4,
        _ => return Err(err("texture must use 8-bit PNG/JPEG for first gate")),
    };
    let rgba: Vec<[u8; 4]> = img
        .pixels
        .chunks_exact(channels)
        .map(|v| match channels {
            1 => [v[0], v[0], v[0], 255],
            2 => [v[0], v[0], v[0], v[1]],
            3 => [v[0], v[1], v[2], 255],
            _ => [v[0], v[1], v[2], v[3]],
        })
        .collect();
    let (w, h) = (img.width as usize, img.height as usize);
    let mut mips: Vec<Mip> = Vec::new();
    let (mut tw, mut th) = (w, h);
    while tw > 1 || th > 1 {
        let prev = mips.last().map(|m| &m.rgba).unwrap_or(&rgba);
        let (nw, nh) = (tw.div_ceil(2), th.div_ceil(2));
        let mut level = vec![[0u8; 4]; nw * nh];
        for y in 0..nh {
            for x in 0..nw {
                let x0 = (2 * x).min(tw - 1);
                let x1 = (x0 + 1).min(tw - 1);
                let y0 = (2 * y).min(th - 1);
                let y1 = (y0 + 1).min(th - 1);
                for c in 0..4 {
                    level[y * nw + x][c] = ((prev[y0 * tw + x0][c] as u16
                        + prev[y0 * tw + x1][c] as u16
                        + prev[y1 * tw + x0][c] as u16
                        + prev[y1 * tw + x1][c] as u16
                        + 2)
                        / 4) as u8;
                }
            }
        }
        mips.push(Mip {
            w: nw,
            h: nh,
            rgba: level,
        });
        tw = nw;
        th = nh;
    }
    // A colour chain is only built for images a material samples as base
    // colour: it costs one more copy of the texture, and averaging in linear
    // light is what stops a minified sRGB texture from darkening.
    let color_mips = color.then(|| {
        let mut chain: Vec<Mip> = Vec::with_capacity(mips.len());
        let mut prev: Vec<[f32; 4]> = rgba
            .iter()
            .map(|p| {
                [
                    linear_byte(p[0]),
                    linear_byte(p[1]),
                    linear_byte(p[2]),
                    f32::from(p[3]) * (1. / 255.),
                ]
            })
            .collect();
        let (mut cw, mut ch) = (w, h);
        while cw > 1 || ch > 1 {
            let (nw, nh) = (cw.div_ceil(2), ch.div_ceil(2));
            let mut level = vec![[0u8; 4]; nw * nh];
            let mut next = vec![[0f32; 4]; nw * nh];
            for y in 0..nh {
                for x in 0..nw {
                    let x0 = (2 * x).min(cw - 1);
                    let x1 = (x0 + 1).min(cw - 1);
                    let y0 = (2 * y).min(ch - 1);
                    let y1 = (y0 + 1).min(ch - 1);
                    let mut sum = [0f32; 4];
                    for (sx, sy) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
                        for c in 0..4 {
                            sum[c] += prev[sy * cw + sx][c];
                        }
                    }
                    let avg = sum.map(|v| v * 0.25);
                    next[y * nw + x] = avg;
                    level[y * nw + x] = [
                        encode_linear(avg[0]),
                        encode_linear(avg[1]),
                        encode_linear(avg[2]),
                        (avg[3] * 255.).round().clamp(0., 255.) as u8,
                    ];
                }
            }
            chain.push(Mip {
                w: nw,
                h: nh,
                rgba: level,
            });
            prev = next;
            cw = nw;
            ch = nh;
        }
        chain
    });
    Ok(Texels {
        w,
        h,
        rgba,
        mips,
        color_mips,
    })
}

//! A bounded declarative authoring path into the ordinary GLB renderer.
mod catalog;
mod cinematic;
mod gltf;
mod mesh;

use super::{atomic, sequence, Opt, R};
use glam::{EulerRot, Mat4, Quat, Vec3};
use mesh::Shape;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    path::Path,
};

const FILE_LIMIT: u64 = 1024 * 1024;
const MAX_NODES: usize = 1024;
const MAX_DEPTH: usize = 16;
const MAX_VERTICES: usize = 250_000;
const MAX_TRIANGLES: usize = 500_000;
const MAX_KEYS: usize = 32_768;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scene {
    schema: u32,
    #[serde(default)]
    materials: BTreeMap<String, Material>,
    #[serde(default)]
    groups: BTreeMap<String, Vec<Node>>,
    nodes: Vec<Node>,
    #[serde(default)]
    animations: BTreeMap<String, Vec<Track>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Material {
    base_color: [f32; 3],
    #[serde(default)]
    emissive: [f32; 3],
    #[serde(default)]
    metallic: f32,
    #[serde(default = "rough")]
    roughness: f32,
    #[serde(default = "one")]
    opacity: f32,
    #[serde(default)]
    rim_opacity: f32,
    #[serde(default = "two")]
    rim_falloff: f32,
    #[serde(default)]
    double_sided: bool,
}
fn two() -> f32 {
    2.
}
fn one() -> f32 {
    1.
}
fn rough() -> f32 {
    0.65
}
fn unit() -> [f32; 3] {
    [1.; 3]
}
fn near() -> f32 {
    0.05
}
fn far() -> f32 {
    100.
}
fn fov() -> f32 {
    42.
}
fn segments() -> u16 {
    24
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Node {
    id: String,
    #[serde(default)]
    translation: [f32; 3],
    #[serde(default)]
    rotation_deg: [f32; 3],
    #[serde(default = "unit")]
    scale: [f32; 3],
    #[serde(default)]
    primitive: Option<Primitive>,
    #[serde(default)]
    group: Option<String>,
    #[serde(default)]
    camera: Option<Camera>,
    #[serde(default)]
    light: Option<Light>,
    #[serde(default)]
    children: Vec<Node>,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum Form {
    Box,
    Sphere,
    Cylinder,
    Cone,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Primitive {
    shape: Form,
    material: String,
    #[serde(default)]
    segments: Option<u16>,
}
impl Primitive {
    fn shape(&self) -> R<Shape> {
        let n = self.segments.unwrap_or_else(segments);
        match self.shape {
            Form::Box => {
                expect(self.segments.is_none(), "box does not take segments")?;
                Ok(Shape::Box)
            }
            _ => {
                expect(
                    (8..=64).contains(&n),
                    "round primitive segments must be 8..=64",
                )?;
                Ok(match self.shape {
                    Form::Sphere => Shape::Sphere(n),
                    Form::Cylinder => Shape::Cylinder(n),
                    Form::Cone => Shape::Cone(n),
                    _ => unreachable!(),
                })
            }
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Camera {
    #[serde(default = "fov")]
    vertical_fov_deg: f32,
    #[serde(default = "near")]
    near: f32,
    #[serde(default = "far")]
    far: f32,
    #[serde(default)]
    look_at: Option<[f32; 3]>,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum LightKind {
    Directional,
    Point,
    Spot,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Light {
    kind: LightKind,
    #[serde(default = "unit")]
    color: [f32; 3],
    intensity: f32,
    #[serde(default)]
    range: Option<f32>,
    #[serde(default)]
    spot_deg: Option<[f32; 2]>,
}
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
#[serde(rename_all = "snake_case")]
enum TrackProperty {
    Translation,
    RotationDeg,
    Scale,
}
#[derive(Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Interpolation {
    #[default]
    Linear,
    Step,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Track {
    target: String,
    property: TrackProperty,
    #[serde(default)]
    interpolation: Interpolation,
    keys: Vec<Key>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    time: f32,
    value: [f32; 3],
}

pub(super) fn run(args: &[String]) -> R<()> {
    let Some(command) = args.first().map(String::as_str) else {
        return Err("expected scene build or scene check".into());
    };
    if command == "shot" {
        return catalog::run(&args[1..]);
    }
    if command == "sequence" {
        return cinematic::run(&args[1..]);
    }
    if matches!(command, "help" | "--help" | "-h") {
        println!("Experimental built-in 3D authoring\n  scene check PROJECT.json [--format json]\n  scene build PROJECT.json --output NEW_SCENE.glb [--format json]\n  scene shot help (compose project-local GLB assets)\n  scene sequence help (camera and light cues)\nSee docs/procedural-3d.md.");
        return Ok(());
    }
    expect(
        matches!(command, "build" | "check"),
        "expected scene build or scene check",
    )?;
    let path = Path::new(args.get(1).ok_or("scene requires PROJECT.json")?);
    let opt = Opt::parse(&args[2..], &["output", "format"], &[])?;
    let as_json = opt.json()?;
    let output = match (command, opt.get("output")) {
        ("build", Some(s)) => {
            let dst = Path::new(s);
            expect(
                dst.extension().is_some_and(|x| x == "glb"),
                "scene output must end in .glb",
            )?;
            expect(
                !sequence::exists(dst)?,
                "scene output already exists; choose a new path",
            )?;
            Some(dst)
        }
        ("check", None) => None,
        _ => return Err("scene build requires --output; scene check does not write output".into()),
    };
    let (glb, mut report) = load_project(path)?;
    if let Some(dst) = output {
        atomic(dst, false, |stage| Ok(fs::write(stage, &glb)?))?;
        report["output"] = json!(dst);
    }
    if as_json {
        println!("{}", serde_json::to_string(&report)?);
    } else {
        println!(
            "Scene {}: {} nodes, {} meshes, {} cameras, {} lights, {} animations, {} GLB bytes",
            if output.is_some() { "built" } else { "checked" },
            report["nodes"],
            report["meshes"],
            report["cameras"],
            report["lights"],
            report["animations"],
            report["bytes"]
        );
    }
    Ok(())
}
pub(super) fn check_project(path: &Path) -> R<()> {
    load_project(path).map(|_| ())
}
fn load_project(path: &Path) -> R<(Vec<u8>, Value)> {
    let meta = path.metadata()?;
    expect(
        meta.is_file() && meta.len() <= FILE_LIMIT,
        "scene input must be a regular JSON file under 1 MiB",
    )?;
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(FILE_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    expect(
        bytes.len() as u64 <= FILE_LIMIT,
        "scene input exceeds 1 MiB",
    )?;
    let scene: Scene = serde_json::from_slice(&bytes)?;
    let (glb, report) = compile(&scene)?;
    tramavelo::Asset::from_glb(&glb)?;
    Ok((glb, report))
}
fn expect(valid: bool, message: impl Into<String>) -> R<()> {
    if valid {
        Ok(())
    } else {
        Err(message.into().into())
    }
}
fn id(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 48
        && s.bytes()
            .all(|x| x.is_ascii_alphanumeric() || x == b'_' || x == b'-')
}
fn range<const N: usize>(p: [f32; N], lo: f32, hi: f32) -> bool {
    p.into_iter().all(|x| (lo..=hi).contains(&x))
}
fn rotation(p: [f32; 3]) -> Quat {
    let [x, y, z] = p.map(f32::to_radians);
    Quat::from_euler(EulerRot::XYZ, x, y, z).normalize()
}
fn validate_nodes(
    scene: &Scene,
    nodes: &[Node],
    depth: usize,
    dependencies: &mut BTreeSet<String>,
) -> R<()> {
    expect(depth <= MAX_DEPTH, "declared scene nesting exceeds 16")?;
    expect(nodes.len() <= MAX_NODES, "too many declared scene nodes")?;
    let mut ids = BTreeSet::new();
    for n in nodes {
        expect(
            id(&n.id) && ids.insert(&n.id),
            format!("invalid or duplicate sibling node ID {:?}", n.id),
        )?;
        expect(
            range(n.translation, -1000., 1000.)
                && range(n.rotation_deg, -3600., 3600.)
                && range(n.scale, 0.01, 100.),
            format!("invalid transform for {}", n.id),
        )?;
        expect(
            [
                n.primitive.is_some(),
                n.group.is_some(),
                n.camera.is_some(),
                n.light.is_some(),
            ]
            .into_iter()
            .filter(|x| *x)
            .count()
                <= 1,
            format!(
                "{} has more than one of primitive, group, camera or light",
                n.id
            ),
        )?;
        if let Some(p) = &n.primitive {
            expect(
                scene.materials.contains_key(&p.material),
                format!("{} references missing material {:?}", n.id, p.material),
            )?;
            p.shape()?;
        }
        if let Some(g) = &n.group {
            expect(
                scene.groups.contains_key(g),
                format!("{} references missing group {:?}", n.id, g),
            )?;
            dependencies.insert(g.clone());
        }
        if let Some(c) = &n.camera {
            expect(
                range([c.vertical_fov_deg], 10., 120.)
                    && range([c.near], 0.001, 100.)
                    && range([c.far], 0.01, 10_000.)
                    && c.far > c.near,
                format!("invalid perspective camera {}", n.id),
            )?;
            if let Some(target) = c.look_at {
                let direction = Vec3::from_array(target) - Vec3::from_array(n.translation);
                expect(
                    n.rotation_deg == [0.; 3]
                        && range(target, -1000., 1000.)
                        && direction.length_squared() > 1e-6
                        && direction.normalize().y.abs() < 0.9999,
                    format!(
                        "invalid look_at for {}; use rotation_deg for a vertical camera",
                        n.id
                    ),
                )?;
            }
        }
        if let Some(l) = &n.light {
            expect(
                range(l.color, 0., 1.)
                    && range([l.intensity], 0., 100_000.)
                    && l.range.is_none_or(|r| range([r], 0.01, 1000.)),
                format!("invalid light {}", n.id),
            )?;
            match l.kind {
                LightKind::Directional => expect(
                    l.range.is_none() && l.spot_deg.is_none(),
                    "directional light cannot specify range or spot_deg",
                )?,
                LightKind::Point => {
                    expect(l.spot_deg.is_none(), "point light cannot specify spot_deg")?
                }
                LightKind::Spot => {
                    if let Some([i, o]) = l.spot_deg {
                        expect(
                            range([i, o], 0., 89.) && i < o,
                            "spot angles must satisfy 0 <= inner < outer <= 89 degrees",
                        )?;
                    }
                }
            }
        }
        if !n.children.is_empty() {
            validate_nodes(scene, &n.children, depth + 1, dependencies)?;
        }
    }
    Ok(())
}
fn check_group<'a>(
    name: &'a str,
    groups: &'a BTreeMap<String, BTreeSet<String>>,
    active: &mut BTreeSet<&'a str>,
    done: &mut BTreeSet<&'a str>,
) -> R<()> {
    if done.contains(name) {
        return Ok(());
    }
    expect(
        active.len() < MAX_DEPTH && active.insert(name),
        format!("group cycle or excessive group depth at {name:?}"),
    )?;
    for child in &groups[name] {
        check_group(child, groups, active, done)?;
    }
    active.remove(name);
    done.insert(name);
    Ok(())
}
#[derive(Clone, Copy)]
struct Geometry {
    position: usize,
    normal: usize,
    index: usize,
    verts: usize,
    tris: usize,
}
#[derive(Default)]
struct Build {
    buffer: gltf::Buffer,
    geometry: BTreeMap<Shape, Geometry>,
    mesh_ids: BTreeMap<(Shape, usize), usize>,
    material_ids: BTreeMap<String, usize>,
    node_ids: BTreeMap<String, usize>,
    meshes: Vec<Value>,
    nodes: Vec<Value>,
    cameras: Vec<Value>,
    lights: Vec<Value>,
    parents: Vec<Option<usize>>,
    scales: Vec<(f32, f32)>,
    vertices: usize,
    triangles: usize,
    total_keys: usize,
}
fn extrema(v: [f32; 3]) -> (f32, f32) {
    let [x, y, z] = v;
    (x.min(y).min(z), x.max(y).max(z))
}
impl Build {
    fn mesh(&mut self, p: &Primitive) -> R<usize> {
        let shape = p.shape()?;
        let material = self.material_ids[&p.material];
        let g = if let Some(&g) = self.geometry.get(&shape) {
            g
        } else {
            let m = mesh::build(shape);
            let g = Geometry {
                position: self.buffer.vectors(&m.positions, Some(34962), true)?,
                normal: self.buffer.vectors(&m.normals, Some(34962), false)?,
                index: self.buffer.indices(&m.indices)?,
                verts: m.positions.len(),
                tris: m.indices.len() / 3,
            };
            self.geometry.insert(shape, g);
            g
        };
        self.vertices += g.verts;
        self.triangles += g.tris;
        expect(
            self.vertices <= MAX_VERTICES && self.triangles <= MAX_TRIANGLES,
            "expanded mesh budget exceeded (250,000 vertices and 500,000 triangles)",
        )?;
        if let Some(&found) = self.mesh_ids.get(&(shape, material)) {
            return Ok(found);
        }
        let index = self.meshes.len();
        self.meshes.push(json!({"primitives":[{"attributes":{"POSITION":g.position,"NORMAL":g.normal},"indices":g.index,"material":material}]}));
        self.mesh_ids.insert((shape, material), index);
        Ok(index)
    }
    fn node(
        &mut self,
        scene: &Scene,
        n: &Node,
        parent: Option<usize>,
        prefix: &str,
        depth: usize,
    ) -> R<usize> {
        expect(
            self.nodes.len() < MAX_NODES && depth <= MAX_DEPTH,
            "expanded scene exceeds 1,024 nodes or 16 levels",
        )?;
        let name = if prefix.is_empty() {
            n.id.clone()
        } else {
            format!("{prefix}/{}", n.id)
        };
        let index = self.nodes.len();
        expect(
            self.node_ids.insert(name.clone(), index).is_none(),
            format!("duplicate expanded node path {name:?}"),
        )?;
        self.nodes.push(Value::Null);
        self.parents.push(parent);
        self.scales.push(extrema(n.scale));
        let mut q = rotation(n.rotation_deg);
        let mut value = json!({"name":name,"translation":n.translation,"scale":n.scale});
        if let Some(p) = &n.primitive {
            value["mesh"] = json!(self.mesh(p)?);
        }
        if let Some(c) = &n.camera {
            expect(self.cameras.len() < 16, "scene supports up to 16 cameras")?;
            if let Some(look) = c.look_at {
                let view = Mat4::look_at_rh(n.translation.into(), look.into(), Vec3::Y);
                q = Quat::from_mat4(&view.inverse()).normalize();
            }
            value["camera"] = json!(self.cameras.len());
            self.cameras.push(json!({"name":name,"type":"perspective","perspective":{"yfov":c.vertical_fov_deg.to_radians(),"znear":c.near,"zfar":c.far}}));
        }
        if let Some(l) = &n.light {
            expect(
                self.lights.len() < 16,
                "scene supports up to 16 punctual lights",
            )?;
            let kind = match l.kind {
                LightKind::Directional => "directional",
                LightKind::Point => "point",
                LightKind::Spot => "spot",
            };
            let mut light =
                json!({"name":name,"type":kind,"color":l.color,"intensity":l.intensity});
            if let Some(r) = l.range {
                light["range"] = json!(r);
            }
            if matches!(l.kind, LightKind::Spot) {
                let [inner, outer] = l.spot_deg.unwrap_or([0., 45.]);
                light["spot"] = json!({"innerConeAngle":inner.to_radians(),"outerConeAngle":outer.to_radians()});
            }
            value["extensions"] = json!({"KHR_lights_punctual":{"light":self.lights.len()}});
            self.lights.push(light);
        }
        value["rotation"] = json!(q.to_array());
        let mut children = Vec::new();
        for child in n
            .group
            .iter()
            .flat_map(|g| &scene.groups[g])
            .chain(&n.children)
        {
            children.push(self.node(scene, child, Some(index), &name, depth + 1)?);
        }
        if !children.is_empty() {
            value["children"] = json!(children);
        }
        self.nodes[index] = value;
        Ok(index)
    }
    fn animation(&mut self, name: &str, tracks: &[Track]) -> R<Value> {
        expect(
            id(name) && (1..=256).contains(&tracks.len()),
            format!("invalid animation {name:?} or track count"),
        )?;
        let mut unique = BTreeSet::new();
        let mut channels = Vec::new();
        let mut samplers = Vec::new();
        for t in tracks {
            let node = *self
                .node_ids
                .get(&t.target)
                .ok_or_else(|| format!("animation {name:?} targets missing node {:?}", t.target))?;
            expect(
                unique.insert((node, t.property)),
                format!("duplicate animation track for {:?}", t.target),
            )?;
            self.total_keys += t.keys.len();
            expect(
                (1..=256).contains(&t.keys.len()) && self.total_keys <= MAX_KEYS,
                "animation key budget exceeded",
            )?;
            let times = t.keys.iter().map(|k| [k.time]).collect::<Vec<_>>();
            expect(
                times.iter().all(|&t| range(t, 0., 600.))
                    && times.windows(2).all(|p| p[0][0] < p[1][0]),
                format!(
                    "keys for {:?} need strictly increasing times in 0..=600 seconds",
                    t.target
                ),
            )?;
            let input = self.buffer.vectors(&times, None, true)?;
            let values = t.keys.iter().map(|k| k.value).collect::<Vec<_>>();
            let (path, output) = match t.property {
                TrackProperty::RotationDeg => {
                    expect(
                        values.iter().all(|&v| range(v, -3600., 3600.)),
                        "animation rotation_deg outside -3600..=3600",
                    )?;
                    (
                        "rotation",
                        self.buffer.vectors(
                            &values
                                .iter()
                                .map(|&v| rotation(v).to_array())
                                .collect::<Vec<_>>(),
                            None,
                            false,
                        )?,
                    )
                }
                TrackProperty::Translation => {
                    expect(
                        values.iter().all(|&v| range(v, -1000., 1000.)),
                        "animation translation outside -1000..=1000",
                    )?;
                    ("translation", self.buffer.vectors(&values, None, false)?)
                }
                TrackProperty::Scale => {
                    expect(
                        values.iter().all(|&v| range(v, 0.01, 100.)),
                        "animation scale outside 0.01..=100",
                    )?;
                    for &v in &values {
                        let (lo, hi) = extrema(v);
                        self.scales[node].0 = self.scales[node].0.min(lo);
                        self.scales[node].1 = self.scales[node].1.max(hi);
                    }
                    ("scale", self.buffer.vectors(&values, None, false)?)
                }
            };
            channels.push(json!({"sampler":samplers.len(),"target":{"node":node,"path":path}}));
            let interpolation = match t.interpolation {
                Interpolation::Linear => "LINEAR",
                Interpolation::Step => "STEP",
            };
            samplers.push(json!({"input":input,"output":output,"interpolation":interpolation}));
        }
        Ok(json!({"name":name,"samplers":samplers,"channels":channels}))
    }
    fn validate_scales(&self) -> R<()> {
        let mut world: Vec<(f32, f32)> = Vec::new();
        for (&(lo, hi), &parent) in self.scales.iter().zip(&self.parents) {
            let (p0, p1) = parent.map_or((1., 1.), |i| world[i]);
            let (a, b) = (lo * p0, hi * p1);
            expect(
                a >= 0.00001 && b <= 1_000_000.,
                "combined scene scales may become singular or too large in the hierarchy",
            )?;
            world.push((a, b));
        }
        Ok(())
    }
}
fn compile(scene: &Scene) -> R<(Vec<u8>, Value)> {
    expect(
        scene.schema == 1,
        "unsupported procedural scene schema; expected 1",
    )?;
    expect(
        !scene.nodes.is_empty()
            && scene.groups.len() <= 128
            && scene.materials.len() <= 128
            && scene.animations.len() <= 32,
        "scene requires roots and supports up to 128 groups/materials and 32 animations",
    )?;
    let mut b = Build::default();
    let mut materials = Vec::new();
    let mut rim_used = false;
    for (name, m) in &scene.materials {
        expect(
            id(name)
                && range(m.base_color, 0., 1.)
                && range(m.emissive, 0., 1.)
                && range([m.metallic, m.roughness], 0., 1.)
                && range([m.opacity, m.rim_opacity], 0., 1.)
                && range([m.rim_falloff], 0.05, 64.),
            format!("invalid material {name:?}"),
        )?;
        b.material_ids.insert(name.clone(), materials.len());
        let mut material = json!({"name":name,"pbrMetallicRoughness":{"baseColorFactor":[m.base_color[0],m.base_color[1],m.base_color[2],m.opacity],"metallicFactor":m.metallic,"roughnessFactor":m.roughness},"emissiveFactor":m.emissive});
        if m.opacity < 1. || m.rim_opacity > 0. {
            material["alphaMode"] = json!("BLEND");
        }
        if m.double_sided {
            material["doubleSided"] = json!(true);
        }
        if m.rim_opacity > 0. {
            // Tramavelo-only: glTF has no view-dependent alpha, so a renderer
            // that does not know this extension sees plain blended glass.
            material["extensions"] = json!({"TRAMAVELO_rim_opacity":{"rim":m.rim_opacity,"falloff":m.rim_falloff}});
            rim_used = true;
        }
        materials.push(material);
    }
    validate_nodes(scene, &scene.nodes, 1, &mut BTreeSet::new())?;
    let mut dependencies = BTreeMap::new();
    for (name, nodes) in &scene.groups {
        expect(
            id(name) && !nodes.is_empty(),
            format!("invalid or empty reusable group {name:?}"),
        )?;
        let mut refs = BTreeSet::new();
        validate_nodes(scene, nodes, 1, &mut refs)?;
        dependencies.insert(name.clone(), refs);
    }
    let mut done = BTreeSet::new();
    for name in dependencies.keys() {
        check_group(name, &dependencies, &mut BTreeSet::new(), &mut done)?;
    }
    let mut roots = Vec::new();
    for n in &scene.nodes {
        roots.push(b.node(scene, n, None, "", 1)?);
    }
    expect(
        !b.meshes.is_empty() && !b.cameras.is_empty(),
        "scene needs at least one primitive and one perspective camera",
    )?;
    let mut animations = Vec::new();
    for (name, tracks) in &scene.animations {
        animations.push(b.animation(name, tracks)?);
    }
    b.validate_scales()?;
    let mut report = json!({"schema":1,"nodes":b.nodes.len(),"meshes":b.meshes.len(),"expanded_vertices":b.vertices,"expanded_triangles":b.triangles,"cameras":b.cameras.len(),"lights":b.lights.len(),"animations":animations.len()});
    let mut gltf = json!({"asset":{"version":"2.0","generator":"Tramavelo procedural scene schema 1"},"scene":0,"scenes":[{"nodes":roots}],"nodes":b.nodes,"meshes":b.meshes,"materials":materials,"cameras":b.cameras});
    if rim_used {
        gltf["extensionsUsed"] = json!(["TRAMAVELO_rim_opacity"]);
    }
    if !animations.is_empty() {
        gltf["animations"] = json!(animations);
    }
    if !b.lights.is_empty() {
        gltf["extensionsUsed"] = json!(["KHR_lights_punctual"]);
        gltf["extensions"] = json!({"KHR_lights_punctual":{"lights":b.lights}});
    }
    let glb = b.buffer.finish(gltf)?;
    report["bytes"] = json!(glb.len());
    Ok((glb, report))
}

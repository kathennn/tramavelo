//! A bounded declarative authoring path into the ordinary GLB renderer.
mod catalog;
mod cinematic;
mod gltf;
mod mesh;

use super::{atomic, sequence, Opt, R};
use glam::{EulerRot, Mat4, Quat, Vec3};
use mesh::{Extrusion, Lathe, Shape, WaterShape};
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
const IMAGE_LIMIT: u64 = 4 * 1024 * 1024;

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
    #[serde(default)]
    base_color_map: Option<String>,
    #[serde(default)]
    normal_map: Option<String>,
    #[serde(default)]
    roughness_map: Option<String>,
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
    Lathe,
    Extrude,
    Water,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Primitive {
    shape: Form,
    material: String,
    #[serde(default)]
    segments: Option<u16>,
    /// Radius and height samples for `"shape": "lathe"`, ordered by height.
    #[serde(default)]
    profile: Option<Vec<[f32; 2]>>,
    #[serde(default)]
    ends: Option<Ends>,
    /// Thickness of an `"shape": "extrude"` outline along Z.
    #[serde(default)]
    depth: Option<f32>,
    #[serde(default = "crease")]
    crease_deg: f32,
    /// Height of the water surface, as a fraction of the profile's height range.
    #[serde(default = "half")]
    fill: f32,
    #[serde(default = "rings")]
    rings: u16,
    #[serde(default = "amplitude")]
    amplitude: f32,
    #[serde(default = "period")]
    period: f32,
    #[serde(default)]
    phase: f32,
    #[serde(default)]
    seed: f32,
    #[serde(default = "radial")]
    radial: f32,
    #[serde(default = "angular")]
    angular: f32,
    #[serde(default)]
    animation: Option<String>,
}
fn half() -> f32 {
    0.5
}
fn rings() -> u16 {
    14
}
fn amplitude() -> f32 {
    0.008
}
fn period() -> f32 {
    1.6
}
fn radial() -> f32 {
    2.5
}
fn angular() -> f32 {
    2.0
}
/// A bounded ripple over a vessel profile, expanded into concentric rings.
struct Water {
    profile: Vec<[f32; 2]>,
    fill: f32,
    rings: u16,
    segments: u16,
    amplitude: f32,
    period: f32,
    phase: f32,
    seed: f32,
    radial: f32,
    angular: f32,
    animation: String,
}
impl Primitive {
    fn water(&self) -> R<Option<Water>> {
        if !matches!(self.shape, Form::Water) {
            return Ok(None);
        }
        let Some(profile) = &self.profile else {
            return Err("a water primitive needs the vessel \"profile\"".into());
        };
        expect(
            (2..=64).contains(&profile.len()),
            format!("a water profile needs 2..=64 samples, got {}", profile.len()),
        )?;
        expect(
            profile.windows(2).all(|w| w[1][1] > w[0][1]),
            "water profile heights must strictly increase",
        )?;
        expect(
            profile
                .iter()
                .all(|p| p[0].is_finite() && p[1].is_finite() && p[0] >= 0.),
            "water profile samples need a finite radius and height",
        )?;
        expect((0. ..=1.).contains(&self.fill), "water fill must be in 0..=1")?;
        expect((2..=48).contains(&self.rings), "water rings must be 2..=48")?;
        expect(
            (0. ..=0.25).contains(&self.amplitude),
            "water amplitude must be in 0..=0.25",
        )?;
        expect(
            (0.05 ..=60.).contains(&self.period),
            "water period must be in 0.05..=60 seconds",
        )?;
        let segments = self.segments.unwrap_or(48);
        expect(
            (8..=128).contains(&segments),
            "water segments must be 8..=128",
        )?;
        let animation = self.animation.clone().unwrap_or_else(|| "Ripple".into());
        expect(id(&animation), format!("invalid water animation name {animation:?}"))?;
        Ok(Some(Water {
            profile: profile.clone(),
            fill: self.fill,
            rings: self.rings,
            segments,
            amplitude: self.amplitude,
            period: self.period,
            phase: self.phase,
            seed: self.seed,
            radial: self.radial,
            angular: self.angular,
            animation,
        }))
    }
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Ends {
    Open,
    Start,
    End,
    Capped,
}
fn crease() -> f32 {
    35.
}
impl Primitive {
    fn shape(&self, lathes: &mut Vec<Lathe>, extrudes: &mut Vec<Extrusion>) -> R<Shape> {
        let n = self.segments.unwrap_or_else(segments);
        match self.shape {
            Form::Box => {
                expect(
                    self.segments.is_none() && self.profile.is_none() && self.ends.is_none(),
                    "box takes neither segments, profile nor ends",
                )?;
                Ok(Shape::Box)
            }
            Form::Lathe => {
                let Some(profile) = &self.profile else {
                    return Err("a lathe primitive needs a \"profile\" of [radius, height] samples".into());
                };
                let lathe = lathe_profile(
                    profile,
                    self.segments.unwrap_or(48),
                    self.ends.unwrap_or(Ends::Open),
                    self.crease_deg,
                )?;
                let index = match lathes.iter().position(|q| *q == lathe) {
                    Some(i) => i,
                    None => {
                        lathes.push(lathe);
                        lathes.len() - 1
                    }
                };
                expect(
                    index < usize::from(u16::MAX),
                    "too many distinct lathe profiles",
                )?;
                Ok(Shape::Lathe(index as u16))
            }
            Form::Extrude => {
                let Some(profile) = &self.profile else {
                    return Err("an extrude primitive needs a \"profile\" of [x, y] outline points".into());
                };
                let extrusion = extrude_profile(
                    profile,
                    self.depth,
                    self.ends.unwrap_or(Ends::Capped),
                )?;
                let index = match extrudes.iter().position(|q| *q == extrusion) {
                    Some(i) => i,
                    None => {
                        extrudes.push(extrusion);
                        extrudes.len() - 1
                    }
                };
                expect(
                    index < usize::from(u16::MAX),
                    "too many distinct extrude outlines",
                )?;
                Ok(Shape::Extrude(index as u16))
            }
            _ => {
                expect(
                    self.profile.is_none() && self.ends.is_none(),
                    "only a lathe primitive takes a profile and ends",
                )?;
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
fn extrude_profile(points: &[[f32; 2]], depth: Option<f32>, ends: Ends) -> R<Extrusion> {
    expect(
        (3..=64).contains(&points.len()),
        format!(
            "an extrude outline needs 3..=64 points, got {}",
            points.len()
        ),
    )?;
    let depth = depth.ok_or("an extrude primitive needs a \"depth\"")?;
    expect(
        depth.is_finite() && (0.001..=16.).contains(&depth),
        "extrude depth must be in 0.001..=16",
    )?;
    for (i, [x, y]) in points.iter().enumerate() {
        expect(
            x.is_finite()
                && (-16. ..=16.).contains(x)
                && y.is_finite()
                && (-16. ..=16.).contains(y),
            format!("extrude point {i} needs coordinates in -16..=16"),
        )?;
    }
    // The caps are fanned from the first point, so the outline has to stay
    // convex, and the winding has to stay counter-clockwise so the side
    // normals point outwards.
    let n = points.len();
    let mut turn = 0f32;
    for k in 0..n {
        let a = points[k];
        let b = points[(k + 1) % n];
        let c = points[(k + 2) % n];
        let cross = (b[0] - a[0]) * (c[1] - b[1]) - (b[1] - a[1]) * (c[0] - b[0]);
        if cross.abs() <= 1e-7 {
            continue;
        }
        expect(
            turn == 0. || turn == cross.signum(),
            format!("extrude outline must stay convex (point {k} turns the wrong way)"),
        )?;
        turn = cross.signum();
    }
    expect(turn > 0., "extrude outline must run counter-clockwise")?;
    let triangles = (n - 2) * 2 + n * 2;
    expect(
        triangles <= 200_000,
        format!("extrude would emit {triangles} triangles; the per-primitive limit is 200,000"),
    )?;
    Ok(Extrusion {
        points: points.to_vec(),
        depth,
        caps: !matches!(ends, Ends::Open),
    })
}
fn lathe_profile(profile: &[[f32; 2]], segments: u16, ends: Ends, crease_deg: f32) -> R<Lathe> {
    expect(
        (2..=64).contains(&profile.len()),
        format!("a lathe profile needs 2..=64 samples, got {}", profile.len()),
    )?;
    expect(
        (8..=128).contains(&segments),
        "lathe segments must be 8..=128",
    )?;
    expect(
        crease_deg.is_finite() && (0. ..=180.).contains(&crease_deg),
        "lathe crease_deg must be in 0..=180",
    )?;
    let mut off_axis = 0;
    for (i, [radius, height]) in profile.iter().enumerate() {
        expect(
            radius.is_finite()
                && (0. ..=16.).contains(radius)
                && height.is_finite()
                && (-16. ..=16.).contains(height),
            format!("lathe sample {i} needs a radius in 0..=16 and a height in -16..=16"),
        )?;
        if i > 0 {
            expect(
                *height > profile[i - 1][1],
                format!("lathe profile heights must strictly increase (sample {i})"),
            )?;
            expect(
                *radius > 1e-6 || profile[i - 1][0] > 1e-6,
                format!("lathe samples {} and {i} both sit on the axis", i - 1),
            )?;
        }
        if *radius > 1e-6 {
            off_axis += 1;
        }
    }
    expect(
        off_axis > 0,
        "a lathe profile needs at least one sample off the axis",
    )?;
    let caps = usize::from(matches!(ends, Ends::Start | Ends::End | Ends::Capped));
    let triangles = usize::from(segments) * (profile.len() - 1) * 2 + usize::from(segments) * caps;
    expect(
        triangles <= 200_000,
        format!("lathe would emit {triangles} triangles; the per-primitive limit is 200,000"),
    )?;
    Ok(Lathe {
        profile: profile.to_vec(),
        segments,
        cap_start: matches!(ends, Ends::Start | Ends::Capped),
        cap_end: matches!(ends, Ends::End | Ends::Capped),
        crease_deg,
    })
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
#[derive(Clone, Default, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Interpolation {
    #[default]
    Linear,
    Step,
}
#[derive(Clone, Deserialize)]
#[serde(deny_unknown_fields)]
struct Track {
    target: String,
    property: TrackProperty,
    #[serde(default)]
    interpolation: Interpolation,
    keys: Vec<Key>,
}
#[derive(Clone, Deserialize)]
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
    let (glb, report) = compile(&scene, path.parent().unwrap_or(Path::new(".")))?;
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
            if p.water()?.is_none() {
                p.shape(&mut Vec::new(), &mut Vec::new())?;
            }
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
    uv: Option<usize>,
    tangent: Option<usize>,
    index: usize,
    verts: usize,
    tris: usize,
}
#[derive(Default)]
struct Build {
    buffer: gltf::Buffer,
    lathes: Vec<Lathe>,
    extrudes: Vec<Extrusion>,
    waters: Vec<WaterShape>,
    geometry: BTreeMap<String, Geometry>,
    mesh_ids: BTreeMap<(String, usize), usize>,
    material_ids: BTreeMap<String, usize>,
    textured: BTreeSet<String>,
    water_tracks: BTreeMap<String, Vec<Track>>,
    images: Vec<Value>,
    textures: Vec<Value>,
    texture_ids: BTreeMap<String, usize>,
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
impl Build {
    /// Embeds a project-local PNG or JPEG once and returns its texture index.
    fn texture(&mut self, path: &str, dir: &Path) -> R<usize> {
        if let Some(&t) = self.texture_ids.get(path) {
            return Ok(t);
        }
        expect(
            Path::new(path).is_relative() && !path.split(['/', '\\']).any(|s| s == ".."),
            format!("image {path:?} must be a relative path inside the project folder"),
        )?;
        let bytes = fs::read(dir.join(path)).map_err(|e| format!("image {path:?}: {e}"))?;
        expect(
            bytes.len() as u64 <= IMAGE_LIMIT,
            format!("image {path:?} exceeds the 4 MiB image limit"),
        )?;
        let mime = if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            "image/png"
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            "image/jpeg"
        } else {
            return Err(format!("image {path:?} must be a PNG or JPEG file").into());
        };
        let view = self.buffer.blob(&bytes)?;
        let image = self.images.len();
        self.images.push(json!({"bufferView": view, "mimeType": mime}));
        let texture = self.textures.len();
        self.textures.push(json!({"sampler": 0, "source": image}));
        self.texture_ids.insert(path.to_string(), texture);
        Ok(texture)
    }
}
/// Per-vertex tangents from the mesh UVs, so a normal map on a lathe resolves
/// against the same `u` direction the colour map uses.
fn tangents(m: &mesh::Mesh) -> Vec<[f32; 4]> {
    use glam::Vec2;
    let mut sum = vec![Vec3::ZERO; m.positions.len()];
    for t in m.indices.chunks_exact(3) {
        let [i, j, k] = [t[0] as usize, t[1] as usize, t[2] as usize];
        let p = |i: usize| Vec3::from_array(m.positions[i]);
        let uv = |i: usize| Vec2::from_array(m.uvs[i]);
        let (e1, e2) = (p(j) - p(i), p(k) - p(i));
        let (d1, d2) = (uv(j) - uv(i), uv(k) - uv(i));
        let det = d1.x * d2.y - d2.x * d1.y;
        if det.abs() < 1e-12 {
            continue;
        }
        let along = (e1 * d2.y - e2 * d1.y) / det;
        for v in [i, j, k] {
            sum[v] += along;
        }
    }
    (0..m.positions.len())
        .map(|i| {
            let n = Vec3::from_array(m.normals[i]);
            let t = (sum[i] - n * n.dot(sum[i])).normalize_or_zero();
            [t.x, t.y, t.z, 1.]
        })
        .collect()
}
/// Vessel radius at a height, from the profile samples around it.
fn radius_at(profile: &[[f32; 2]], height: f32) -> f32 {
    for w in profile.windows(2) {
        let ([r0, y0], [r1, y1]) = (w[0], w[1]);
        if height <= y1 {
            let t = if y1 > y0 {
                ((height - y0) / (y1 - y0)).clamp(0., 1.)
            } else {
                0.
            };
            return r0 + (r1 - r0) * t;
        }
    }
    profile[profile.len() - 1][0]
}
fn extrema(v: [f32; 3]) -> (f32, f32) {
    let [x, y, z] = v;
    (x.min(y).min(z), x.max(y).max(z))
}
impl Build {
    fn mesh(&mut self, p: &Primitive) -> R<usize> {
        let shape = p.shape(&mut self.lathes, &mut self.extrudes)?;
        let material = self.material_ids[&p.material];
        expect(
            !self.textured.contains(&p.material) || matches!(shape, Shape::Lathe(_)),
            format!(
                "material {:?} carries an image map, and only lathe primitives provide UVs",
                p.material
            ),
        )?;
        self.mesh_for(shape, material)
    }
    fn mesh_for(&mut self, shape: Shape, material: usize) -> R<usize> {
        let key = shape.key();
        let g = if let Some(&g) = self.geometry.get(&key) {
            g
        } else {
            let m = mesh::build(shape, &self.lathes, &self.extrudes, &self.waters);
            let uv = if m.has_uv {
                Some(self.buffer.vectors(&m.uvs, Some(34962), false)?)
            } else {
                None
            };
            let tangent = if m.has_uv {
                Some(self.buffer.vectors(&tangents(&m), Some(34962), false)?)
            } else {
                None
            };
            let g = Geometry {
                position: self.buffer.vectors(&m.positions, Some(34962), true)?,
                normal: self.buffer.vectors(&m.normals, Some(34962), false)?,
                uv,
                tangent,
                index: self.buffer.indices(&m.indices)?,
                verts: m.positions.len(),
                tris: m.indices.len() / 3,
            };
            self.geometry.insert(key.clone(), g);
            g
        };
        self.vertices += g.verts;
        self.triangles += g.tris;
        expect(
            self.vertices <= MAX_VERTICES && self.triangles <= MAX_TRIANGLES,
            "expanded mesh budget exceeded (250,000 vertices and 500,000 triangles)",
        )?;
        if let Some(&found) = self.mesh_ids.get(&(key.clone(), material)) {
            return Ok(found);
        }
        let index = self.meshes.len();
        let mut primitive = json!({"attributes":{"POSITION":g.position,"NORMAL":g.normal},"indices":g.index,"material":material});
        if let Some(uv) = g.uv {
            primitive["attributes"]["TEXCOORD_0"] = json!(uv);
        }
        if let Some(tangent) = g.tangent {
            primitive["attributes"]["TANGENT"] = json!(tangent);
        }
        self.meshes.push(json!({"primitives":[primitive]}));
        self.mesh_ids.insert((key, material), index);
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
        let mut rings = Vec::new();
        if let Some(p) = &n.primitive {
            match p.water()? {
                Some(w) => rings = self.water(&w, &name, index, p, depth)?,
                None => value["mesh"] = json!(self.mesh(p)?),
            }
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
        let mut children = rings;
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
    /// Expands a water body into a filled volume up to the fill level and one
    /// connected surface on top. The volume is what makes it read as liquid;
    /// the surface carries the baked ripple, which travels when the node turns.
    fn water(
        &mut self,
        w: &Water,
        parent_name: &str,
        parent: usize,
        p: &Primitive,
        depth: usize,
    ) -> R<Vec<usize>> {
        let material = self.material_ids[&p.material];
        let (lo, hi) = (w.profile[0][1], w.profile[w.profile.len() - 1][1]);
        let height = lo + (hi - lo) * w.fill;
        let radius = radius_at(&w.profile, height);
        expect(
            radius > 1e-3,
            "water fill sits where the vessel profile has no radius",
        )?;
        // The volume keeps the vessel wall up to the fill, then closes on top.
        // The node sits at the waterline, so the volume is built downward from 0.
        // The wall is inset a fraction of a percent so the liquid sits just
        // inside the vessel instead of fighting it for the same pixels.
        let inset = 0.997;
        // The wall stops a hair short of the surface edge, so the surface
        // covers the open top of the volume instead of sharing its rim.
        let wall_inset = 0.9955;
        let mut wall: Vec<[f32; 2]> = w
            .profile
            .iter()
            .copied()
            .filter(|s| s[1] < height)
            .map(|[r, y]| [r * wall_inset, y - height])
            .collect();
        wall.push([radius * wall_inset, 0.]);
        expect(
            wall.len() >= 2 && wall.windows(2).all(|w| w[1][1] > w[0][1]),
            "water needs at least two profile samples below the fill level",
        )?;
        let body = Lathe {
            profile: wall,
            segments: w.segments,
            cap_start: true,
            cap_end: true,
            crease_deg: 20.,
        };
        let body_index = match self.lathes.iter().position(|q| *q == body) {
            Some(i) => i,
            None => {
                self.lathes.push(body);
                self.lathes.len() - 1
            }
        };
        let surface = WaterShape {
            radius: radius * wall_inset,
            rings: w.rings,
            segments: w.segments,
            amplitude: w.amplitude,
            radial: w.radial,
            angular: w.angular,
        };
        let surface_index = match self.waters.iter().position(|q| *q == surface) {
            Some(i) => i,
            None => {
                self.waters.push(surface);
                self.waters.len() - 1
            }
        };
        let mut out = Vec::with_capacity(2);
        for (kind, shape) in [
            ("body", Shape::Lathe(body_index as u16)),
            ("surface", Shape::Water(surface_index as u16)),
        ] {
            let mesh = self.mesh_for(shape, material)?;
            let name = format!("{parent_name}/{kind}");
            expect(
                self.nodes.len() < MAX_NODES && depth + 1 <= MAX_DEPTH,
                "expanded scene exceeds 1,024 nodes or 16 levels",
            )?;
            expect(
                self.node_ids.insert(name.clone(), self.nodes.len()).is_none(),
                format!("duplicate expanded node path {name:?}"),
            )?;
            self.nodes.push(json!({
                "name": name,
                "translation": [0., height, 0.],
                "scale": [1., 1., 1.],
                "rotation": [0., 0., 0., 1.],
                "mesh": mesh,
            }));
            self.parents.push(Some(parent));
            self.scales.push((1., 1.));
            out.push(self.nodes.len() - 1);
            // A slow turn carries the baked ripple across the surface, and a
            // small lift gives the whole surface a gentle bob.
            if w.amplitude > 0. && kind == "surface" {
                let steps = 16usize;
                let keys = (0..=steps)
                    .map(|i| {
                        let t = w.period * i as f32 / steps as f32;
                        let angle = std::f32::consts::TAU * (t / w.period + w.seed);
                        let lift = height + w.amplitude * 0.35 * (2. * angle).sin();
                        Key {
                            time: t,
                            value: [0., lift, 0.],
                        }
                    })
                    .collect();
                self.water_tracks
                    .entry(w.animation.clone())
                    .or_default()
                    .push(Track {
                        target: name.clone(),
                        property: TrackProperty::Translation,
                        interpolation: Interpolation::Linear,
                        keys,
                    });
                let turns = (0..=steps)
                    .map(|i| {
                        let t = w.period * i as f32 / steps as f32;
                        let deg = 360. * (t / w.period + w.seed);
                        Key {
                            time: t,
                            value: [0., deg, 0.],
                        }
                    })
                    .collect();
                self.water_tracks
                    .entry(w.animation.clone())
                    .or_default()
                    .push(Track {
                        target: name,
                        property: TrackProperty::RotationDeg,
                        interpolation: Interpolation::Linear,
                        keys: turns,
                    });
            }
        }
        Ok(out)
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
fn compile(scene: &Scene, dir: &Path) -> R<(Vec<u8>, Value)> {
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
    let mut used: Vec<&str> = Vec::new();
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
        let mut pbr = json!({"baseColorFactor":[m.base_color[0],m.base_color[1],m.base_color[2],m.opacity],"metallicFactor":m.metallic,"roughnessFactor":m.roughness});
        if let Some(path) = &m.base_color_map {
            pbr["baseColorTexture"] = json!({"index": b.texture(path, dir)?});
            b.textured.insert(name.clone());
        }
        if let Some(path) = &m.roughness_map {
            pbr["metallicRoughnessTexture"] = json!({"index": b.texture(path, dir)?});
            b.textured.insert(name.clone());
        }
        let mut material = json!({"name":name,"pbrMetallicRoughness":pbr,"emissiveFactor":m.emissive});
        if let Some(path) = &m.normal_map {
            material["normalTexture"] = json!({"index": b.texture(path, dir)?});
            b.textured.insert(name.clone());
        }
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
            if !used.contains(&"TRAMAVELO_rim_opacity") {
                used.push("TRAMAVELO_rim_opacity");
            }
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
    let generated = std::mem::take(&mut b.water_tracks);
    let mut animations = Vec::new();
    let mut declared = BTreeSet::new();
    for (name, tracks) in &scene.animations {
        declared.insert(name.clone());
        let mut all = tracks.clone();
        if let Some(extra) = generated.get(name) {
            all.extend(extra.iter().cloned());
        }
        animations.push(b.animation(name, &all)?);
    }
    for (name, tracks) in &generated {
        if !declared.contains(name) {
            animations.push(b.animation(name, tracks)?);
        }
    }
    b.validate_scales()?;
    let mut report = json!({"schema":1,"nodes":b.nodes.len(),"meshes":b.meshes.len(),"expanded_vertices":b.vertices,"expanded_triangles":b.triangles,"cameras":b.cameras.len(),"lights":b.lights.len(),"images":b.images.len(),"lathe_profiles":b.lathes.len(),"extrude_outlines":b.extrudes.len(),"animations":animations.len()});
    let mut gltf = json!({"asset":{"version":"2.0","generator":"Tramavelo procedural scene schema 1"},"scene":0,"scenes":[{"nodes":roots}],"nodes":b.nodes,"meshes":b.meshes,"materials":materials,"cameras":b.cameras});
    if !b.images.is_empty() {
        gltf["images"] = json!(b.images);
        gltf["samplers"] = json!([{"magFilter":9729,"minFilter":9729,"wrapS":10497,"wrapT":10497}]);
        gltf["textures"] = json!(b.textures);
    }
    if !animations.is_empty() {
        gltf["animations"] = json!(animations);
    }
    if !b.lights.is_empty() {
        used.push("KHR_lights_punctual");
        gltf["extensions"] = json!({"KHR_lights_punctual":{"lights":b.lights}});
    }
    if !used.is_empty() {
        gltf["extensionsUsed"] = json!(used);
    }
    let glb = b.buffer.finish(gltf)?;
    report["bytes"] = json!(glb.len());
    Ok((glb, report))
}

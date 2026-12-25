//! Experimental project-local cast and shot assembly; the ordinary GLB path
//! remains separate. A catalog is the explicit trust boundary for source files.
mod glb;

use super::{atomic, expect, id, range, rotation, sequence, unit, Opt, R};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File},
    io::Read,
    path::{Component, Path, PathBuf},
};

const MAX_SPEC: u64 = 1 << 20;
const MAX_SOURCE: u64 = 32 << 20;
const MAX_INSTANCES: usize = 24;
const MAX_GESTURE_KEYS: usize = 4096;
const HELP: &str = "Experimental catalog and shot assembly\n  scene shot check SHOT.json --catalog CATALOG.json [--format json]\n  scene shot build SHOT.json --catalog CATALOG.json --output NEW_SHOT.glb [--format json]\nSee docs/asset-catalog.md.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Catalog {
    schema: u32,
    assets: BTreeMap<String, Entry>,
    #[serde(default)]
    gestures: BTreeMap<String, Vec<Track>>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    kind: Kind,
    path: String,
    #[serde(default)]
    anchors: BTreeMap<String, String>,
}
#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Character,
    Hand,
    Prop,
    Set,
}
impl Kind {
    fn name(self) -> &'static str {
        match self {
            Self::Character => "character",
            Self::Hand => "hand",
            Self::Prop => "prop",
            Self::Set => "set",
        }
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Shot {
    schema: u32,
    instances: Vec<Instance>,
    #[serde(default)]
    clips: BTreeMap<String, Gesture>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Instance {
    id: String,
    asset: String,
    #[serde(default)]
    attach: Option<Endpoint>,
    #[serde(default)]
    translation: [f32; 3],
    #[serde(default)]
    rotation_deg: [f32; 3],
    #[serde(default = "unit")]
    scale: [f32; 3],
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Endpoint {
    instance: String,
    anchor: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Gesture {
    gesture: String,
    bind: BTreeMap<String, String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Track {
    slot: String,
    anchor: String,
    property: Property,
    #[serde(default)]
    step: bool,
    keys: Vec<Key>,
}
#[derive(Clone, Copy, Ord, PartialOrd, Eq, PartialEq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Property {
    Translation,
    RotationDeg,
    Scale,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Key {
    time: f32,
    value: [f32; 3],
}

// Inputs can use directories, but never absolute, drive-qualified, dot, parent,
// backslash-separated, control-bearing or symlink paths. Keep canonical root
// validation independent of the spelling checks and do not read outside it.
pub(super) fn asset_path(root: &Path, name: &str) -> R<PathBuf> {
    expect(
        !name.is_empty()
            && name.len() <= 240
            && !name.contains(['\\', ':'])
            && !name.chars().any(char::is_control)
            && name.split('/').all(|x| !matches!(x, "" | "." | "..")),
        "asset path must be a project-relative slash path without escapes",
    )?;
    let path = Path::new(name);
    expect(
        path.extension().is_some_and(|x| x == "glb"),
        "catalog asset path must end in .glb",
    )?;
    let mut full = root.to_path_buf();
    for part in path.components() {
        let Component::Normal(part) = part else {
            return Err("asset path escapes catalog root".into());
        };
        full.push(part);
        let stat = full
            .symlink_metadata()
            .map_err(|e| format!("catalog asset {name:?}: {e}"))?;
        expect(
            !stat.is_symlink(),
            "catalog asset paths cannot contain symlinks",
        )?;
    }
    let resolved = full.canonicalize()?;
    expect(
        resolved.starts_with(root) && resolved.is_file(),
        "asset must be a regular file within the catalog root",
    )?;
    Ok(resolved)
}
pub(super) fn read_in(path: &Path, max: u64, root: Option<&Path>) -> R<Vec<u8>> {
    let f = File::open(path)?;
    if let Some(root) = root {
        #[cfg(target_os = "linux")]
        {
            use std::os::fd::AsRawFd;
            let opened =
                PathBuf::from(format!("/proc/self/fd/{}", f.as_raw_fd())).canonicalize()?;
            expect(
                opened.starts_with(root),
                "opened asset escaped the catalog project directory",
            )?;
        }
        #[cfg(not(target_os = "linux"))]
        expect(
            path.canonicalize()?.starts_with(root),
            "opened asset escaped the catalog project directory",
        )?;
    }
    let meta = f.metadata()?;
    expect(
        meta.is_file() && meta.len() <= max,
        format!("input must be a regular file of at most {max} bytes"),
    )?;
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    f.take(max + 1).read_to_end(&mut bytes)?;
    expect(
        bytes.len() as u64 <= max,
        "input grew beyond the read budget",
    )?;
    Ok(bytes)
}
fn anchor_name(s: &str) -> bool {
    s == "root" || id(s)
}

fn catalog_paths(catalog: &Catalog, root: &Path) -> R<BTreeMap<String, PathBuf>> {
    expect(
        catalog.schema == 1
            && (1..=64).contains(&catalog.assets.len())
            && catalog.gestures.len() <= 32,
        "catalog schema 1 requires up to 64 assets and up to 32 gestures",
    )?;
    let mut paths = BTreeMap::new();
    for (name, a) in &catalog.assets {
        expect(
            id(name)
                && a.anchors.len() <= 64
                && a.anchors.iter().all(|(alias, node)| {
                    id(alias)
                        && alias != "root"
                        && !node.is_empty()
                        && node.len() <= 128
                        && !node.chars().any(char::is_control)
                }),
            format!("invalid asset ID or anchor for {name:?}"),
        )?;
        paths.insert(name.clone(), asset_path(root, &a.path)?);
    }
    let mut total = 0usize;
    for (name, tracks) in &catalog.gestures {
        expect(
            id(name) && (1..=64).contains(&tracks.len()),
            format!("invalid gesture {name:?} or track count"),
        )?;
        let mut unique = BTreeSet::new();
        for track in tracks {
            total += track.keys.len();
            expect(
                id(&track.slot)
                    && anchor_name(&track.anchor)
                    && unique.insert((&track.slot, &track.anchor, track.property))
                    && (1..=96).contains(&track.keys.len())
                    && total <= MAX_GESTURE_KEYS,
                "duplicate/invalid gesture track or key budget exceeded",
            )?;
            let range_value = match track.property {
                Property::Translation => (-1000., 1000.),
                Property::RotationDeg => (-3600., 3600.),
                Property::Scale => (0.01, 100.),
            };
            expect(
                track.keys.iter().all(|k| {
                    (0. ..=600.).contains(&k.time) && range(k.value, range_value.0, range_value.1)
                }) && track.keys.windows(2).all(|k| k[0].time < k[1].time),
                "gesture keys must be finite, ordered and within TRS/time limits",
            )?;
        }
    }
    Ok(paths)
}

struct Bound {
    root: usize,
    anchors: BTreeMap<String, usize>,
}
impl Bound {
    fn node(&self, name: &str) -> R<usize> {
        if name == "root" {
            Ok(self.root)
        } else {
            self.anchors
                .get(name)
                .copied()
                .ok_or_else(|| format!("unknown attachment or pose anchor {name:?}").into())
        }
    }
}
fn clip(
    a: &mut glb::Assembly,
    name: &str,
    binding: &Gesture,
    gestures: &BTreeMap<String, Vec<Track>>,
    instances: &BTreeMap<&str, Bound>,
) -> R<()> {
    expect(id(name), "invalid shot clip ID")?;
    let tracks = gestures
        .get(&binding.gesture)
        .ok_or_else(|| format!("unknown gesture {:?}", binding.gesture))?;
    expect(
        tracks
            .iter()
            .map(|t| t.slot.as_str())
            .collect::<BTreeSet<_>>()
            == binding.bind.keys().map(String::as_str).collect(),
        format!("clip {name:?} must bind every referenced slot, and no extra slots"),
    )?;
    let mut unique = BTreeSet::new();
    let mut samplers = Vec::new();
    let mut channels = Vec::new();
    for t in tracks {
        let reference = &binding.bind[&t.slot];
        let bound = instances
            .get(reference.as_str())
            .ok_or_else(|| format!("unknown instance {reference:?} in gesture"))?;
        let node = bound.node(&t.anchor)?;
        expect(
            unique.insert((node, t.property)) && a.doc["nodes"][node].get("matrix").is_none(),
            "gesture target is duplicated or has a matrix; export editable TRS nodes",
        )?;
        let times = t.keys.iter().map(|k| [k.time]).collect::<Vec<_>>();
        let input = a.vectors(&times, true)?;
        let values = t.keys.iter().map(|k| k.value).collect::<Vec<_>>();
        let (path, output) = match t.property {
            Property::Translation => ("translation", a.vectors(&values, false)?),
            Property::RotationDeg => (
                "rotation",
                a.vectors(
                    &values
                        .iter()
                        .map(|&r| rotation(r).to_array())
                        .collect::<Vec<_>>(),
                    false,
                )?,
            ),
            Property::Scale => ("scale", a.vectors(&values, false)?),
        };
        channels.push(json!({"sampler":samplers.len(),"target":{"node":node,"path":path}}));
        samplers.push(json!({"input":input,"output":output,"interpolation":if t.step {"STEP"} else {"LINEAR"}}));
    }
    a.push(
        "animations",
        json!({"name":name,"samplers":samplers,"channels":channels}),
    );
    Ok(())
}

fn build(
    catalog: &Catalog,
    shot: &Shot,
    paths: &BTreeMap<String, PathBuf>,
    root: &Path,
) -> R<(Vec<u8>, Value)> {
    expect(
        shot.schema == 1
            && (1..=MAX_INSTANCES).contains(&shot.instances.len())
            && shot.clips.len() <= 16,
        "shot schema 1 requires up to 24 instances and up to 16 clips",
    )?;
    let mut by_id = BTreeMap::new();
    for i in &shot.instances {
        expect(
            id(&i.id)
                && by_id.insert(i.id.as_str(), i).is_none()
                && catalog.assets.contains_key(&i.asset)
                && range(i.translation, -1000., 1000.)
                && range(i.rotation_deg, -3600., 3600.)
                && range(i.scale, 0.01, 100.),
            format!(
                "unknown asset, invalid instance ID or transform for {:?}",
                i.id
            ),
        )?;
    }
    for i in &shot.instances {
        let mut current = i;
        let mut seen = BTreeSet::from([&i.id]);
        while let Some(parent) = &current.attach {
            current = *by_id
                .get(parent.instance.as_str())
                .ok_or_else(|| format!("missing attachment parent {:?}", parent.instance))?;
            expect(
                seen.insert(&current.id) && seen.len() <= 16,
                "shot attachment cycle or depth above 16",
            )?;
            let entry = &catalog.assets[&current.asset];
            expect(
                parent.anchor == "root" || entry.anchors.contains_key(&parent.anchor),
                format!("unknown attachment anchor {:?}", parent.anchor),
            )?;
        }
    }
    let mut a = glb::Assembly::new();
    let mut sources = BTreeMap::new();
    let mut resources = BTreeMap::new();
    let mut instances = BTreeMap::new();
    let mut report = BTreeMap::new();
    let mut source_bytes = 0u64;
    let (mut vertices, mut triangles) = (0usize, 0usize);
    for i in &shot.instances {
        let spec = &catalog.assets[&i.asset];
        if !sources.contains_key(&i.asset) {
            let file = read_in(&paths[&i.asset], MAX_SOURCE, Some(root))?;
            source_bytes += file.len() as u64;
            expect(
                source_bytes <= 64 << 20,
                "shot source read budget exceeds 64 MiB",
            )?;
            let source =
                glb::Source::parse(&file).map_err(|e| format!("asset {:?}: {e}", i.asset))?;
            resources.insert(i.asset.clone(), a.resources(&source)?);
            sources.insert(i.asset.clone(), source);
        }
        let s = &sources[&i.asset];
        vertices = vertices.saturating_add(s.drawn_vertices);
        triangles = triangles.saturating_add(s.drawn_triangles);
        expect(
            vertices <= 500_000 && triangles <= 1_000_000,
            "expanded shot draw budget exceeds 500,000 vertices or 1 million triangles",
        )?;
        let root = a.count("nodes");
        a.push("nodes",json!({"name":i.id,"translation":i.translation,"rotation":rotation(i.rotation_deg).to_array(),"scale":i.scale}));
        let (first, children) = a.instantiate(&i.id, s, &resources[&i.asset])?;
        for child in children {
            a.add_child(root, child);
        }
        let anchors = spec
            .anchors
            .iter()
            .map(|(name, node)| Ok((name.clone(), first + s.node(node)?)))
            .collect::<R<_>>()?;
        instances.insert(i.id.as_str(), Bound { root, anchors });
        report.insert(i.id.as_str(),json!({"asset":i.asset,"kind":spec.kind.name(),"anchors":spec.anchors.keys().collect::<Vec<_>>()}));
        expect(
            a.count("nodes") <= 4096 && a.count("animations") <= 64,
            "assembled shot exceeds node or clip budget",
        )?;
    }
    let mut roots = Vec::new();
    for i in &shot.instances {
        let child = instances[i.id.as_str()].root;
        if let Some(parent) = &i.attach {
            a.add_child(
                instances[parent.instance.as_str()].node(&parent.anchor)?,
                child,
            );
        } else {
            roots.push(child);
        }
    }
    for (name, gesture) in &shot.clips {
        clip(&mut a, name, gesture, &catalog.gestures, &instances)?;
    }
    expect(
        a.count("animations") <= 64 && a.count("accessors") <= 16384,
        "assembled shot exceeds clip or accessor budget",
    )?;
    expect(
        a.count("meshes") > 0 && a.count("cameras") > 0,
        "a renderable shot requires at least one mesh and one camera",
    )?;
    let mut summary = json!({"schema":1,"experimental":true,"instances":report,"source_assets":sources.len(),"nodes":a.count("nodes"),"mesh_resources":a.count("meshes"),"cameras":a.count("cameras"),"animations":a.count("animations")});
    let bytes = a.finish(&roots)?;
    tramavelo::Asset::from_glb(&bytes)?.pose(None, 0.)?;
    summary["bytes"] = json!(bytes.len());
    Ok((bytes, summary))
}

pub(super) fn run(args: &[String]) -> R<()> {
    let verb = args.first().map(String::as_str).unwrap_or("help");
    if matches!(verb, "help" | "--help" | "-h") {
        println!("{HELP}");
        return Ok(());
    }
    expect(
        matches!(verb, "build" | "check"),
        "expected scene shot build or scene shot check",
    )?;
    let shot = Path::new(args.get(1).ok_or("scene shot expects SHOT.json")?).canonicalize()?;
    let options = Opt::parse(&args[2..], &["catalog", "output", "format"], &[])?;
    let json = options.json()?;
    let catalog = Path::new(
        options
            .get("catalog")
            .ok_or("scene shot requires --catalog CATALOG.json")?,
    )
    .canonicalize()?;
    let root = catalog.parent().ok_or("catalog has no project directory")?;
    expect(
        shot.starts_with(root),
        "shot JSON must be inside the catalog project directory",
    )?;
    let dst = match (verb, options.get("output")) {
        ("build", Some(p)) => {
            let p = Path::new(p);
            expect(
                p.extension().is_some_and(|x| x == "glb") && !sequence::exists(p)?,
                "shot output must be a new .glb file",
            )?;
            Some(p)
        }
        ("check", None) => None,
        _ => return Err("scene shot build requires --output; check does not write output".into()),
    };
    let catalog: Catalog = serde_json::from_slice(&read_in(&catalog, MAX_SPEC, Some(root))?)?;
    let shot: Shot = serde_json::from_slice(&read_in(&shot, MAX_SPEC, Some(root))?)?;
    let paths = catalog_paths(&catalog, root)?;
    let (bytes, mut summary) = build(&catalog, &shot, &paths, root)?;
    if let Some(p) = dst {
        atomic(p, false, |tmp| Ok(fs::write(tmp, &bytes)?))?;
        summary["output"] = serde_json::json!(p);
    }
    if json {
        println!("{summary}");
    } else {
        println!(
            "Catalog shot {}: {} assets, {} nodes, {} mesh resources, {} cameras",
            if dst.is_some() { "built" } else { "checked" },
            summary["source_assets"],
            summary["nodes"],
            summary["mesh_resources"],
            summary["cameras"]
        );
    }
    Ok(())
}

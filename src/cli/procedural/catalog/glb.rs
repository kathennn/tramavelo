//! Import an explicitly bounded, self-contained glTF profile into a new GLB.
//! Accessor, mesh, texture and material tables are shared by instances of one
//! source. Node, skin and animation tables are copied and remapped per instance.
use super::{expect, R};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

const TABLES: &[&str] = &[
    "accessors",
    "bufferViews",
    "meshes",
    "materials",
    "textures",
    "images",
    "samplers",
    "cameras",
    "nodes",
    "skins",
    "animations",
];
const EXTENSIONS: &[&str] = &["KHR_lights_punctual", "KHR_texture_transform"];
const LIGHT: &str = "KHR_lights_punctual";
const MAX_BIN: usize = 32 << 20;
const MAX_JSON: usize = 4 << 20;

type Bases = BTreeMap<&'static str, usize>;

pub(super) struct Source {
    doc: Value,
    bytes: Vec<u8>,
    roots: Vec<usize>,
    names: BTreeMap<String, Option<usize>>,
    pub(super) drawn_vertices: usize,
    pub(super) drawn_triangles: usize,
}

fn array(doc: &Value, key: &str) -> R<Vec<Value>> {
    match doc.get(key) {
        None => Ok(Vec::new()),
        Some(v) => v
            .as_array()
            .cloned()
            .ok_or_else(|| format!("glTF {key} must be an array").into()),
    }
}
fn idx(value: &Value) -> R<usize> {
    value
        .as_u64()
        .and_then(|v| usize::try_from(v).ok())
        .filter(|&n| n < 65_536)
        .ok_or_else(|| "invalid or excessive glTF index".into())
}
fn shift(v: &mut Value, by: usize) -> R<()> {
    *v = json!(idx(v)?.checked_add(by).ok_or("glTF index overflow")?);
    Ok(())
}
fn key(v: &mut Value, name: &str, by: usize) -> R<()> {
    if let Some(x) = v.get_mut(name) {
        shift(x, by)?;
    }
    Ok(())
}
fn keys(v: &mut Value, name: &str, by: usize) -> R<()> {
    if let Some(x) = v.get_mut(name) {
        for y in x.as_array_mut().ok_or("expected glTF index array")? {
            shift(y, by)?;
        }
    }
    Ok(())
}
fn attributes(v: &mut Value, by: usize) -> R<()> {
    for val in v
        .as_object_mut()
        .ok_or("expected glTF attributes")?
        .values_mut()
    {
        shift(val, by)?;
    }
    Ok(())
}

// Validate locations before any index rewriting. Unsupported extensions cannot
// sneak in through undeclared extension payloads on nested objects.
fn extension_locations(v: &Value, parent_key: &str) -> R<()> {
    if let Some(m) = v.as_object() {
        if parent_key == "extensions" {
            expect(
                m.keys().all(|x| EXTENSIONS.contains(&x.as_str())),
                "unsupported glTF extension in catalog GLB",
            )?;
        }
        for (k, x) in m {
            if k != "extras" {
                extension_locations(x, k)?;
            }
        }
    } else if let Some(a) = v.as_array() {
        for x in a {
            extension_locations(x, parent_key)?;
        }
    }
    Ok(())
}

impl Source {
    pub(super) fn parse(file: &[u8]) -> R<Self> {
        let glb = gltf::binary::Glb::from_slice(file)?;
        let bin = glb
            .bin
            .as_deref()
            .ok_or("asset GLB must include its internal buffer")?;
        expect(
            glb.header.length as usize == file.len()
                && glb.json.len() <= MAX_JSON
                && bin.len() <= MAX_BIN,
            "catalog GLB length or chunk budget is invalid",
        )?;
        let doc: Value = serde_json::from_slice(&glb.json)?;
        extension_locations(&doc, "")?;
        for k in ["extensionsUsed", "extensionsRequired"] {
            expect(
                array(&doc, k)?
                    .iter()
                    .all(|x| x.as_str().is_some_and(|s| EXTENSIONS.contains(&s))),
                "unsupported GLB extension in asset catalog",
            )?;
        }
        let nodes = array(&doc, "nodes")?;
        let buffers = array(&doc, "buffers")?;
        let used = buffers
            .first()
            .and_then(|v| v["byteLength"].as_u64())
            .unwrap_or(u64::MAX);
        expect(
            buffers.len() == 1
                && buffers[0].get("uri").is_none()
                && used <= bin.len() as u64
                && bin.len() as u64 - used <= 3,
            "catalog GLBs require a single embedded binary buffer",
        )?;
        expect(
            !nodes.is_empty()
                && nodes.len() <= 1024
                && array(&doc, "meshes")?.len() <= 512
                && array(&doc, "accessors")?.len() <= 4096
                && array(&doc, "animations")?.len() <= 16
                && array(&doc, "images")?.len() <= 32,
            "asset GLB exceeds per-file node/mesh/accessor/clip/image budget",
        )?;
        expect(
            array(&doc, "images")?
                .iter()
                .all(|v| v.get("uri").is_none() && v.get("bufferView").is_some()),
            "catalog textures must be embedded in GLB buffer views",
        )?;
        expect(
            array(&doc, "accessors")?
                .iter()
                .all(|v| v.get("sparse").is_none() && v.get("bufferView").is_some()),
            "catalog GLBs require dense embedded accessors",
        )?;
        // Validate using the unmodified input before rewriting the indices. Do
        // not call the importer's image decoder on any unsupported profile.
        let parsed = gltf::Gltf::from_slice(file)?;
        let mut drawn_vertices = 0usize;
        let mut drawn_triangles = 0usize;
        for mesh in parsed.nodes().filter_map(|node| node.mesh()) {
            for primitive in mesh.primitives() {
                let positions = primitive
                    .get(&gltf::Semantic::Positions)
                    .ok_or("catalog mesh has no POSITION accessor")?
                    .count();
                drawn_vertices = drawn_vertices.saturating_add(positions);
                drawn_triangles = drawn_triangles
                    .saturating_add(primitive.indices().map_or(positions, |a| a.count()) / 3);
            }
        }
        let scenes = array(&doc, "scenes")?;
        expect(
            scenes.len() == 1 && doc.get("scene").map(idx).transpose()?.unwrap_or(0) == 0,
            "a catalog GLB must have exactly one scene",
        )?;
        let roots = array(&scenes[0], "nodes")?
            .iter()
            .map(idx)
            .collect::<R<Vec<_>>>()?;
        expect(!roots.is_empty(), "asset scene has no root nodes")?;
        let mut seen = BTreeSet::new();
        let mut stack = roots.iter().map(|&i| (i, 1)).collect::<Vec<_>>();
        while let Some((i, depth)) = stack.pop() {
            expect(
                i < nodes.len() && depth <= 32 && seen.insert(i),
                "asset scene has repeated nodes, cycles, or excessive depth",
            )?;
            for child in array(&nodes[i], "children")? {
                stack.push((idx(&child)?, depth + 1));
            }
        }
        expect(
            seen.len() == nodes.len(),
            "all catalog GLB nodes, including rig joints, must belong to the scene",
        )?;
        let mut names = BTreeMap::new();
        for (i, n) in nodes.iter().enumerate() {
            if let Some(name) = n["name"].as_str() {
                expect(
                    name.len() <= 128,
                    "catalog GLB node names must be at most 128 bytes",
                )?;
                names
                    .entry(name.to_owned())
                    .and_modify(|v| *v = None)
                    .or_insert(Some(i));
            }
        }
        Ok(Self {
            doc,
            bytes: bin[..used as usize].to_vec(),
            roots,
            names,
            drawn_vertices,
            drawn_triangles,
        })
    }

    pub(super) fn node(&self, name: &str) -> R<usize> {
        self.names
            .get(name)
            .copied()
            .flatten()
            .ok_or_else(|| format!("missing or ambiguous GLB node {name:?}").into())
    }
}

pub(super) struct Assembly {
    pub(super) doc: Value,
    data: Vec<u8>,
    lights: Vec<Value>,
}
impl Assembly {
    pub(super) fn new() -> Self {
        let mut doc = json!({"asset":{"version":"2.0","generator":"Tramavelo catalog shot schema 1"}, "scene":0});
        for k in TABLES {
            doc[*k] = json!([]);
        }
        Self {
            doc,
            data: Vec::new(),
            lights: Vec::new(),
        }
    }
    pub(super) fn count(&self, key: &str) -> usize {
        self.doc[key]
            .as_array()
            .expect("initialized glTF table")
            .len()
    }
    pub(super) fn push(&mut self, key: &str, v: Value) {
        self.doc[key]
            .as_array_mut()
            .expect("initialized glTF table")
            .push(v);
    }
    pub(super) fn add_child(&mut self, parent: usize, child: usize) {
        let node = &mut self.doc["nodes"][parent];
        if node.get("children").is_none() {
            node["children"] = json!([]);
        }
        node["children"]
            .as_array_mut()
            .expect("validated children")
            .push(json!(child));
    }
    fn append(&mut self, bytes: &[u8]) -> R<usize> {
        while self.data.len() % 4 != 0 {
            self.data.push(0);
        }
        let start = self.data.len();
        expect(
            start.checked_add(bytes.len()).is_some_and(|n| n <= MAX_BIN),
            "shot binary buffer exceeds 32 MiB",
        )?;
        self.data.extend_from_slice(bytes);
        Ok(start)
    }
    pub(super) fn resources(&mut self, source: &Source) -> R<Bases> {
        let offsets: Bases = TABLES
            .iter()
            .map(|&k| (k, self.count(k)))
            .chain([("lights", self.lights.len())])
            .collect();
        let start = self.append(&source.bytes)?;
        self.lights
            .extend(array(&source.doc["extensions"][LIGHT], "lights")?);
        for &table in TABLES
            .iter()
            .filter(|&&k| !matches!(k, "nodes" | "skins" | "animations"))
        {
            for mut row in array(&source.doc, table)? {
                match table {
                    "bufferViews" => {
                        expect(
                            row["buffer"].as_u64() == Some(0),
                            "asset view refers to an external buffer",
                        )?;
                        let offset = row
                            .get("byteOffset")
                            .map(|v| v.as_u64().ok_or("invalid byteOffset"))
                            .transpose()?
                            .unwrap_or(0);
                        let len = row["byteLength"].as_u64().ok_or("invalid byteLength")?;
                        expect(
                            offset
                                .checked_add(len)
                                .is_some_and(|x| x <= source.bytes.len() as u64),
                            "asset buffer view exceeds GLB bytes",
                        )?;
                        row["byteOffset"] = json!(start as u64 + offset);
                    }
                    "accessors" => key(&mut row, "bufferView", offsets["bufferViews"])?,
                    "images" => key(&mut row, "bufferView", offsets["bufferViews"])?,
                    "textures" => {
                        key(&mut row, "source", offsets["images"])?;
                        key(&mut row, "sampler", offsets["samplers"])?;
                    }
                    "materials" => {
                        for k in ["normalTexture", "occlusionTexture", "emissiveTexture"] {
                            if let Some(t) = row.get_mut(k) {
                                key(t, "index", offsets["textures"])?;
                            }
                        }
                        if let Some(pbr) = row.get_mut("pbrMetallicRoughness") {
                            for k in ["baseColorTexture", "metallicRoughnessTexture"] {
                                if let Some(t) = pbr.get_mut(k) {
                                    key(t, "index", offsets["textures"])?;
                                }
                            }
                        }
                    }
                    "meshes" => {
                        for p in row["primitives"]
                            .as_array_mut()
                            .ok_or("expected mesh primitives")?
                        {
                            expect(
                                p.get("targets").is_none(),
                                "catalog GLBs do not support morph targets",
                            )?;
                            attributes(&mut p["attributes"], offsets["accessors"])?;
                            key(p, "indices", offsets["accessors"])?;
                            key(p, "material", offsets["materials"])?;
                        }
                    }
                    _ => {}
                }
                self.push(table, row);
            }
        }
        for k in ["extensionsUsed", "extensionsRequired"] {
            let src = array(&source.doc, k)?;
            let mut all = array(&self.doc, k)?;
            for v in src {
                if !all.contains(&v) {
                    all.push(v);
                }
            }
            if !all.is_empty() {
                self.doc[k] = json!(all);
            }
        }
        Ok(offsets)
    }

    pub(super) fn instantiate(
        &mut self,
        name: &str,
        source: &Source,
        res: &Bases,
    ) -> R<(usize, Vec<usize>)> {
        let first = self.count("nodes");
        let skin = self.count("skins");
        for (i, mut n) in array(&source.doc, "nodes")?.into_iter().enumerate() {
            let suffix = n["name"]
                .as_str()
                .filter(|x| !x.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("node-{i}"));
            n["name"] = json!(format!("{name}/{suffix}"));
            keys(&mut n, "children", first)?;
            for (field, base) in [
                ("mesh", res["meshes"]),
                ("camera", res["cameras"]),
                ("skin", skin),
            ] {
                key(&mut n, field, base)?;
            }
            if let Some(light) = n.get_mut("extensions").and_then(|v| v.get_mut(LIGHT)) {
                key(light, "light", res["lights"])?;
            }
            self.push("nodes", n);
        }
        for mut s in array(&source.doc, "skins")? {
            keys(&mut s, "joints", first)?;
            key(&mut s, "skeleton", first)?;
            key(&mut s, "inverseBindMatrices", res["accessors"])?;
            self.push("skins", s);
        }
        for (i, mut a) in array(&source.doc, "animations")?.into_iter().enumerate() {
            let suffix = a["name"]
                .as_str()
                .filter(|x| !x.is_empty())
                .map(str::to_owned)
                .unwrap_or_else(|| format!("clip-{i}"));
            a["name"] = json!(format!("{name}/{suffix}"));
            for sampler in a["samplers"]
                .as_array_mut()
                .ok_or("expected animation samplers")?
            {
                key(sampler, "input", res["accessors"])?;
                key(sampler, "output", res["accessors"])?;
            }
            for channel in a["channels"]
                .as_array_mut()
                .ok_or("expected animation channels")?
            {
                key(&mut channel["target"], "node", first)?;
            }
            self.push("animations", a);
        }
        Ok((first, source.roots.iter().map(|i| i + first).collect()))
    }
    pub(super) fn vectors<const N: usize>(&mut self, rows: &[[f32; N]], bounds: bool) -> R<usize> {
        let data = rows
            .iter()
            .flatten()
            .flat_map(|f| f.to_le_bytes())
            .collect::<Vec<_>>();
        let offset = self.append(&data)?;
        let view = self.count("bufferViews");
        self.push(
            "bufferViews",
            json!({"buffer":0,"byteOffset":offset,"byteLength":data.len()}),
        );
        let typ = match N {
            1 => "SCALAR",
            3 => "VEC3",
            4 => "VEC4",
            _ => unreachable!(),
        };
        let mut acc = json!({"bufferView":view,"componentType":5126,"count":rows.len(),"type":typ});
        if bounds {
            acc["min"] = json!(rows.first().ok_or("missing keys")?.as_slice());
            acc["max"] = json!(rows.last().ok_or("missing keys")?.as_slice());
        }
        let i = self.count("accessors");
        self.push("accessors", acc);
        Ok(i)
    }
    pub(super) fn finish(mut self, roots: &[usize]) -> R<Vec<u8>> {
        self.doc["scenes"] = json!([{"nodes":roots}]);
        self.doc["buffers"] = json!([{"byteLength":self.data.len()}]);
        if !self.lights.is_empty() {
            self.doc["extensions"] = json!({LIGHT:{"lights":self.lights}});
        }
        for k in TABLES {
            if self.count(k) == 0 {
                self.doc.as_object_mut().unwrap().remove(*k);
            }
        }
        let mut js = serde_json::to_vec(&self.doc)?;
        while js.len() % 4 != 0 {
            js.push(b' ');
        }
        expect(js.len() <= MAX_JSON, "shot GLB description exceeds 4 MiB")?;
        while self.data.len() % 4 != 0 {
            self.data.push(0);
        }
        let total = 28 + js.len() + self.data.len();
        let mut out = Vec::with_capacity(total);
        out.extend_from_slice(b"glTF\x02\x00\x00\x00");
        out.extend_from_slice(&(total as u32).to_le_bytes());
        for (label, data) in [(b"JSON", js), (b"BIN\0", self.data)] {
            out.extend_from_slice(&(data.len() as u32).to_le_bytes());
            out.extend_from_slice(label);
            out.extend_from_slice(&data);
        }
        Ok(out)
    }
}

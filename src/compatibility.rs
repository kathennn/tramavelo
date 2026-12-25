//! Structural GLB diagnostics. This module does not render frames or fetch URIs.
use crate::{read_glb_file, Asset};
use serde_json::{json, Value};
use std::{collections::BTreeSet, path::Path};

const MAX_JSON: usize = 16 * 1024 * 1024;
const MAX_ENTRIES: usize = 128;
const MAX_NOTES: usize = 128;

pub struct Report {
    bytes: Option<Vec<u8>>,
    pub inventory: Value,
    pub notes: Vec<Value>,
    pub omitted_notes: usize,
    blocker: Option<String>,
}

fn array(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or(&[])
}
fn name(item: &Value) -> Option<&str> {
    item["name"].as_str()
}
fn labels(items: &[Value], summarize: impl Fn(usize, &Value) -> Value) -> Value {
    json!({"count":items.len(),"entries_truncated":items.len()>MAX_ENTRIES,
        "entries":items.iter().take(MAX_ENTRIES).enumerate().map(|(i,v)| summarize(i,v)).collect::<Vec<_>>()})
}
fn named(items: &[Value]) -> Value {
    labels(items, |i, v| json!({"index":i,"name":name(v)}))
}
fn supported_ext(ext: &str) -> bool {
    matches!(
        ext,
        "KHR_lights_punctual" | "KHR_materials_emissive_strength" | "KHR_texture_transform"
    )
}
fn compression(ext: &str) -> bool {
    matches!(
        ext,
        "KHR_draco_mesh_compression" | "EXT_meshopt_compression" | "KHR_meshopt_compression"
    )
}

impl Report {
    pub fn inspect(path: &Path, check_render_camera: bool) -> Self {
        let mut report = Self {
            bytes: None,
            inventory: Value::Null,
            notes: Vec::new(),
            omitted_notes: 0,
            blocker: None,
        };
        let inspected = (|| -> Result<Vec<u8>, Box<dyn std::error::Error>> {
            let bytes = read_glb_file(path)?;
            let glb = gltf::binary::Glb::from_slice(&bytes)?;
            if glb.json.len() > MAX_JSON {
                return Err("GLB JSON exceeds the 16 MiB diagnostic limit".into());
            }
            let doc: Value = serde_json::from_slice(glb.json.as_ref())?;
            if !doc.is_object() {
                return Err("GLB JSON root must be an object".into());
            }
            report.scan(&doc, glb.bin.is_some(), check_render_camera);
            Ok(bytes)
        })();
        match inspected {
            Ok(bytes) => report.bytes = Some(bytes),
            Err(error) => report.block("invalid_glb", "", None, &error.to_string(), "Re-export a self-contained glTF Binary (.glb); check that the file finished copying."),
        }
        report
    }

    pub fn read_asset(&self) -> crate::Result<Asset> {
        if let Some(message) = self.blocking_message() {
            return Err(crate::err(message));
        }
        Asset::from_glb(
            self.bytes
                .as_deref()
                .ok_or_else(|| crate::err("no readable GLB"))?,
        )
    }

    pub fn blocking_message(&self) -> Option<&str> {
        self.blocker.as_deref()
    }

    pub fn block(
        &mut self,
        code: &str,
        path: &str,
        object: Option<&str>,
        message: &str,
        hint: &str,
    ) {
        self.note("blocking", code, path, object, message, hint);
    }

    fn note(
        &mut self,
        severity: &str,
        code: &str,
        path: &str,
        object: Option<&str>,
        message: &str,
        hint: &str,
    ) {
        if severity == "blocking" && self.blocker.is_none() {
            self.blocker = Some(message.to_owned());
        }
        if self.notes.len() < MAX_NOTES {
            self.notes.push(json!({"severity":severity,"code":code,"path":path,"name":object,"message":message,"hint":hint}));
        } else {
            self.omitted_notes += 1;
        }
    }

    fn scan(&mut self, doc: &Value, has_bin: bool, check_render_camera: bool) {
        let required: BTreeSet<_> = array(&doc["extensionsRequired"])
            .iter()
            .filter_map(Value::as_str)
            .collect();
        let extensions: BTreeSet<_> = array(&doc["extensionsUsed"])
            .iter()
            .filter_map(Value::as_str)
            .chain(required.iter().copied())
            .collect();
        let scenes = array(&doc["scenes"]);
        let cameras = array(&doc["cameras"]);
        let nodes = array(&doc["nodes"]);
        let meshes = array(&doc["meshes"]);
        let materials = array(&doc["materials"]);
        let textures = array(&doc["textures"]);
        let images = array(&doc["images"]);
        let animations = array(&doc["animations"]);
        let lights = array(&doc["extensions"]["KHR_lights_punctual"]["lights"]);
        self.inventory = json!({
            "default_scene":doc["scene"], "scenes":labels(scenes,|i,s|json!({"index":i,"name":name(s),"root_nodes":array(&s["nodes"]).len()})),
            "nodes":labels(nodes,|i,s|json!({"index":i,"name":name(s),"mesh":s["mesh"],"skin":s["skin"],"camera":s["camera"]})),
            "meshes":labels(meshes,|i,m|json!({"index":i,"name":name(m),"primitives":array(&m["primitives"]).len()})),
            "geometry":{"primitives":meshes.iter().map(|m|array(&m["primitives"]).len()).sum::<usize>(),"accessors":array(&doc["accessors"]).len(),"skins":array(&doc["skins"]).len()},
            "materials":labels(materials,|i,m|json!({"index":i,"name":name(m),"alpha_mode":m["alphaMode"].as_str().unwrap_or("OPAQUE"),"double_sided":m["doubleSided"].as_bool().unwrap_or(false)})),
            "textures":labels(textures,|i,t|json!({"index":i,"name":name(t),"image":t["source"],"sampler":t["sampler"]})),
            "images":labels(images,|i,m|json!({"index":i,"name":name(m),"mime_type":m["mimeType"],"embedded":m["bufferView"].is_u64()})),
            "lights":labels(lights,|i,l|json!({"index":i,"name":name(l),"kind":l["type"]})),
            "cameras":labels(cameras,|i,c|json!({"index":i,"name":name(c),"projection":c["type"]})),
            "animations":labels(animations,|i,a|json!({"index":i,"name":name(a),"channels":array(&a["channels"]).len(),"samplers":array(&a["samplers"]).len()})),
            "skins":named(array(&doc["skins"])),
            "extensions":extensions.iter().take(MAX_ENTRIES).map(|e|json!({"name":e,"required":required.contains(e),
                "support":if supported_ext(e) { if *e == "KHR_lights_punctual" {"approximated"} else {"supported"} } else if required.contains(e) {"blocking"} else {"ignored"}})).collect::<Vec<_>>(),
            "extension_count":extensions.len(),
        });
        if scenes.len() != 1 {
            self.block(
                "scene_count",
                "/scenes",
                None,
                "Expected exactly one exported scene",
                "In Blender export only the selected scene and include its objects and camera.",
            );
        }
        for (i, b) in array(&doc["buffers"]).iter().enumerate() {
            if b.get("uri").is_some() {
                self.block(
                    "external_buffer",
                    &format!("/buffers/{i}/uri"),
                    name(b),
                    "External or data-URI buffers are unsupported",
                    "Export glTF Binary (.glb) with a single internal BIN buffer.",
                );
            }
        }
        if !has_bin || array(&doc["buffers"]).len() != 1 {
            self.block(
                "internal_buffer",
                "/buffers",
                None,
                "A single internal GLB binary buffer is required",
                "Export glTF Binary (.glb) with geometry embedded.",
            );
        }
        for (i, a) in array(&doc["accessors"]).iter().enumerate() {
            if a.get("sparse").is_some() {
                self.block("sparse_accessor", &format!("/accessors/{i}/sparse"), name(a), "Sparse glTF accessor is unsupported", "Export dense attributes; disable sparse accessors in the exporter or convert the mesh first.");
            }
        }
        for (i, m) in meshes.iter().enumerate() {
            for (j, p) in array(&m["primitives"]).iter().enumerate() {
                let path = format!("/meshes/{i}/primitives/{j}");
                if !array(&p["targets"]).is_empty() {
                    self.block("morph_targets", &format!("{path}/targets"), name(m), "Mesh morph targets are unsupported", "Bake the shape-key pose to a mesh, or replace the deformation with supported skin or TRS animation.");
                }
                if p["mode"].as_u64().is_some_and(|m| m != 4) {
                    self.block(
                        "primitive_mode",
                        &format!("{path}/mode"),
                        name(m),
                        "Only triangle-list primitives are supported",
                        "Triangulate the mesh before exporting.",
                    );
                }
                if p["extensions"]["KHR_draco_mesh_compression"].is_object()
                    && !p["attributes"]["POSITION"]
                        .as_u64()
                        .and_then(|i| usize::try_from(i).ok())
                        .and_then(|i| array(&doc["accessors"]).get(i))
                        .is_some_and(|a| a["bufferView"].is_u64())
                {
                    self.block(
                        "compressed_geometry",
                        &format!("{path}/extensions/KHR_draco_mesh_compression"),
                        name(m),
                        "Draco geometry has no ordinary POSITION buffer fallback",
                        "Disable Draco compression and export an uncompressed GLB.",
                    );
                }
                if p["attributes"].get("NORMAL").is_none()
                    && p["attributes"].get("POSITION").is_some()
                {
                    self.note(
                        "approximated",
                        "generated_normals",
                        &format!("{path}/attributes"),
                        name(m),
                        "Missing normals are generated by smoothing the mesh",
                        "Export normals to preserve authored edge shading.",
                    );
                }
            }
        }
        for (i, m) in materials.iter().enumerate() {
            if m["alphaMode"] == "BLEND" {
                self.note("approximated", "blend_shadow_limit", &format!("/materials/{i}/alphaMode"), name(m), "BLEND composites color but does not cast transparent shadows", "Check a still if colored or partial shadows are important; refraction and transmission are not simulated.");
            }
        }
        let has_perspective = nodes.iter().any(|n| {
            n["camera"]
                .as_u64()
                .and_then(|i| usize::try_from(i).ok())
                .and_then(|i| cameras.get(i))
                .is_some_and(|v| v["type"] == "perspective")
        });
        for (i, c) in cameras.iter().enumerate() {
            if c["type"] == "orthographic" {
                self.note(if check_render_camera && !has_perspective {"blocking"} else {"ignored"}, "orthographic_camera", &format!("/cameras/{i}/type"), name(c), "Orthographic rendering is unsupported", "Export or explicitly select a perspective camera. Use --asset-only if checking just the asset.");
            }
        }
        for (i, clip) in animations.iter().enumerate() {
            for (j, ch) in array(&clip["channels"]).iter().enumerate() {
                if ch["target"]["path"] == "weights" {
                    self.block(
                        "animated_morph_weights",
                        &format!("/animations/{i}/channels/{j}/target/path"),
                        name(clip),
                        "Animated morph weights are unsupported",
                        "Bake shape-key animation or transfer the deformation to a supported skin.",
                    );
                }
            }
        }
        for (i, im) in images.iter().enumerate() {
            if !im["bufferView"].is_u64()
                || !matches!(im["mimeType"].as_str(), Some("image/png" | "image/jpeg"))
            {
                self.block(
                    "image_format",
                    &format!("/images/{i}"),
                    name(im),
                    "Textures must be embedded PNG or JPEG images",
                    "Pack textures, convert unrecognized formats, and export glTF Binary (.glb).",
                );
            }
        }
        for ext in extensions {
            let path = if required.contains(ext) {
                "/extensionsRequired"
            } else {
                "/extensionsUsed"
            };
            if supported_ext(ext) {
                if ext == "KHR_lights_punctual" && !lights.is_empty() {
                    self.note("approximated", "punctual_light_model", path, Some(ext), "Punctual lights use the renderer's direct-light approximation", "Check a test still before rendering; Blender light and color settings may differ.");
                }
            } else if required.contains(ext) {
                let (code, hint) = if compression(ext) {
                    (
                        "compressed_geometry",
                        "Disable Draco or Meshopt compression and export an uncompressed GLB.",
                    )
                } else {
                    ("required_extension", "Disable this required exporter extension or bake the effect into the supported inputs.")
                };
                self.block(
                    code,
                    path,
                    Some(ext),
                    "Required extension is not supported",
                    hint,
                );
            } else {
                self.note("ignored","optional_extension",path,Some(ext),"Optional extension is not used; only standard fallback data are checked", "Check whether the fallback preserves the intended look, or disable the extension before export.");
            }
        }
    }
}

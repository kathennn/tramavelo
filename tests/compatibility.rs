use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};

const BIN: &str = env!("CARGO_BIN_EXE_tramavelo");
const FIX: &str = "tests/fixtures/triangle.glb";

struct Cases(PathBuf);
impl Cases {
    fn new(label: &str) -> Self {
        let path = std::env::temp_dir().join(format!(
            "tramavelo-compatibility-{}-{label}",
            std::process::id()
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn mutate(&self, label: &str, change: impl FnOnce(&mut Value)) -> PathBuf {
        let file = fs::read(FIX).unwrap();
        let n = u32::from_le_bytes(file[12..16].try_into().unwrap()) as usize;
        let mut doc: Value = serde_json::from_slice(&file[20..20 + n]).unwrap();
        change(&mut doc);
        let mut j = serde_json::to_vec(&doc).unwrap();
        j.resize(j.len().next_multiple_of(4), b' ');
        let bytes = &file[20 + n..];
        let mut out = b"glTF".to_vec();
        for x in [
            2,
            (20 + j.len() + bytes.len()) as u32,
            j.len() as u32,
            0x4e4f534a,
        ] {
            out.extend(x.to_le_bytes());
        }
        out.extend(j);
        out.extend(bytes);
        let path = self.0.join(format!("{label}.glb"));
        fs::write(&path, out).unwrap();
        path
    }
}
impl Drop for Cases {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn report(cmd: &str, path: &Path, extra: &[&str]) -> (Output, Value) {
    let output = Command::new(BIN)
        .arg(cmd)
        .arg(path)
        .args(["--format", "json"])
        .args(extra)
        .output()
        .unwrap();
    let report = serde_json::from_slice(&output.stdout)
        .unwrap_or_else(|e| panic!("not JSON: {e}: {}", String::from_utf8_lossy(&output.stderr)));
    (output, report)
}
fn diagnostic<'a>(v: &'a Value, code: &str) -> &'a Value {
    v["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .find(|d| d["code"] == code)
        .unwrap_or_else(|| panic!("missing {code}: {v}"))
}
fn blocked(path: &Path, code: &str, pointer: &str) {
    for cmd in ["inspect", "validate"] {
        let (out, d) = report(cmd, path, &[]);
        assert_eq!(out.status.code(), Some(1));
        assert_eq!(d["ok"], false);
        let found = diagnostic(&d, code);
        assert_eq!(found["path"], pointer);
        assert_eq!(found["severity"], "blocking");
        assert!(found["hint"].as_str().is_some_and(|p| !p.is_empty()));
    }
}

#[test]
fn valid_inventory_keeps_legacy_fields_and_no_warnings() {
    for cmd in ["inspect", "validate"] {
        let (out, d) = report(cmd, Path::new(FIX), &[]);
        assert!(out.status.success());
        assert_eq!(d["compatibility_schema"], 1);
        assert_eq!(d["ok"], true);
        assert_eq!(d["triangles"], 1);
        assert_eq!(d["cameras"][0]["name"], "TestCamera");
        assert_eq!(d["inventory"]["geometry"]["primitives"], 1);
        assert_eq!(d["inventory"]["materials"]["count"], 1);
        assert_eq!(d["inventory"]["textures"]["count"], 0);
        assert_eq!(d["inventory"]["lights"]["count"], 0);
        assert_eq!(d["inventory"]["animations"]["count"], 1);
        assert_eq!(d["diagnostics"], json!([]));
    }
    let text = Command::new(BIN).args(["inspect", FIX]).output().unwrap();
    let s = String::from_utf8_lossy(&text.stdout);
    assert!(
        s.contains("scenes: 1") && s.contains("animations: 1") && s.contains("No frames written.")
    );
}

#[test]
fn report_actionable_unsupported_features_without_rendering() {
    let c = Cases::new("blockers");
    blocked(&c.mutate("sparse", |d|d["accessors"][0]["sparse"]=json!({"count":1,"indices":{"bufferView":2,"componentType":5123},"values":{"bufferView":0}})), "sparse_accessor","/accessors/0/sparse");
    blocked(
        &c.mutate("morph", |d| {
            d["meshes"][0]["primitives"][0]["targets"] = json!([{"POSITION":0}])
        }),
        "morph_targets",
        "/meshes/0/primitives/0/targets",
    );
    blocked(
        &c.mutate("draco", |d| {
            d["extensionsUsed"] = json!(["KHR_draco_mesh_compression"]);
            d["extensionsRequired"] = json!(["KHR_draco_mesh_compression"]);
        }),
        "compressed_geometry",
        "/extensionsRequired",
    );
    blocked(
        &c.mutate("meshopt", |d| {
            d["extensionsUsed"] = json!(["EXT_meshopt_compression"]);
            d["extensionsRequired"] = json!(["EXT_meshopt_compression"]);
        }),
        "compressed_geometry",
        "/extensionsRequired",
    );
    let blend = c.mutate("blend", |d| d["materials"][0]["alphaMode"] = json!("BLEND"));
    let (out, v) = report("validate", &blend, &[]);
    assert!(out.status.success());
    assert_eq!(
        diagnostic(&v, "blend_shadow_limit")["severity"],
        "approximated"
    );
    let orth=c.mutate("ortho", |d| d["cameras"][0]=json!({"name":"Ortho","type":"orthographic","orthographic":{"xmag":1,"ymag":1,"znear":0.1,"zfar":10}}));
    blocked(&orth, "orthographic_camera", "/cameras/0/type");
    let (out, v) = report("validate", &orth, &["--asset-only"]);
    assert!(out.status.success());
    assert_eq!(diagnostic(&v, "orthographic_camera")["severity"], "ignored");
    assert!(fs::read_dir(&c.0)
        .unwrap()
        .all(|e| e.unwrap().path().extension().unwrap() == "glb"));
}

#[test]
fn optional_extensions_do_not_hide_loader_diagnostics() {
    let c = Cases::new("fallbacks");
    let optional = c.mutate("optional", |d| {
        d["extensionsUsed"] = json!(["KHR_materials_sheen"])
    });
    let (out, d) = report("inspect", &optional, &[]);
    assert!(out.status.success());
    assert_eq!(diagnostic(&d, "optional_extension")["severity"], "ignored");
    assert_eq!(d["inventory"]["extensions"][0]["support"], "ignored");
    let missing = c.mutate("no-normals", |d| {
        d["meshes"][0]["primitives"][0]["attributes"]
            .as_object_mut()
            .unwrap()
            .remove("NORMAL");
    });
    let (out, v) = report("inspect", &missing, &[]);
    assert!(out.status.success());
    assert_eq!(
        diagnostic(&v, "generated_normals")["severity"],
        "approximated"
    );
    let broken = c.0.join("broken.glb");
    fs::write(&broken, b"glTF").unwrap();
    blocked(&broken, "invalid_glb", "");
    let (out, v) = report("validate", Path::new(FIX), &["--camera", "missing"]);
    assert_eq!(out.status.code(), Some(1));
    assert_eq!(diagnostic(&v, "camera_selection")["name"], "missing");
}

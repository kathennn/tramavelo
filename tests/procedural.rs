use glam::Vec3;
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
use tramavelo::{Asset, Pose};

const EXAMPLE: &str = include_str!("../examples/procedural/beacon-keeper.json");
static UNIQUE: AtomicUsize = AtomicUsize::new(0);
struct Work(PathBuf);
impl Work {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "tramavelo-procedural-{}-{}",
            std::process::id(),
            UNIQUE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn call(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_tramavelo"))
            .env_clear()
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
    fn put(&self, name: &str, bytes: impl AsRef<[u8]>) {
        fs::write(self.0.join(name), bytes).unwrap();
    }
    fn read(&self, name: impl AsRef<Path>) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
    }
    fn exists(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn ok(out: Output) -> Value {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}
fn fails(out: Output, why: &str) {
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && stderr.contains(why),
        "wanted {why:?}; got {stderr:?}"
    );
}
fn center(pose: &Pose, name: &str) -> Vec3 {
    let node = pose.instances.iter().find(|i| i.name == name).unwrap();
    let pts = &node.primitives[0].vertices;
    pts.iter().map(|v| v.position).sum::<Vec3>() / pts.len() as f32
}
fn near(actual: Vec3, expected: Vec3) {
    assert!(
        actual.abs_diff_eq(expected, 0.0015),
        "{actual:?} vs {expected:?}"
    );
}
fn scene() -> Value {
    serde_json::from_str(EXAMPLE).unwrap()
}

#[test]
fn fresh_cli_builds_same_self_contained_glb_twice_and_renders_the_figure() {
    let w = Work::new();
    w.put("test.json", EXAMPLE);
    let check = ok(w.call(&["scene", "check", "test.json", "--format", "json"]));
    assert_eq!(fs::read_dir(&w.0).unwrap().count(), 1);
    let a = ok(w.call(&[
        "scene",
        "build",
        "test.json",
        "--output",
        "figure.glb",
        "--format",
        "json",
    ]));
    assert_eq!(a["expanded_triangles"], check["expanded_triangles"]);
    assert_eq!(a["animations"], 1);
    assert_eq!(a["lights"], 3);
    ok(w.call(&[
        "scene",
        "build",
        "test.json",
        "--output",
        "copy.glb",
        "--format",
        "json",
    ]));
    let bytes = w.read("figure.glb");
    assert_eq!(bytes, w.read("copy.glb"));
    let document = gltf::Gltf::from_slice(&bytes).unwrap();
    assert!(document
        .document
        .buffers()
        .all(|b| matches!(b.source(), gltf::buffer::Source::Bin)));
    assert_eq!(document.document.images().len(), 0);
    assert_eq!(document.document.scenes().len(), 1);
    let split = |name: &str| {
        document
            .document
            .nodes()
            .find(|n| n.name() == Some(name))
            .unwrap()
            .mesh()
            .unwrap()
            .index()
    };
    assert_eq!(split("beacon_near/beacon"), split("beacon_far/beacon"));
    fails(
        w.call(&["scene", "build", "test.json", "--output", "figure.glb"]),
        "already exists",
    );
    assert_eq!(w.read("figure.glb"), bytes);
    let render = ok(w.call(&[
        "render",
        "figure.glb",
        "--camera",
        "camera",
        "--clip",
        "Signal",
        "--output",
        "frames",
        "--frames",
        "0..=4",
        "--size",
        "120x80",
        "--fps",
        "2",
        "--quality",
        "preview",
        "--threads",
        "2",
        "--format",
        "json",
    ]));
    assert_eq!(render["frames"], 5);
    let img = |index| {
        let path = w.0.join(format!("frames/frame-{index:06}.png"));
        let png = imgdec::open(path).unwrap().to_rgb8();
        assert_eq!(png.dimensions(), (120, 80));
        assert!(png
            .pixels()
            .any(|p| p[0] > 145 && p[0] > p[1] && p[0] > p[2]));
        png.into_raw()
    };
    let (start, mid, end) = (img(0), img(2), img(4));
    for (a, b) in [(&start, &mid), (&mid, &end), (&start, &end)] {
        assert!(
            a.chunks_exact(3)
                .zip(b.chunks_exact(3))
                .filter(|(a, b)| a != b)
                .count()
                > 80
        );
    }
}

#[test]
fn authored_camera_and_articulated_hierarchy_match_multiple_sample_poses() {
    let w = Work::new();
    w.put("test.json", EXAMPLE);
    ok(w.call(&[
        "scene",
        "build",
        "test.json",
        "--output",
        "figure.glb",
        "--format",
        "json",
    ]));
    let asset = Asset::read(&w.0.join("figure.glb")).unwrap();
    assert_eq!(asset.clips().collect::<Vec<_>>(), vec![("Signal", 0., 2.)]);
    // World-space reference: rotate the forearm about the elbow and the whole arm
    // about the shoulder, then rotate the keeper 10° about the vertical axis.
    let rows = [
        (0., [3.55, 3.55, 7.1], [-0.055684, 1.429605, -0.003006]),
        (0.5, [3.46, 3.52, 7.0], [0.252297, 1.569977, -0.057312]),
        (1., [3.37, 3.49, 6.9], [0.615959, 2.478950, -0.121435]),
        (1.5, [3.335, 3.475, 6.85], [0.574555, 2.586041, -0.114134]),
        (2., [3.3, 3.46, 6.8], [-0.055684, 1.429605, -0.003006]),
    ];
    for (t, eye, palm) in rows {
        let pose = asset.pose(Some(0), t).unwrap();
        let (camera, _, matrix) = &pose.cameras[0];
        assert_eq!(camera, "camera");
        near(matrix.transform_point3(Vec3::ZERO), eye.into());
        near(center(&pose, "keeper/right_arm/elbow/palm"), palm.into());
        near(
            center(&pose, "beacon_far/beacon"),
            Vec3::new(1.58, 0.185 + 1.223 * 0.7, -1.15),
        );
        assert_eq!(pose.lights.len(), 3);
        if t == 0. {
            let forward = matrix.transform_vector3(-Vec3::Z).normalize();
            near(
                forward,
                (Vec3::new(0.18, 1.36, 0.15) - Vec3::from_array(eye)).normalize(),
            );
        }
    }
}

#[test]
fn invalid_specs_cannot_publish_an_output() {
    let w = Work::new();
    let rejected = |data: Value, why: &str| {
        w.put("bad.json", data.to_string());
        fails(w.call(&["scene", "check", "bad.json"]), why);
        fails(
            w.call(&["scene", "build", "bad.json", "--output", "absent.glb"]),
            why,
        );
        assert!(!w.exists("absent.glb"));
    };
    let mut bad = scene();
    bad["schema"] = json!(2);
    rejected(bad, "unsupported procedural scene schema");
    let mut bad = scene();
    bad["nodes"][0]["scale"] = json!([1., 0., 1.]);
    rejected(bad, "invalid transform");
    let mut bad = scene();
    bad["nodes"][1]["primitive"]["segments"] = json!(65);
    rejected(bad, "8..=64");
    let mut bad = scene();
    bad["nodes"][1]["primitive"]["material"] = json!("missing");
    rejected(bad, "missing material");
    let mut bad = scene();
    bad["nodes"][4]["group"] = json!("missing");
    rejected(bad, "missing group");
    let mut bad = scene();
    bad["materials"]["ice"]["texture"] = json!("unavailable.png");
    rejected(bad, "unknown field `texture`");
    let mut bad = scene();
    bad["groups"]["unused"] = json!([{"id":"cycle","group":"unused"}]);
    rejected(bad, "group cycle");
    let mut bad = scene();
    bad["nodes"][0]["children"] = json!([{"id":"same"},{"id":"same"}]);
    rejected(bad, "duplicate sibling");
    let mut bad = scene();
    bad["animations"]["Signal"][0]["target"] = json!("keeper/banana");
    rejected(bad, "targets missing node");
    let mut bad = scene();
    bad["animations"]["Signal"][0]["keys"][1]["time"] = json!(0.);
    rejected(bad, "strictly increasing");
    let mut bad = scene();
    bad["nodes"][14]["camera"]["look_at"] = bad["nodes"][14]["translation"].clone();
    rejected(bad, "invalid look_at");
    let mut bad = scene();
    bad["nodes"].as_array_mut().unwrap().extend((0..650).map(|i|json!({"id":format!("extra-{i}"),"primitive":{"shape":"sphere","material":"ice","segments":64}})));
    rejected(bad, "expanded mesh budget");
    w.put("bad.json", vec![b' '; 1024 * 1024 + 1]);
    fails(
        w.call(&["scene", "build", "bad.json", "--output", "absent.glb"]),
        "under 1 MiB",
    );
    assert!(!w.exists("absent.glb"));
}

use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
use tramavelo::Asset;

static SERIAL: AtomicUsize = AtomicUsize::new(0);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let n = SERIAL.fetch_add(1, Ordering::Relaxed);
        let p =
            std::env::temp_dir().join(format!("tramavelo-catalog-test-{}-{n}", std::process::id()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn cli(dir: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tramavelo"))
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap()
}
fn ok(out: Output) -> Vec<u8> {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}
fn bad(out: Output, term: &str) {
    let error = String::from_utf8_lossy(&out.stderr);
    assert!(!out.status.success() && error.contains(term), "{error}");
}
fn fixture(root: &Path) -> PathBuf {
    let out = root.join("project");
    ok(Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/catalog/make.py"))
        .arg(env!("CARGO_BIN_EXE_tramavelo"))
        .arg(&out)
        .output()
        .unwrap());
    out
}
fn read(p: &Path) -> Value {
    serde_json::from_slice(&fs::read(p).unwrap()).unwrap()
}
fn write(p: &Path, v: &Value) {
    fs::write(p, serde_json::to_vec(v).unwrap()).unwrap();
}
fn doc(p: &Path) -> Value {
    let bytes = fs::read(p).unwrap();
    let glb = gltf::binary::Glb::from_slice(&bytes).unwrap();
    serde_json::from_slice(&glb.json).unwrap()
}
fn node(d: &Value, name: &str) -> usize {
    d["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .position(|x| x["name"] == name)
        .unwrap()
}

#[test]
fn cast_resource_reuse_skin_and_grip_survive_independently_authored_shots() {
    let s = Scratch::new();
    let p = fixture(&s.0);
    let wide = doc(&p.join("wide.glb"));
    let pov = doc(&p.join("pov.glb"));
    assert_eq!(
        wide["meshes"].as_array().unwrap().len(),
        pov["meshes"].as_array().unwrap().len()
    );
    assert_eq!(
        wide["nodes"][node(&wide, "spare/case")]["mesh"],
        wide["nodes"][node(&wide, "sample/case")]["mesh"]
    );
    assert_eq!(
        wide["skins"][0]["joints"][0],
        node(&wide, "keeper/torso/upper")
    );
    assert_eq!(
        pov["skins"][0]["joints"][1],
        node(&pov, "keeper/torso/upper/elbow")
    );
    assert_ne!(wide["skins"][0]["inverseBindMatrices"], Value::Null);
    let assets = [("wide", &wide), ("pov", &pov)]
        .map(|(name, _)| Asset::read(&p.join(format!("{name}.glb"))).unwrap());
    assert!(assets[0]
        .clips()
        .any(|(n, min, max)| n == "rest_pose" && min == 0. && max == 0.));
    let mut reference = Vec::new();
    for (shot, asset, d) in [("wide", &assets[0], &wide), ("pov", &assets[1], &pov)] {
        let clip = asset
            .clips()
            .position(|(a, _, _)| a == "interaction")
            .unwrap();
        let points = [0., 1., 1.5, 2., 2.5, 3., 3.35, 4.];
        let mut positions = Vec::new();
        for &t in &points {
            let pose = asset.pose(Some(clip), t).unwrap();
            let grip = pose.transform[node(d, "hand/grip")].w_axis.truncate();
            let prop = pose.transform[node(d, "sample")].w_axis.truncate();
            if (1. ..=3.35).contains(&t) {
                assert!(grip.distance(prop) < 1e-6, "{shot} at {t}: detached");
            }
            if t == 4. {
                assert!(grip.distance(prop) > 0.20, "release is not separated");
            }
            positions.push([grip.to_array(), prop.to_array()]);
        }
        let start = asset.pose(Some(clip), 0.).unwrap();
        let show = asset.pose(Some(clip), 2.).unwrap();
        let vertex = |p: &tramavelo::Pose| {
            p.instances
                .iter()
                .find(|x| x.name == "keeper/sleeve")
                .unwrap()
                .primitives[0]
                .vertices
                .last()
                .unwrap()
                .position
        };
        assert!(
            vertex(&start).distance(vertex(&show)) > 0.01,
            "skin should deform"
        );
        if reference.is_empty() {
            reference = positions;
        } else {
            assert_eq!(
                positions, reference,
                "cut must preserve the same world-space pose"
            );
        }
        let output = format!("{shot}-cut.png");
        let glb = format!("{shot}.glb");
        let camera = format!("stage/{shot}");
        ok(cli(
            &p,
            &[
                "render",
                &glb,
                "--camera",
                &camera,
                "--clip",
                "interaction",
                "--fps",
                "2",
                "--frames",
                "4..=4",
                "--size",
                "72x90",
                "--quality",
                "preview",
                "--threads",
                "1",
                "--output",
                &output,
            ],
        ));
    }
    assert_ne!(
        fs::read(p.join("wide-cut.png")).unwrap(),
        fs::read(p.join("pov-cut.png")).unwrap()
    );
    ok(cli(
        &p,
        &[
            "scene",
            "shot",
            "build",
            "pov.json",
            "--catalog",
            "catalog.json",
            "--output",
            "rebuild.glb",
        ],
    ));
    assert_eq!(
        fs::read(p.join("pov.glb")).unwrap(),
        fs::read(p.join("rebuild.glb")).unwrap()
    );
}

#[test]
fn rejects_escaping_missing_symlink_assets_bad_anchors_and_cycles_without_output() {
    let s = Scratch::new();
    let p = fixture(&s.0);
    let path = p.join("catalog.json");
    let c = read(&path);
    let original = p.join("wide.json");
    let shot = read(&original);
    fs::copy(p.join("assets/prism.glb"), s.0.join("outside.glb")).unwrap();
    for (value, why) in [
        ("../outside.glb", "project-relative"),
        ("assets/absent.glb", "absent.glb"),
        ("/tmp/outside.glb", "project-relative"),
        ("assets\\prism.glb", "project-relative"),
    ] {
        let mut next = c.clone();
        next["assets"]["prism"]["path"] = json!(value);
        write(&path, &next);
        bad(
            cli(
                &p,
                &[
                    "scene",
                    "shot",
                    "build",
                    "wide.json",
                    "--catalog",
                    "catalog.json",
                    "--output",
                    "bad.glb",
                ],
            ),
            why,
        );
        assert!(!p.join("bad.glb").exists());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(s.0.join("outside.glb"), p.join("assets/linked.glb")).unwrap();
        let mut next = c.clone();
        next["assets"]["prism"]["path"] = json!("assets/linked.glb");
        write(&path, &next);
        bad(
            cli(
                &p,
                &[
                    "scene",
                    "shot",
                    "build",
                    "wide.json",
                    "--catalog",
                    "catalog.json",
                    "--output",
                    "bad.glb",
                ],
            ),
            "symlinks",
        );
    }
    write(&path, &c);
    let mut bad_shot = shot.clone();
    bad_shot["instances"][1]["attach"] = json!({"instance":"sample","anchor":"root"});
    write(&original, &bad_shot);
    bad(
        cli(
            &p,
            &[
                "scene",
                "shot",
                "build",
                "wide.json",
                "--catalog",
                "catalog.json",
                "--output",
                "bad.glb",
            ],
        ),
        "attachment cycle",
    );
    let mut bad_shot = shot.clone();
    bad_shot["instances"][2]["attach"]["anchor"] = json!("unlisted");
    write(&original, &bad_shot);
    bad(
        cli(
            &p,
            &[
                "scene",
                "shot",
                "build",
                "wide.json",
                "--catalog",
                "catalog.json",
                "--output",
                "bad.glb",
            ],
        ),
        "unknown attachment anchor",
    );
    write(&original, &shot);
    bad(
        cli(
            &p,
            &[
                "scene",
                "shot",
                "build",
                "wide.json",
                "--catalog",
                "catalog.json",
                "--output",
                "wide.glb",
            ],
        ),
        "new .glb",
    );
    assert!(!p.join("bad.glb").exists());
}

#[test]
fn remaps_existing_embedded_textures_and_animation_clips() {
    let s = Scratch::new();
    let p = &s.0;
    let fixtures = Path::new(env!("CARGO_MANIFEST_DIR"));
    fs::copy(
        fixtures.join("tests/golden/scenes/normals-uv.glb"),
        p.join("texture.glb"),
    )
    .unwrap();
    fs::copy(
        fixtures.join("tests/fixtures/triangle.glb"),
        p.join("original.glb"),
    )
    .unwrap();
    write(
        &p.join("catalog.json"),
        &json!({"schema":1,"assets":{"texture":{"kind":"prop","path":"texture.glb"},"rig":{"kind":"character","path":"original.glb"}}}),
    );
    write(
        &p.join("p.json"),
        &json!({"schema":1,"instances":[{"id":"rig","asset":"rig"},{"id":"decor","asset":"texture","translation":[3,0,0]}]}),
    );
    ok(cli(
        p,
        &[
            "scene",
            "shot",
            "build",
            "p.json",
            "--catalog",
            "catalog.json",
            "--output",
            "mixed.glb",
        ],
    ));
    let d = doc(&p.join("mixed.glb"));
    assert!(!d["images"].as_array().unwrap().is_empty());
    let asset = Asset::read(&p.join("mixed.glb")).unwrap();
    let n = asset
        .clips()
        .position(|(n, _, _)| n == "rig/Slide")
        .unwrap();
    let first = asset.pose(Some(n), 0.).unwrap();
    let last = asset.pose(Some(n), 1.).unwrap();
    let x = |p: &tramavelo::Pose| {
        p.instances
            .iter()
            .find(|i| i.name == "rig/Triangle")
            .unwrap()
            .primitives[0]
            .vertices
            .first()
            .unwrap()
            .position
            .x
    };
    assert!((x(&last) - x(&first) - 0.4).abs() < 1e-5);
}

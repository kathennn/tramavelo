use glam::{Mat4, Vec3};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

static SERIAL: AtomicUsize = AtomicUsize::new(0);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let id = SERIAL.fetch_add(1, Ordering::Relaxed);
        let p = std::env::temp_dir().join(format!(
            "tramavelo-cinematic-test-{}-{id}",
            std::process::id()
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn cli(p: &Path, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_tramavelo"))
        .current_dir(p)
        .args(args)
        .output()
        .unwrap()
}
fn ok(o: Output) -> Vec<u8> {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}
fn err(o: Output, want: &str) {
    let text = String::from_utf8_lossy(&o.stderr);
    assert!(!o.status.success() && text.contains(want), "{text}");
}
fn put(p: &Path, v: &Value) {
    fs::write(p, serde_json::to_vec(v).unwrap()).unwrap();
}
fn fixture(s: &Scratch) -> Value {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/cinematic");
    fs::copy(dir.join("stage.json"), s.0.join("stage.json")).unwrap();
    ok(cli(
        &s.0,
        &["scene", "build", "stage.json", "--output", "beacon.glb"],
    ));
    let mut doc: Value =
        serde_json::from_slice(&fs::read(dir.join("sequence.json")).unwrap()).unwrap();
    doc["width"] = json!(90);
    doc["height"] = json!(160);
    put(&s.0.join("p.json"), &doc);
    doc
}
fn report(p: &Path, frame: usize) -> Value {
    let raw = ok(cli(
        p,
        &[
            "scene",
            "sequence",
            "inspect",
            "p.json",
            "--format",
            "json",
            "--frame",
            &frame.to_string(),
        ],
    ));
    serde_json::from_slice::<Value>(&raw).unwrap()["sample"].clone()
}
fn scalar(v: &Value) -> f64 {
    v.as_f64().unwrap()
}
fn point(report: &Value, p: Vec3) -> [f32; 2] {
    let matrix: [f32; 16] = serde_json::from_value(report["camera_world_columns"].clone()).unwrap();
    let view = Mat4::from_cols_array(&matrix).inverse().transform_point3(p);
    assert!(view.z < 0.);
    let height = (scalar(&report["vertical_fov_deg"]).to_radians() * 0.5).tan() as f32;
    [
        0.5 + 0.5 * view.x / (-view.z * height * scalar(&report["aspect"]) as f32),
        0.5 - 0.5 * view.y / (-view.z * height),
    ]
}
fn preview(p: &Path, doc: &str, f: usize, out: &str) {
    ok(cli(
        p,
        &[
            "scene",
            "sequence",
            "preview",
            doc,
            "--frame",
            &f.to_string(),
            "--output",
            out,
        ],
    ));
}
fn rgb(p: &Path) -> Vec<u8> {
    imgdec::open(p).unwrap().to_rgb8().into_raw()
}

#[test]
fn cinematography_changes_screen_scale_with_true_view_and_keeps_exact_cut_clock() {
    let s = Scratch::new();
    let doc = fixture(&s);
    let points = [0, 7, 8, 14, 15, 17, 23].map(|f| report(&s.0, f));
    assert_eq!(
        points.each_ref().map(|p| p["shot"].as_str().unwrap()),
        ["reveal", "reveal", "wide", "wide", "close", "close", "close"]
    );
    assert_eq!(
        points
            .each_ref()
            .map(|p| p["local_frame"].as_u64().unwrap()),
        [0, 7, 0, 6, 0, 2, 8]
    );
    assert_eq!(
        points
            .each_ref()
            .map(|p| p["source_frame"].as_u64().unwrap()),
        [0, 7, 8, 14, 15, 17, 23]
    );
    assert!((scalar(&points[4]["source_seconds"]) - 2.5).abs() < 1e-6);
    assert!(
        (scalar(&points[3]["exposure_ev"]) - 0.3).abs() < 1e-6
            && (scalar(&points[4]["exposure_ev"]) - 0.1).abs() < 1e-6
    );
    assert!(
        (scalar(&points[4]["exposure_multiplier"]) / scalar(&points[3]["exposure_multiplier"])
            - 2f64.powf(-0.2))
        .abs()
            < 1e-6
    );
    let obj = Vec3::new(0., 1.03, 0.1);
    let top = Vec3::new(0., 1.45, 0.1);
    let foreground = Vec3::new(-0.43, 1.0, 0.88);
    let projected_height = |r: &Value| (point(r, top)[1] - point(r, obj)[1]).abs();
    assert!(projected_height(&points[3]) > projected_height(&points[2]) * 1.10);
    assert!(projected_height(&points[6]) > projected_height(&points[4]) * 1.20);
    let obj = Vec3::new(0., 0.94, 0.08);
    let foreground_drift =
        (point(&points[0], foreground)[0] - point(&points[1], foreground)[0]).abs();
    let object_drift = (point(&points[0], obj)[0] - point(&points[1], obj)[0]).abs();
    assert!(
        foreground_drift > 0.05 && object_drift < 0.0001,
        "foreground drift {foreground_drift}, object drift {object_drift}"
    );
    assert_eq!(
        scalar(&points[4]["light_overrides"]["practical"]["intensity"]),
        16.
    );
    assert_eq!(
        scalar(&points[5]["light_overrides"]["practical"]["intensity"]),
        88.
    );
    assert_eq!(
        scalar(&points[6]["light_overrides"]["practical"]["intensity"]),
        42.
    );
    let keys: Value =
        serde_json::from_slice(&ok(cli(&s.0, &["scene", "sequence", "expand", "p.json"]))).unwrap();
    let mut expanded = doc.clone();
    for (i, name) in ["reveal", "wide", "close"].into_iter().enumerate() {
        expanded["shots"][i]["framing"] = keys["framing_by_shot"][name].clone();
    }
    put(&s.0.join("expanded.json"), &expanded);
    ok(cli(
        &s.0,
        &[
            "scene",
            "sequence",
            "render",
            "p.json",
            "--threads",
            "2",
            "--output",
            "frames",
        ],
    ));
    assert_eq!(fs::read_dir(s.0.join("frames")).unwrap().count(), 24);
    for n in [7, 8, 14, 15, 17, 23] {
        let name = format!("expanded-{n}.png");
        preview(&s.0, "expanded.json", n, &name);
        assert_eq!(
            rgb(&s.0.join(name)),
            rgb(&s.0.join(format!("frames/frame-{n:06}.png")))
        );
    }
    assert_ne!(
        rgb(&s.0.join("frames/frame-000007.png")),
        rgb(&s.0.join("frames/frame-000008.png"))
    );
    assert_ne!(
        rgb(&s.0.join("frames/frame-000014.png")),
        rgb(&s.0.join("frames/frame-000015.png"))
    );
}

#[test]
fn changing_only_practical_cues_or_exposure_changes_real_pixels() {
    let s = Scratch::new();
    let original = fixture(&s);
    let mut project = original.clone();
    let mut close = original["shots"][2].clone();
    close["source"] = Value::Null;
    close["framing"] = json!({"kind":"keys","keys":[{"frame":0,"position":[0.68,1.35,2.65],"look_at":[0,1.03,0.10],"fov_deg":38}]});
    project["shots"] = json!([close.clone()]);
    put(&s.0.join("lamp.json"), &project);
    for (n, name) in [
        (0, "warm.png"),
        (1, "hold.png"),
        (2, "cyan.png"),
        (5, "half.png"),
        (8, "green.png"),
    ] {
        preview(&s.0, "lamp.json", n, name);
    }
    assert_eq!(
        rgb(&s.0.join("warm.png")),
        rgb(&s.0.join("hold.png")),
        "hold cue must not change before exact endpoint"
    );
    assert_ne!(rgb(&s.0.join("warm.png")), rgb(&s.0.join("cyan.png")));
    assert_ne!(rgb(&s.0.join("cyan.png")), rgb(&s.0.join("half.png")));
    assert_ne!(rgb(&s.0.join("half.png")), rgb(&s.0.join("green.png")));
    let red_blue = |path: &str| {
        rgb(&s.0.join(path))
            .chunks_exact(3)
            .map(|p| i64::from(p[2]) - i64::from(p[0]))
            .sum::<i64>()
    };
    assert!(red_blue("cyan.png") > red_blue("warm.png") + 1000);
    close["exposure_offset_ev"] = json!(0.8);
    project["shots"] = json!([close]);
    put(&s.0.join("bright.json"), &project);
    preview(&s.0, "bright.json", 0, "bright.png");
    let sum = |name: &str| {
        rgb(&s.0.join(name))
            .iter()
            .copied()
            .map(u64::from)
            .sum::<u64>()
    };
    assert!(sum("bright.png") > sum("warm.png"));
}

#[test]
fn rejects_invalid_camera_path_lights_offsets_and_escaping_inputs_before_render() {
    let s = Scratch::new();
    let doc = fixture(&s);
    for (field, new, why) in [
        ("camera", json!("absent"), "unknown source camera"),
        (
            "source",
            json!({"clip":"Signal","start_frame":23}),
            "samples beyond source clip",
        ),
        (
            "lights",
            json!({"ghost":[{"frame":0,"color":[1,1,1],"intensity":0}]}),
            "unknown source punctual light",
        ),
        ("exposure_offset_ev", json!(60), "exposure"),
        (
            "framing",
            json!({"kind":"keys","keys":[{"frame":0,"position":[1,1,0],"look_at":[0,1,0],"fov_deg":40},{"frame":6,"position":[-1,1,0],"look_at":[0,1,0],"fov_deg":40}]}),
            "degenerates at local frame 3",
        ),
    ] {
        let mut changed = doc.clone();
        changed["shots"][0][field] = new;
        put(&s.0.join("bad.json"), &changed);
        err(
            cli(
                &s.0,
                &[
                    "scene",
                    "sequence",
                    "render",
                    "bad.json",
                    "--output",
                    "bad-output",
                ],
            ),
            why,
        );
        assert!(!s.0.join("bad-output").exists());
    }
    let mut changed = doc.clone();
    changed["scene"] = json!("../beacon.glb");
    put(&s.0.join("bad.json"), &changed);
    err(
        cli(
            &s.0,
            &[
                "scene",
                "sequence",
                "render",
                "bad.json",
                "--output",
                "bad-output",
            ],
        ),
        "project-relative",
    );
    err(
        cli(
            &s.0,
            &[
                "scene", "sequence", "preview", "p.json", "--frame", "24", "--output", "no.png",
            ],
        ),
        "out of bounds",
    );
    assert!(!s.0.join("no.png").exists());
}

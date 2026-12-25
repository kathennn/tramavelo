use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};
use tramavelo::motion::Project;

struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("tramavelo-motion-{}-{ts}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn write(&self, name: &str, value: &Value) -> PathBuf {
        let p = self.0.join(name);
        fs::write(&p, serde_json::to_vec(value).unwrap()).unwrap();
        p
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn rect(color: [u8; 4]) -> Value {
    json!({"content":{"kind":"shape","shape":{"kind":"rect","x":0,"y":0,"w":10,"h":10},"fill":{"kind":"solid","color":color}}})
}
fn scene(layers: &[Value]) -> Value {
    json!({"schema":1,"width":64,"height":64,"fps":10,"frames":6,"background":[0,0,0,255],"layers":layers})
}
fn at(d: &[u8], w: usize, x: usize, y: usize) -> [u8; 3] {
    d[(y * w + x) * 3..(y * w + x) * 3 + 3].try_into().unwrap()
}
fn success(cmd: &mut Command) -> Vec<u8> {
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}

#[test]
fn animation_ranges_opacity_clipping_and_progress_use_frame_time() {
    let work = Scratch::new();
    let red = rect([255, 0, 0, 255]);
    let green = rect([0, 255, 0, 255]);
    let mut clip = json!({"start_ms":0,"end_ms":500,"transform":{"x":4,"y":6,"opacity":0.5},"keys":[{"at_ms":400,"transform":{"x":24,"y":6,"opacity":0.5}}],"content":{"kind":"group","clip":[0,0,8,10],"isolated":true,"layers":[red,green]}});
    clip["content"]["layers"][1]["transform"] = json!({"x":3});
    let bar = json!({"transform":{"x":4,"y":50},"content":{"kind":"progress","width":30,"height":4,"track":[32,32,32,255],"bar":[0,90,255,255],"from_ms":0,"to_ms":500}});
    let p = Project::open(&work.write("scene.json", &scene(&[clip, bar]))).unwrap();
    let a = p.frame(0).unwrap();
    let b = p.frame(2).unwrap();
    let c = p.frame(5).unwrap();
    assert_eq!(at(&a, 64, 5, 7), [128, 0, 0]);
    assert_eq!(
        at(&a, 64, 8, 7),
        [0, 128, 0],
        "group opacity applies once to the composited overlap"
    );
    assert_eq!(
        at(&a, 64, 13, 7),
        [0, 0, 0],
        "group clip blocks drawing outside local rectangle"
    );
    assert_eq!(at(&b, 64, 5, 7), [0, 0, 0]);
    assert_eq!(at(&b, 64, 15, 7), [128, 0, 0]);
    assert_eq!(at(&b, 64, 6, 51), [0, 90, 255]);
    assert_eq!(at(&b, 64, 28, 51), [32, 32, 32]);
    assert_eq!(at(&c, 64, 25, 7), [0, 0, 0], "end is exclusive");
    assert_eq!(at(&c, 64, 28, 51), [0, 90, 255]);
    assert!(p.frame(6).is_err());
}

#[test]
fn native_word_highlight_changes_without_moving_the_caption_and_raw_frames_are_ordered() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let src = root.join("examples/motion/signal.json");
    let p = Project::open(&src).unwrap();
    let a = p.frame(19).unwrap();
    let b = p.frame(20).unwrap();
    let c = p.frame(31).unwrap();
    // Mean X of the fully opaque mint background pixels. The active word advances across the same line.
    let center = |rgb: &[u8]| {
        let mut xs = Vec::new();
        for y in 90..145 {
            for x in 25..335 {
                if at(rgb, 360, x, y) == [148, 225, 216] {
                    xs.push(x);
                }
            }
        }
        assert!(xs.len() > 45);
        xs.iter().sum::<usize>() / xs.len()
    };
    assert!(center(&a) < center(&b) && center(&b) < center(&c));
    let bin = env!("CARGO_BIN_EXE_tramavelo");
    let raw = |threads| {
        success(Command::new(bin).arg("motion").arg(&src).args([
            "--raw-rgb",
            "--frames",
            "19..=21",
            "--threads",
            threads,
            "--format",
            "json",
        ]))
    };
    let expected: Vec<u8> = (19..=21).flat_map(|i| p.frame(i).unwrap()).collect();
    assert!(raw("2") == expected);
    assert!(raw("1") == expected);
    let temp = Scratch::new();
    let dest = temp.0.join("frames");
    let report: Value = serde_json::from_slice(&success(
        Command::new(bin)
            .arg("motion")
            .arg(&src)
            .args(["--frames", "19..=21", "--output"])
            .arg(&dest)
            .args(["--format", "json"]),
    ))
    .unwrap();
    assert_eq!(report["rendered_frames"], 3);
    let real = imgdec::open(dest.join("frame-000020.png"))
        .unwrap()
        .into_rgb8();
    assert_eq!(real.dimensions(), (360, 640));
    assert!(real.into_raw() == b);
    let out = Command::new(bin)
        .arg("motion")
        .arg(&src)
        .args(["--frame", "20", "--output"])
        .arg(dest)
        .output()
        .unwrap();
    assert!(!out.status.success());
}

#[test]
fn sampled_vectors_are_validated_and_no_outside_paths_are_loaded() {
    let dir = Scratch::new();
    let mut s = scene(&[]);
    s["frames"] = json!(2);
    s["sampled_vectors"] = json!("frames.ndjson");
    let a = serde_json::to_string(&[rect([0, 255, 0, 255])]).unwrap();
    let b = serde_json::to_string(&[rect([255, 0, 0, 255])]).unwrap();
    fs::write(dir.0.join("frames.ndjson"), format!("{a}\n{b}\n")).unwrap();
    let p = Project::open(&dir.write("scene.json", &s)).unwrap();
    p.check_samples().unwrap();
    assert_eq!(at(&p.frame(0).unwrap(), 64, 3, 3), [0, 255, 0]);
    assert_eq!(at(&p.frame(1).unwrap(), 64, 3, 3), [255, 0, 0]);
    fs::write(
        dir.0.join("frames.ndjson"),
        format!("{a}\n[{{\"content\":{{\"kind\":\"image\",\"file\":\"outside.png\"}}}}]\n"),
    )
    .unwrap();
    let p = Project::open(&dir.write("scene.json", &s)).unwrap();
    assert!(p
        .check_samples()
        .unwrap_err()
        .to_string()
        .contains("sampled vector frame 1"));
    s["sampled_vectors"] = json!("../frames.ndjson");
    let e = Project::open(&dir.write("bad.json", &s)).err().unwrap();
    assert!(e.to_string().contains("relative path inside"));
    let broken =
        scene(&[json!({"start_ms":100,"end_ms":100,"content":{"kind":"group","layers":[]}})]);
    assert!(Project::open(&dir.write("bad.json", &broken))
        .err()
        .unwrap()
        .to_string()
        .contains("invalid layer start/end"));
}

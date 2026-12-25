use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};
use tramavelo::render;

static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Work(PathBuf);
impl Work {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "tramavelo-presets-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn put(&self, n: &str, v: &Value) {
        fs::write(self.0.join(n), serde_json::to_vec(v).unwrap()).unwrap();
    }
    fn read(&self, n: &str) -> Value {
        serde_json::from_slice(&fs::read(self.0.join(n)).unwrap()).unwrap()
    }
    fn cmd(&self, a: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_tramavelo"))
            .current_dir(&self.0)
            .env("PATH", self.0.join("no-executables"))
            .args(a)
            .output()
            .unwrap()
    }
    fn img(&self, n: &str) -> imgdec::RgbImage {
        imgdec::open(self.0.join(n)).unwrap().to_rgb8()
    }
    fn frame(&self, dir: &str, n: usize) -> imgdec::RgbImage {
        self.img(&format!("{dir}/frame-{n:06}.png"))
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn ok(o: Output) -> Output {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    o
}
fn bad(o: Output, msg: &str) {
    assert!(
        !o.status.success() && String::from_utf8_lossy(&o.stderr).contains(msg),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}
fn doc(o: Output) -> Value {
    serde_json::from_slice(&ok(o).stdout).unwrap()
}

#[test]
fn catalog_and_layer_presets_expand_to_editable_pixel_exact_keys() {
    let w = Work::new();
    let gallery = doc(w.cmd(&["presets", "list", "--format", "json"]));
    assert_eq!(gallery["schema"], 1);
    assert_eq!(gallery["motion_layers"].as_array().unwrap().len(), 11);
    assert_eq!(gallery["timeline_shots"][3]["name"], "object_punch_in");
    assert_eq!(
        gallery["transitions"][1]["target"],
        "incoming_timeline_clip"
    );
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/presets/motion.json");
    fs::copy(&source, w.0.join("p.json")).unwrap();
    let original = fs::read(w.0.join("p.json")).unwrap();
    ok(w.cmd(&["presets", "expand", "p.json", "--output", "editable.json"]));
    let editable = w.read("editable.json");
    let keys = editable["layers"][2]["keys"].as_array().unwrap();
    assert_eq!(keys[0]["at_ms"], 1000);
    assert_eq!(keys[0]["transform"]["opacity"], 0.);
    assert_eq!(keys[1]["at_ms"], 1500);
    assert_eq!(keys[1]["transform"]["opacity"], 1.);
    assert_eq!(keys[2]["at_ms"], 1750);
    assert_eq!(keys[3]["at_ms"], 2000);
    assert_eq!(keys[3]["transform"]["scale_x"], 1.);
    assert_eq!(keys.last().unwrap()["at_ms"], 2800);
    assert!(editable["layers"][2].get("presets").is_none());
    for path in ["p", "editable"] {
        ok(w.cmd(&[
            "motion",
            &format!("{path}.json"),
            "--threads",
            "1",
            "--output",
            path,
        ]));
    }
    for i in 0..36 {
        assert_eq!(w.frame("p", i), w.frame("editable", i), "frame {i}");
    }
    let bg = [18, 27, 46];
    assert!(w.frame("p", 0).pixels().all(|p| p.0 == bg));
    assert_eq!(w.frame("p", 6).get_pixel(91, 140).0, [246, 157, 68]);
    assert_ne!(w.frame("p", 9), w.frame("p", 6));
    assert_eq!(w.frame("p", 12).get_pixel(46, 232).0, bg);
    assert_eq!(w.frame("p", 18).get_pixel(46, 232).0, [55, 103, 114]);
    assert_eq!(w.frame("p", 35).get_pixel(46, 232).0, bg);
    let mut reduced = w.read("p.json");
    for layer in reduced["layers"].as_array_mut().unwrap() {
        for preset in layer["presets"].as_array_mut().unwrap() {
            preset["reduced_motion"] = json!(true);
        }
    }
    w.put("reduced.json", &reduced);
    ok(w.cmd(&[
        "motion",
        "reduced.json",
        "--threads",
        "1",
        "--output",
        "steady",
    ]));
    assert_eq!(w.frame("steady", 12), w.frame("steady", 35));
    assert_eq!(w.frame("steady", 12).get_pixel(46, 232).0, [55, 103, 114]);
    assert_eq!(original, fs::read(w.0.join("p.json")).unwrap());
    bad(
        w.cmd(&["presets", "expand", "p.json", "--output", "editable.json"]),
        "output exists",
    );
    let mut bad_layer = w.read("p.json");
    bad_layer["layers"][0]["presets"][0]["scale"] = json!(1.5);
    w.put("invalid.json", &bad_layer);
    bad(
        w.cmd(&["motion", "invalid.json", "--check"]),
        "does not accept scale",
    );
    bad_layer["layers"][0]["presets"][0]
        .as_object_mut()
        .unwrap()
        .remove("scale");
    bad_layer["layers"][0]["presets"][0]["offset_ms"] = json!(2900);
    w.put("invalid.json", &bad_layer);
    bad(
        w.cmd(&["motion", "invalid.json", "--check"]),
        "finish before the layer end",
    );
}

#[test]
fn timeline_presets_preserve_cuts_and_have_exact_boundary_pixels() {
    let w = Work::new();
    for (name, pixel) in [
        ("red.png", [200, 0, 0]),
        ("blue.png", [0, 0, 200]),
        ("green.png", [0, 200, 0]),
    ] {
        render::save(&w.0.join(name), 8, 8, &pixel.repeat(64)).unwrap();
    }
    let mut p = json!({"schema":1,"width":8,"height":8,"fps":10,"sources":{
        "red":{"kind":"still","path":"red.png"},"blue":{"kind":"still","path":"blue.png"},"green":{"kind":"still","path":"green.png"}},
        "clips":[{"source":"red","count":3},{"source":"blue","count":4,"transition":{"schema":1,"name":"slide","frames":3,"direction":"right"}},
           {"source":"green","count":4,"transition":{"schema":1,"name":"dissolve","frames":3}}]});
    w.put("p.json", &p);
    let info = doc(w.cmd(&["timeline", "inspect", "p.json", "--format", "json"]));
    assert_eq!(info["frames"], 11);
    assert_eq!(info["clips"][1]["timeline_start"], 3);
    assert_eq!(info["clips"][2]["timeline_start"], 7);
    ok(w.cmd(&["timeline", "render", "p.json", "--output", "out"]));
    let (red, blue, green) = ([200, 0, 0], [0, 0, 200], [0, 200, 0]);
    for (n, pixel) in [
        (2, red),
        (3, red),
        (5, blue),
        (6, blue),
        (7, blue),
        (8, [0, 100, 100]),
        (9, green),
        (10, green),
    ] {
        assert!(
            w.frame("out", n).pixels().all(|p| p.0 == pixel),
            "frame {n}"
        );
    }
    assert_eq!(w.frame("out", 4).get_pixel(3, 4).0, red);
    assert_eq!(w.frame("out", 4).get_pixel(4, 4).0, blue);
    ok(w.cmd(&[
        "timeline",
        "preview",
        "p.json",
        "--frame",
        "4",
        "--output",
        "still.png",
    ]));
    assert_eq!(w.img("still.png"), w.frame("out", 4));
    p["clips"][1]["transition"]["reduced_motion"] = json!(true);
    p["clips"][2]["transition"]["name"] = json!("dip_to_black");
    w.put("p2.json", &p);
    ok(w.cmd(&["timeline", "render", "p2.json", "--output", "alt"]));
    assert!(w.frame("alt", 3).pixels().all(|p| p.0 == blue));
    assert!(w.frame("alt", 8).pixels().all(|p| p.0 == [0, 0, 0]));
    assert!(w.frame("alt", 9).pixels().all(|p| p.0 == green));
    bad(
        w.cmd(&[
            "timeline", "split", "p.json", "--clip", "1", "--at", "2", "--output", "bad.json",
        ]),
        "preserve the complete named transition",
    );
    p["clips"][1]["dissolve"] = json!(1);
    w.put("invalid.json", &p);
    bad(
        w.cmd(&["timeline", "inspect", "invalid.json"]),
        "cannot share an incoming dissolve",
    );
}

#[test]
fn timeline_motion_moves_picture_without_retiming_and_honors_reduced_motion() {
    let w = Work::new();
    let mut marker = vec![0u8; 8 * 8 * 3];
    for y in 2..6 {
        marker[(y * 8 + 3) * 3] = 240;
    }
    render::save(&w.0.join("mark.png"), 8, 8, &marker).unwrap();
    let mut p = json!({"schema":1,"width":8,"height":8,"fps":10,"sources":{"mark":{"kind":"still","path":"mark.png"}},
        "clips":[{"source":"mark","count":6,"motion":{"schema":1,"name":"pan","offset":1,"frames":3,"distance_px":2,"direction":"right","easing":"linear"}}]});
    w.put("p.json", &p);
    ok(w.cmd(&["timeline", "render", "p.json", "--output", "pan"]));
    for (i, x) in [3, 3, 4, 5, 5, 5].into_iter().enumerate() {
        assert_eq!(w.frame("pan", i).get_pixel(x, 3).0, [240, 0, 0]);
    }
    bad(
        w.cmd(&[
            "timeline",
            "trim",
            "p.json",
            "--clip",
            "0",
            "--start",
            "0",
            "--count",
            "4",
            "--output",
            "trim.json",
        ]),
        "before applying a named shot preset",
    );
    p["clips"][0]["motion"] = json!({"schema":1,"name":"object_punch_in","frames":5,"scale":2});
    w.put("p.json", &p);
    ok(w.cmd(&["timeline", "render", "p.json", "--output", "punch"]));
    assert_eq!(w.frame("punch", 0), w.img("mark.png"));
    assert_ne!(w.frame("punch", 2), w.img("mark.png"));
    assert_eq!(w.frame("punch", 4), w.img("mark.png"));
    p["clips"][0]["motion"]["reduced_motion"] = json!(true);
    w.put("p.json", &p);
    ok(w.cmd(&["timeline", "render", "p.json", "--output", "reduced"]));
    for n in 0..6 {
        assert_eq!(w.frame("reduced", n), w.img("mark.png"));
    }
}

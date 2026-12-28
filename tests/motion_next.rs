//! Behaviour of the next-version motion features: curves, tracks, outline text,
//! counters, camera and trimmed paths.

use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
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
        let dir = std::env::temp_dir().join(format!("tramavelo-next-{}-{ts}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn write(&self, name: &str, value: &Value) -> PathBuf {
        let p = self.0.join(name);
        fs::write(&p, serde_json::to_vec(value).unwrap()).unwrap();
        p
    }
    fn copy(&self, name: &str, from: &str) -> PathBuf {
        let p = self.0.join(name);
        fs::copy(from, &p).unwrap();
        p
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn scene(width: u32, height: u32, fps: u32, frames: usize, layers: Vec<Value>) -> Value {
    json!({"schema":1,"width":width,"height":height,"fps":fps,"frames":frames,
           "background":[0,0,0,255],"layers":layers})
}

fn at(d: &[u8], w: usize, x: usize, y: usize) -> [u8; 3] {
    d[(y * w + x) * 3..(y * w + x) * 3 + 3].try_into().unwrap()
}

fn red_rect(x: f32, y: f32) -> Value {
    json!({"content":{"kind":"shape","shape":{"kind":"rect","x":x,"y":y,"w":10,"h":10},
                      "fill":{"kind":"solid","color":[255,0,0,255]}}})
}

#[test]
fn back_ease_overshoots_and_then_lands_on_the_target() {
    let work = Scratch::new();
    let mut overshoot = red_rect(0., 20.);
    overshoot["keys"] = json!([
        {"at_ms":0,"transform":{"x":0}},
        {"at_ms":400,"transform":{"x":100},"ease":"back"}
    ]);
    overshoot["keys_inherit"] = json!(true);
    let p = Project::open(&work.write(
        "back.json",
        &scene(200, 64, 10, 8, vec![overshoot]),
    ))
    .unwrap();
    let middle = p.frame(3).unwrap();
    let last = p.frame(7).unwrap();
    assert_eq!(at(&middle, 200, 110, 25), [255, 0, 0], "overshoots past 100");
    assert_eq!(at(&middle, 200, 101, 25), [0, 0, 0], "past the target at 75%");
    assert_eq!(at(&last, 200, 101, 25), [255, 0, 0], "settles on the target");
    assert_eq!(at(&last, 200, 112, 25), [0, 0, 0], "and stops there");
}

#[test]
fn inheriting_keys_keep_the_authored_scale() {
    let work = Scratch::new();
    let mut inherited = red_rect(0., 0.);
    inherited["transform"] = json!({"scale_x":2,"scale_y":2});
    inherited["keys_inherit"] = json!(true);
    inherited["keys"] = json!([{"at_ms":0,"transform":{"x":0}},{"at_ms":500,"transform":{"x":20}}]);
    let mut absolute = inherited.clone();
    absolute["keys_inherit"] = json!(false);
    let a = Project::open(&work.write("inherit.json", &scene(64, 64, 10, 6, vec![inherited]))).unwrap();
    let b = Project::open(&work.write("absolute.json", &scene(64, 64, 10, 6, vec![absolute]))).unwrap();
    assert_eq!(
        at(&a.frame(0).unwrap(), 64, 15, 15),
        [255, 0, 0],
        "authored scale 2 survives a key that only sets x"
    );
    assert_eq!(
        at(&b.frame(0).unwrap(), 64, 15, 15),
        [0, 0, 0],
        "absolute keys still reset the omitted fields"
    );
}

#[test]
fn caption_outline_draws_behind_the_fill_on_a_bright_background() {
    let work = Scratch::new();
    work.copy("font.ttf", concat!(env!("CARGO_MANIFEST_DIR"), "/examples/motion/NotoSansDisplay-Bold.ttf"));
    let style = |stroke: bool| {
        let mut style = json!({"font":"f","size":40,"color":[255,255,255,255],"align":"left"});
        if stroke {
            style["stroke"] = json!({"color":[0,0,0,255],"width":6});
        }
        style
    };
    let plain = json!({"transform":{"x":4,"y":44},"content":{"kind":"text","text":"H","style":style(false)}});
    let outlined = json!({"transform":{"x":4,"y":44},"content":{"kind":"text","text":"H","style":style(true)}});
    let mut a = scene(64, 64, 10, 2, vec![plain]);
    a["background"] = json!([255, 255, 255, 255]);
    a["fonts"] = json!({"f":"font.ttf"});
    let mut b = scene(64, 64, 10, 2, vec![outlined]);
    b["background"] = json!([255, 255, 255, 255]);
    b["fonts"] = json!({"f":"font.ttf"});
    let plain = Project::open(&work.write("plain.json", &a)).unwrap();
    let outlined = Project::open(&work.write("outlined.json", &b)).unwrap();
    let count_dark = |rgb: Vec<u8>| {
        rgb.chunks_exact(3)
            .filter(|p| p.iter().all(|c| *c < 60))
            .count()
    };
    let plain_dark = count_dark(plain.frame(0).unwrap());
    let outlined_dark = count_dark(outlined.frame(0).unwrap());
    assert_eq!(plain_dark, 0, "white text on white has no dark pixels");
    assert!(
        outlined_dark > 100,
        "the outline must add dark pixels, got {outlined_dark}"
    );
}

#[test]
fn counter_is_reported_and_its_value_holds_after_the_end() {
    let work = Scratch::new();
    work.copy("font.ttf", concat!(env!("CARGO_MANIFEST_DIR"), "/examples/motion/NotoSansDisplay-Bold.ttf"));
    let counter = json!({"transform":{"x":2,"y":40},"content":{"kind":"counter",
        "style":{"font":"f","size":28,"color":[255,255,255,255],"align":"left"},
        "from":0,"to":28800,"from_ms":0,"to_ms":400,"group":"es","ease":"linear"}});
    let mut s = scene(220, 64, 10, 8, vec![counter]);
    s["fonts"] = json!({"f":"font.ttf"});
    let p = Project::open(&work.write("counter.json", &s)).unwrap();
    assert_eq!(p.info().counters, 1);
    let first = p.frame(0).unwrap();
    let middle = p.frame(2).unwrap();
    let held = p.frame(5).unwrap();
    let last = p.frame(7).unwrap();
    assert_ne!(first, middle, "the counter animates");
    assert_eq!(held, last, "the value holds after the end");
}

#[test]
fn camera_moves_world_layers_and_leaves_hud_layers_fixed() {
    let work = Scratch::new();
    let world = red_rect(10., 10.);
    let mut hud = red_rect(80., 80.);
    hud["camera"] = json!(false);
    let mut s = scene(100, 100, 10, 3, vec![world, hud]);
    s["camera"] = json!({"keys":[{"at_ms":0,"zoom":2.0}]});
    let p = Project::open(&work.write("camera.json", &s)).unwrap();
    let frame = p.frame(1).unwrap();
    assert_eq!(
        at(&frame, 100, 85, 85),
        [255, 0, 0],
        "the HUD layer ignores the camera"
    );
    assert_eq!(
        at(&frame, 100, 15, 15),
        [0, 0, 0],
        "the world layer is zoomed away from the corner"
    );
    assert!(p.info().camera);
}

#[test]
fn trimmed_dashed_path_draws_only_its_fraction_and_marches() {
    let work = Scratch::new();
    let path = json!({"content":{"kind":"shape",
        "shape":{"kind":"path","ops":[
            {"op":"move","p":[0,50]},
            {"op":"line","p":[100,50]}
        ],"trim":{"from":0.0,"to":0.5}},
        "stroke":{"color":[255,0,0,255],"width":6}}});
    let p = Project::open(&work.write("trim.json", &scene(120, 100, 10, 3, vec![path.clone()]))).unwrap();
    let frame = p.frame(0).unwrap();
    assert_eq!(at(&frame, 120, 25, 50), [255, 0, 0], "first half is drawn");
    assert_eq!(at(&frame, 120, 75, 50), [0, 0, 0], "second half is trimmed");

    let dashed = json!({"content":{"kind":"shape",
        "shape":{"kind":"path","ops":[
            {"op":"move","p":[0,50]},
            {"op":"line","p":[100,50]}
        ]},
        "stroke":{"color":[255,0,0,255],"width":6,"dash":[10,10],
                  "dash_offset":[{"at_ms":0,"value":0},{"at_ms":500,"value":10}]}}});
    let d = Project::open(&work.write("dash.json", &scene(120, 100, 10, 6, vec![dashed]))).unwrap();
    assert_ne!(
        d.frame(0).unwrap(),
        d.frame(3).unwrap(),
        "the dash offset marches over time"
    );
}

#[test]
fn path_morph_interpolates_between_its_keys() {
    let work = Scratch::new();
    let triangle = json!([
        {"op": "move", "p": [20.0, 20.0]},
        {"op": "line", "p": [80.0, 20.0]},
        {"op": "line", "p": [50.0, 80.0]},
        {"op": "line", "p": [20.0, 20.0]},
        {"op": "close"}
    ]);
    let square = json!([
        {"op": "move", "p": [20.0, 20.0]},
        {"op": "line", "p": [80.0, 20.0]},
        {"op": "line", "p": [80.0, 80.0]},
        {"op": "line", "p": [20.0, 80.0]},
        {"op": "close"}
    ]);
    let paint = json!({"kind": "solid", "color": [255, 0, 0, 255]});
    let shape =
        |body: Value| json!({"content": {"kind": "shape", "shape": body, "fill": paint.clone()}});
    let morph = shape(json!({"kind": "path", "morph": [
        {"at_ms": 0, "ops": triangle},
        {"at_ms": 500, "ops": square}
    ]}));
    let start = shape(json!({"kind": "path", "ops": triangle}));
    let end = shape(json!({"kind": "path", "ops": square}));
    let still = |name: &str, layer: Value| {
        Project::open(&work.write(name, &scene(100, 100, 10, 6, vec![layer])))
            .unwrap()
            .frame(0)
            .unwrap()
    };
    let moving = Project::open(&work.write("morph.json", &scene(100, 100, 10, 6, vec![morph])))
        .unwrap();
    let frames: Vec<Vec<u8>> = (0..6).map(|i| moving.frame(i).unwrap()).collect();
    assert_eq!(
        frames[0],
        still("start.json", start),
        "the first morph key renders the triangle"
    );
    assert_eq!(
        frames[5],
        still("end.json", end),
        "the last morph key renders the square"
    );
    let filled = |f: &Vec<u8>| {
        (0..100 * 100)
            .filter(|i| f[i * 3] == 255 && f[i * 3 + 1] == 0)
            .count()
    };
    let counts: Vec<usize> = frames.iter().map(filled).collect();
    assert!(
        counts.windows(2).all(|w| w[0] < w[1]),
        "the shape opens at every frame: {counts:?}"
    );
    assert_eq!(
        at(&frames[5], 100, 78, 78),
        [255, 0, 0],
        "the square fills its corner"
    );
    assert_eq!(
        at(&frames[0], 100, 78, 78),
        [0, 0, 0],
        "the triangle does not"
    );
}

#[test]
fn a_group_clips_to_a_shape_and_feathers_its_edge() {
    let work = Scratch::new();
    let fill = json!({"content": {"kind": "shape",
        "shape": {"kind": "rect", "x": 0, "y": 0, "w": 100, "h": 100},
        "fill": {"kind": "solid", "color": [255, 0, 0, 255]}}});
    let group =
        |clip: Value| json!({"content": {"kind": "group", "clip": clip, "layers": [fill.clone()]}});
    let circle = json!({"shape": {"kind": "ellipse", "x": 30, "y": 30, "w": 40, "h": 40}});
    let hard = Project::open(&work.write(
        "clip.json",
        &scene(100, 100, 10, 1, vec![group(circle.clone())]),
    ))
    .unwrap()
    .frame(0)
    .unwrap();
    assert_eq!(at(&hard, 100, 50, 50), [255, 0, 0], "the middle is inside");
    assert_eq!(at(&hard, 100, 36, 50), [255, 0, 0], "the rim is inside");
    assert_eq!(at(&hard, 100, 20, 50), [0, 0, 0], "outside the circle is cut");
    assert_eq!(at(&hard, 100, 50, 20), [0, 0, 0], "above the circle is cut");
    let rect = Project::open(&work.write(
        "rect.json",
        &scene(100, 100, 10, 1, vec![group(json!([30.0, 30.0, 40.0, 40.0]))]),
    ))
    .unwrap()
    .frame(0)
    .unwrap();
    assert_eq!(at(&rect, 100, 32, 32), [255, 0, 0], "the rectangle clip still works");
    assert_eq!(at(&rect, 100, 20, 20), [0, 0, 0]);
    let mut soft = circle.clone();
    soft["feather"] = json!(6.0);
    let feathered = Project::open(&work.write(
        "feather.json",
        &scene(100, 100, 10, 1, vec![group(soft)]),
    ))
    .unwrap()
    .frame(0)
    .unwrap();
    let edge = at(&feathered, 100, 28, 50);
    assert!(
        edge[0] > 10 && edge[0] < 245,
        "the feathered edge is a ramp, got {edge:?}"
    );
    let middle = at(&feathered, 100, 50, 50);
    assert!(
        middle[0] >= 250 && middle[1] == 0,
        "the middle keeps its colour, got {middle:?}"
    );
}

#[test]
fn invalid_next_version_scenes_fail_with_a_clear_message() {
    let work = Scratch::new();
    let mut bad = red_rect(0., 0.);
    bad["keys"] = json!([{"at_ms":0,"transform":{"x":0},"ease":{"cubic_bezier":[1.4,0,0.2,1]}}]);
    let err = match Project::open(&work.write("bad-ease.json", &scene(64, 64, 10, 2, vec![bad]))) {
        Ok(_) => panic!("a bad bezier must fail"),
        Err(e) => e.to_string(),
    };
    assert!(err.contains("cubic_bezier"), "{err}");

    let mut trim = json!({"content":{"kind":"shape",
        "shape":{"kind":"path","ops":[{"op":"move","p":[0,0]},{"op":"line","p":[10,10]}],
                 "trim":{"from":0.8,"to":0.2}},
        "stroke":{"color":[255,0,0,255],"width":2}}});
    trim["keys"] = json!([]);
    let err = match Project::open(&work.write("bad-trim.json", &scene(64, 64, 10, 2, vec![trim]))) {
        Ok(_) => panic!("a reversed trim must fail"),
        Err(e) => e.to_string(),
    };
    assert!(err.contains("trim"), "{err}");
}

#[test]
fn scatter_instances_are_deterministic_and_counted() {
    let work = Scratch::new();
    let of = json!({"kind":"shape","shape":{"kind":"rect","x":-4,"y":-4,"w":8,"h":8},
                    "fill":{"kind":"solid","color":[255,0,0,255]}});
    let scatter = json!({"content":{"kind":"instance","of":of,
        "scatter":{"seed":42,"area":[0,0,60,60],"count":40,"scale":[0.5,1.5]}}});
    let p = Project::open(&work.write("scatter.json", &scene(64, 64, 10, 3, vec![scatter]))).unwrap();
    assert_eq!(p.info().instances, 40);
    let a = p.frame(0).unwrap();
    let b = p.frame(0).unwrap();
    assert_eq!(a, b, "the same seed gives the same frame");
    let lit = a.chunks_exact(3).filter(|px| px[0] > 200).count();
    assert!(lit > 200, "the scatter draws visible instances, got {lit}");
}

#[test]
fn particle_burst_moves_and_expires() {
    let work = Scratch::new();
    let of = json!({"kind":"shape","shape":{"kind":"rect","x":-3,"y":-3,"w":6,"h":6},
                    "fill":{"kind":"solid","color":[255,0,0,255]}});
    let emitter = json!({"content":{"kind":"particles","of":of,"seed":9,"count":60,
        "start_ms":0,"lifetime_ms":400,"gravity":600,"drag":1.5,
        "velocity":[[-200,-400],[200,-100]],"origin":[32,50]}});
    let p = Project::open(&work.write("particles.json", &scene(64, 64, 10, 8, vec![emitter]))).unwrap();
    assert_eq!(p.info().particles, 60);
    let early = p.frame(1).unwrap();
    let later = p.frame(3).unwrap();
    let after = p.frame(7).unwrap();
    assert_ne!(early, later, "the burst moves");
    assert!(
        after.chunks_exact(3).all(|px| px[0] < 60),
        "particles are gone after their lifetime"
    );
}

#[test]
fn group_shadow_and_blend_change_the_composite() {
    let work = Scratch::new();
    let card = |shadow: bool| {
        let mut effects = json!({});
        if shadow {
            effects["shadow"] = json!({"color":[0,0,0,255],"dx":10,"dy":10,"blur":6,"opacity":0.8});
        }
        json!({"transform":{"x":10,"y":10},"content":{"kind":"group","isolated":true,
            "effects":effects,
            "layers":[{"content":{"kind":"shape","shape":{"kind":"rect","x":0,"y":0,"w":20,"h":20},
                       "fill":{"kind":"solid","color":[255,255,255,255]}}}]}})
    };
    let mut bright = scene(64, 64, 10, 2, vec![card(false)]);
    bright["background"] = json!([255, 255, 255, 255]);
    let mut bright_shadow = scene(64, 64, 10, 2, vec![card(true)]);
    bright_shadow["background"] = json!([255, 255, 255, 255]);
    let plain = Project::open(&work.write("plain.json", &bright)).unwrap();
    let shadowed = Project::open(&work.write("shadow.json", &bright_shadow)).unwrap();
    let a = plain.frame(0).unwrap();
    let b = shadowed.frame(0).unwrap();
    assert_eq!(at(&a, 64, 36, 36), [255, 255, 255], "no shadow outside the card");
    assert!(
        at(&b, 64, 36, 36)[0] < 200,
        "the shadow darkens the pixels just outside the card"
    );
    assert_ne!(a, b);
}

#[test]
fn svg_artwork_imports_into_native_paths() {
    let work = Scratch::new();
    let art = r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 200 100">
        <rect x="0" y="0" width="200" height="100" fill="#ff0000"/>
        <circle cx="100" cy="50" r="20" fill="#00ff00"/>
    </svg>"##;
    fs::write(work.0.join("art.svg"), art).unwrap();
    let layer = json!({"content": {"kind": "svg", "file": "art.svg", "fit": [0, 0, 100, 100]}});
    let frame = Project::open(&work.write("svg.json", &scene(100, 100, 10, 1, vec![layer])))
        .unwrap()
        .frame(0)
        .unwrap();
    // A 2:1 artwork keeps its aspect: it is scaled to 100 wide and centred.
    assert_eq!(at(&frame, 100, 50, 50), [0, 255, 0], "the circle sits in the middle");
    assert_eq!(at(&frame, 100, 10, 50), [255, 0, 0], "the rect fills the fit box");
    assert_eq!(at(&frame, 100, 50, 5), [0, 0, 0], "the letterbox stays empty");

    // Scaling up stays crisp: the edge is a path, not a bitmap.
    let big = json!({"content": {"kind": "svg", "file": "art.svg", "fit": [0, 0, 200, 200]}});
    let frame = Project::open(&work.write("big.json", &scene(100, 100, 10, 1, vec![big])))
        .unwrap()
        .frame(0)
        .unwrap();
    assert_eq!(at(&frame, 100, 5, 50), [255, 0, 0], "still filled past the canvas edge");
}

#[test]
fn a_particle_burst_starts_when_its_layer_does() {
    let work = Scratch::new();
    let dot = json!({"kind": "shape",
        "shape": {"kind": "rect", "x": -4, "y": -4, "w": 8, "h": 8},
        "fill": {"kind": "solid", "color": [255, 0, 0, 255]}});
    let layer = json!({"start_ms": 1000, "transform": {"x": 50, "y": 50},
        "content": {"kind": "particles", "of": dot, "seed": 1, "count": 1,
                    "lifetime_ms": 800, "gravity": 0, "drag": 0,
                    "velocity": [[0, 0], [0, 0]], "scale": [1, 1], "spin": [0, 0]}});
    let project = Project::open(&work.write("burst.json", &scene(100, 100, 10, 20, vec![layer])))
        .unwrap();
    assert_eq!(at(&project.frame(5).unwrap(), 100, 50, 50), [0, 0, 0], "not yet");
    let mid = at(&project.frame(15).unwrap(), 100, 50, 50);
    assert!(mid[0] > 50, "burst at 1.5 s, faded but there: {mid:?}");
    assert_eq!(at(&project.frame(19).unwrap(), 100, 50, 50), [0, 0, 0], "spent by 1.9 s");
}

#[test]
fn a_layer_that_ignores_the_camera_takes_its_children_with_it() {
    let work = Scratch::new();
    let child = json!({"content": {"kind": "shape",
        "shape": {"kind": "rect", "x": -20, "y": -20, "w": 40, "h": 40},
        "fill": {"kind": "solid", "color": [255, 0, 0, 255]}}});
    let hud = json!({"camera": false, "transform": {"x": 300, "y": 300},
        "content": {"kind": "group", "layers": [child]}});
    let mut scene = scene(400, 400, 10, 1, vec![hud]);
    scene["camera"] = json!({"keys": [{"at_ms": 0, "zoom": 2.0}]});
    let frame = Project::open(&work.write("hud.json", &scene))
        .unwrap()
        .frame(0)
        .unwrap();
    // Zoom 2.0 around the centre would drag a following layer to (200, 200).
    assert_eq!(at(&frame, 400, 300, 300), [255, 0, 0], "the HUD group stays put");
    assert_eq!(at(&frame, 400, 200, 200), [0, 0, 0], "and it did not follow the camera");
}

#[test]
fn a_keyed_layer_keeps_its_keys_when_it_carries_effects() {
    let work = Scratch::new();
    let layer = json!({
        "keys": [
            {"at_ms": 0, "transform": {"x": 100, "y": 200}},
            {"at_ms": 300, "transform": {"x": 300, "y": 200}}
        ],
        "effects": [{"kind": "glow", "radius": 6, "color": [255, 255, 0, 200], "strength": 0.8}],
        "content": {"kind": "shape",
            "shape": {"kind": "rect", "x": -30, "y": -30, "w": 60, "h": 60},
            "fill": {"kind": "solid", "color": [255, 0, 0, 255]}}
    });
    let mut scene = scene(400, 400, 10, 10, vec![layer]);
    scene["camera"] = json!({"keys": [{"at_ms": 0, "zoom": 1.0}]});
    let frame = Project::open(&work.write("fx.json", &scene))
        .unwrap()
        .frame(9)
        .unwrap();
    assert_eq!(at(&frame, 400, 300, 200), [255, 0, 0], "the layer lands where its keys put it");
    assert_eq!(at(&frame, 400, 100, 200), [0, 0, 0], "and not at the origin or its first key");
}

#[test]
fn a_keyed_layer_keeps_its_keys_when_its_group_carries_effects() {
    let work = Scratch::new();
    let layer = json!({
        "keys": [
            {"at_ms": 0, "transform": {"x": 100, "y": 200}},
            {"at_ms": 300, "transform": {"x": 300, "y": 200}}
        ],
        "content": {"kind": "group", "isolated": true,
            "effects": {"shadow": {"color": [0, 0, 0, 255], "dx": 6, "dy": 10, "blur": 8, "opacity": 0.5}},
            "layers": [{"content": {"kind": "shape",
                "shape": {"kind": "rect", "x": -30, "y": -30, "w": 60, "h": 60},
                "fill": {"kind": "solid", "color": [255, 0, 0, 255]}}}]}
    });
    let mut scene = scene(400, 400, 10, 10, vec![layer]);
    scene["camera"] = json!({"keys": [{"at_ms": 0, "zoom": 1.0}]});
    let frame = Project::open(&work.write("fx2.json", &scene))
        .unwrap()
        .frame(9)
        .unwrap();
    assert_eq!(at(&frame, 400, 300, 200), [255, 0, 0], "the group lands where its keys put it");
    assert_eq!(at(&frame, 400, 100, 200), [0, 0, 0], "and not at its first key");
}

#[test]
fn check_reports_the_effect_cost_class() {
    let work = Scratch::new();
    let light = json!({"effects": [{"kind": "glow", "radius": 6, "color": [255, 255, 0, 200], "strength": 0.8}],
        "content": {"kind": "shape", "shape": {"kind": "rect", "x": 10, "y": 10, "w": 20, "h": 20},
        "fill": {"kind": "solid", "color": [255, 0, 0, 255]}}});
    let info = Project::open(&work.write("cost.json", &scene(200, 200, 10, 2, vec![light])))
        .unwrap()
        .info();
    assert_eq!(info.effects, 1);
    assert_eq!(info.effects_cost, "light");

    let plain = Project::open(&work.write("plain.json", &scene(200, 200, 10, 2, vec![red_rect(10., 10.)])))
        .unwrap()
        .info();
    assert_eq!(plain.effects, 0);
    assert_eq!(plain.effects_cost, "none");
}

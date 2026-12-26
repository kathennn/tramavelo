use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};
use tramavelo::render;

static SERIAL: AtomicUsize = AtomicUsize::new(0);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let p = std::env::temp_dir().join(format!(
            "tramavelo-timeline-test-{}-{nanos}-{}",
            std::process::id(),
            SERIAL.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn json(&self, name: &str, doc: &Value) {
        fs::write(self.file(name), serde_json::to_vec_pretty(doc).unwrap()).unwrap();
    }
    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_tramavelo"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn ok(out: Output) -> Vec<u8> {
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    out.stdout
}
fn fails(out: Output, needle: &str) {
    assert!(!out.status.success());
    assert!(
        String::from_utf8_lossy(&out.stderr).contains(needle),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
fn rgb(p: &Path) -> Vec<u8> {
    imgdec::open(p).unwrap().to_rgb8().into_raw()
}
fn frame(root: &Path, n: usize) -> Vec<u8> {
    rgb(&root.join(format!("frame-{n:06}.png")))
}
fn baseline() -> Value {
    json!({"schema":1,"width":8,"height":8,"fps":10, "sources":{
        "stills":{"kind":"still","path":"red.png"},
        "seq":{"kind":"png_sequence","path":"sequence","fps":10}
    },"clips":[{"source":"stills","count":3},{"source":"seq","start":1,"count":3,"dissolve":2}]})
}
fn inputs(s: &Scratch) {
    fs::create_dir(s.file("sequence")).unwrap();
    render::save(&s.file("red.png"), 8, 8, &[180, 0, 0].repeat(64)).unwrap();
    for i in 1..=3 {
        render::save(
            &s.file(&format!("sequence/frame-{i:06}.png")),
            8,
            8,
            &[0, 0, 180].repeat(64),
        )
        .unwrap();
    }
}

#[test]
fn cancelled_external_export_leaves_no_output_or_project_changes() {
    let s = Scratch::new();
    inputs(&s);
    s.json("p.json", &baseline());
    let initial = fs::read(s.file("p.json")).unwrap();
    fs::write(s.file("cancel"), b"cancel").unwrap();
    fails(
        s.cli(&[
            "timeline",
            "export",
            "p.json",
            "--media",
            "ffmpeg",
            "--output",
            "out.mp4",
            "--progress",
            "jsonl",
            "--cancel-file",
            "cancel",
        ]),
        "timeline export cancelled",
    );
    assert!(!s.file("out.mp4").exists());
    assert_eq!(fs::read(s.file("p.json")).unwrap(), initial);
}

#[test]
fn cuts_dissolve_and_edits_are_frame_exact_and_non_destructive() {
    let s = Scratch::new();
    inputs(&s);
    s.json("p.json", &baseline());
    let initial = fs::read(s.file("p.json")).unwrap();
    let result: Value = serde_json::from_slice(&ok(
        s.cli(&["timeline", "inspect", "p.json", "--format", "json"])
    ))
    .unwrap();
    assert_eq!(result["frames"], 4);
    assert_eq!(result["clips"][1]["timeline_start"], 1);
    ok(s.cli(&["timeline", "render", "p.json", "--output", "renders"]));
    assert_eq!(frame(&s.file("renders"), 0), [180, 0, 0].repeat(64));
    assert_eq!(frame(&s.file("renders"), 1), [120, 0, 60].repeat(64));
    assert_eq!(frame(&s.file("renders"), 2), [60, 0, 120].repeat(64));
    assert_eq!(frame(&s.file("renders"), 3), [0, 0, 180].repeat(64));
    ok(s.cli(&[
        "timeline",
        "preview",
        "p.json",
        "--frame",
        "1",
        "--output",
        "preview.png",
    ]));
    assert_eq!(rgb(&s.file("preview.png")), frame(&s.file("renders"), 1));
    fails(
        s.cli(&[
            "timeline",
            "preview",
            "p.json",
            "--frame",
            "2",
            "--output",
            "preview.png",
        ]),
        "already exists",
    );
    fails(
        s.cli(&[
            "timeline", "split", "p.json", "--clip", "1", "--at", "1", "--output", "bad.json",
        ]),
        "outside each dissolve",
    );
    let mut base = baseline();
    base["clips"][1]["dissolve"] = json!(0);
    s.json("plain.json", &base);
    ok(s.cli(&[
        "timeline",
        "split",
        "plain.json",
        "--clip",
        "1",
        "--at",
        "1",
        "--output",
        "split.json",
    ]));
    ok(s.cli(&[
        "timeline",
        "move",
        "split.json",
        "--clip",
        "2",
        "--to",
        "0",
        "--output",
        "move.json",
    ]));
    ok(s.cli(&[
        "timeline",
        "trim",
        "move.json",
        "--clip",
        "0",
        "--start",
        "3",
        "--count",
        "1",
        "--output",
        "trim.json",
    ]));
    let edited: Value = serde_json::from_slice(&fs::read(s.file("trim.json")).unwrap()).unwrap();
    assert_eq!(
        edited["clips"],
        json!([{"source":"seq","start":3,"count":1,"dissolve":0},{"source":"stills","start":0,"count":3,"dissolve":0},{"source":"seq","start":1,"count":1,"dissolve":0}])
    );
    assert_eq!(fs::read(s.file("p.json")).unwrap(), initial);
    assert_eq!(rgb(&s.file("red.png")), [180, 0, 0].repeat(64));
}

#[test]
fn validates_timing_assets_and_overlap_before_creating_frames() {
    let s = Scratch::new();
    inputs(&s);
    for (key, value, message) in [
        ("fps", json!(11), "FPS disagrees"),
        ("width", json!(7), "even dimensions"),
        ("schema", json!(2), "unsupported timeline schema"),
    ] {
        let mut doc = baseline();
        doc[key] = value;
        s.json("invalid.json", &doc);
        fails(
            s.cli(&["timeline", "render", "invalid.json", "--output", "out"]),
            message,
        );
        assert!(!s.file("out").exists());
    }
    let mut doc = baseline();
    doc["sources"]["stills"]["path"] = json!("../red.png");
    s.json("escape.json", &doc);
    fails(
        s.cli(&["timeline", "inspect", "escape.json"]),
        "relative paths",
    );
    #[cfg(unix)]
    {
        let other = Scratch::new();
        inputs(&other);
        std::os::unix::fs::symlink(other.file("red.png"), s.file("linked.png")).unwrap();
        doc["sources"]["stills"]["path"] = json!("linked.png");
        s.json("link.json", &doc);
        fails(
            s.cli(&["timeline", "inspect", "link.json"]),
            "must stay within the project",
        );
    }
    doc = baseline();
    doc["clips"]
        .as_array_mut()
        .unwrap()
        .push(json!({"source":"stills","count":3,"dissolve":2}));
    s.json("triple.json", &doc);
    fails(
        s.cli(&["timeline", "inspect", "triple.json"]),
        "three-way overlap",
    );
    fs::remove_file(s.file("sequence/frame-000002.png")).unwrap();
    s.json("missing.json", &baseline());
    fails(
        s.cli(&["timeline", "render", "missing.json", "--output", "out"]),
        "frame-000002.png",
    );
    assert!(!s.file("out").exists());
}

#[test]
fn parallel_timeline_matches_serial_and_stops_after_a_corrupt_batch() {
    let s = Scratch::new();
    inputs(&s);
    let mut project = baseline();
    project["clips"][0]["count"] = json!(5);
    s.json("p.json", &project);
    fails(
        s.cli(&[
            "timeline",
            "render",
            "p.json",
            "--threads",
            "0",
            "--output",
            "invalid",
        ]),
        "threads must be 1..4",
    );
    fails(
        s.cli(&[
            "timeline",
            "render",
            "p.json",
            "--threads",
            "5",
            "--output",
            "invalid",
        ]),
        "threads must be 1..4",
    );
    assert!(!s.file("invalid").exists());
    ok(s.cli(&["timeline", "render", "p.json", "--output", "serial"]));
    ok(s.cli(&[
        "timeline",
        "render",
        "p.json",
        "--threads",
        "2",
        "--output",
        "parallel",
    ]));
    for i in 0..6 {
        assert_eq!(frame(&s.file("serial"), i), frame(&s.file("parallel"), i));
    }
    fails(
        s.cli(&[
            "timeline",
            "render",
            "p.json",
            "--threads",
            "2",
            "--output",
            "serial",
        ]),
        "new output directory",
    );
    assert_eq!(frame(&s.file("serial"), 0), [180, 0, 0].repeat(64));
    let corrupt_path = s.file("sequence/frame-000001.png");
    let mut corrupt = fs::read(&corrupt_path).unwrap();
    // Keep the header intact for project preflight; damage the IDAT payload.
    let pos = corrupt.windows(4).position(|w| w == b"IDAT").unwrap();
    corrupt[pos + 4] ^= 0xff;
    fs::write(corrupt_path, corrupt).unwrap();
    fails(
        s.cli(&[
            "timeline",
            "render",
            "p.json",
            "--threads",
            "2",
            "--output",
            "partial",
        ]),
        "timeline frame 3:",
    );
    assert_eq!(frame(&s.file("partial"), 0), frame(&s.file("serial"), 0));
    assert!(!s.file("partial/frame-000003.png").exists());
    assert!(!s.file("partial/frame-000004.png").exists());
    assert!(fs::read_dir(s.file("partial")).unwrap().all(|entry| {
        !entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with(".render-temp-")
    }));
    #[cfg(feature = "native-media")]
    fails(
        s.cli(&[
            "timeline",
            "export",
            "p.json",
            "--media",
            "native",
            "--threads",
            "2",
            "--output",
            "native.mp4",
        ]),
        "native timeline export requires --threads 1",
    );
}

#[cfg(unix)]
#[test]
fn mixed_workflow_fixture_imports_mp4_and_exports_frame_synced_audio() {
    let tools = ["ffmpeg", "ffprobe"].iter().all(|name| {
        Command::new(name)
            .arg("-version")
            .output()
            .is_ok_and(|x| x.status.success())
    });
    if !tools {
        assert!(
            std::env::var_os("TRAMAVELO_REQUIRE_FFMPEG").is_none(),
            "FFmpeg required by this test run"
        );
        return;
    }
    let s = Scratch::new();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/timeline/make-fixture.sh");
    ok(Command::new("bash")
        .arg(fixture)
        .arg(s.file("fixture"))
        .env("TRAMAVELO_BIN", env!("CARGO_BIN_EXE_tramavelo"))
        .output()
        .unwrap());
    let work = s.file("fixture");
    let run = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_tramavelo"))
            .current_dir(&work)
            .args(args)
            .output()
            .unwrap()
    };
    let info: Value = serde_json::from_slice(&ok(run(&[
        "timeline",
        "inspect",
        "project.json",
        "--format",
        "json",
    ])))
    .unwrap();
    assert_eq!(info["frames"], 12);
    assert_eq!(info["clips"][3]["timeline_start"], 9);
    ok(run(&[
        "timeline",
        "render",
        "project.json",
        "--output",
        "frames",
    ]));
    let out = work.join("frames");
    let motion = work.join("motion-frames");
    let orbit = work.join("orbit-frames");
    assert_ne!(
        frame(&out, 0),
        frame(&motion, 1),
        "title drawn on frame zero"
    );
    assert_eq!(
        frame(&out, 2),
        frame(&motion, 3),
        "title disappears at its exclusive end"
    );
    let still = rgb(&work.join("still.png"));
    assert_eq!(frame(&out, 4), still);
    for i in 0..2 {
        let k = i + 1;
        let expected = still
            .iter()
            .zip(frame(&orbit, i))
            .map(|(&a, b)| ((usize::from(a) * (3 - k) + usize::from(b) * k + 1) / 3) as u8)
            .collect::<Vec<_>>();
        assert_eq!(frame(&out, 5 + i), expected);
    }
    assert_eq!(frame(&out, 7), frame(&orbit, 2));
    let video = ok(Command::new("ffmpeg")
        .current_dir(&work)
        .args([
            "-v",
            "error",
            "-i",
            "insert.mp4",
            "-map",
            "0:v:0",
            "-threads:v",
            "1",
            "-pix_fmt",
            "rgb24",
            "-f",
            "rawvideo",
            "-",
        ])
        .output()
        .unwrap());
    let n = 96 * 54 * 3;
    assert_eq!(frame(&out, 9), video[n..2 * n]);
    assert_eq!(frame(&out, 11), video[3 * n..4 * n]);
    let draft: Value = serde_json::from_slice(&ok(run(&[
        "timeline",
        "draft",
        "project.json",
        "--start",
        "5",
        "--count",
        "7",
        "--fps",
        "5",
        "--output",
        "draft-mix",
        "--format",
        "json",
    ])))
    .unwrap();
    assert_eq!(draft["sampled_project_frames"], json!([5, 7, 9, 11]));
    for (i, original) in [5, 7, 9, 11].into_iter().enumerate() {
        assert_eq!(
            rgb(&work.join(format!("draft-mix/draft-frames/draft-{i:06}.png"))),
            frame(&out, original)
        );
    }
    let one_frame: Value = serde_json::from_slice(&ok(run(&[
        "timeline",
        "draft",
        "project.json",
        "--start",
        "9",
        "--count",
        "1",
        "--fps",
        "5",
        "--output",
        "draft-one",
        "--format",
        "json",
    ])))
    .unwrap();
    assert_eq!(one_frame["sampled_project_frames"], json!([9]));
    assert_eq!(
        rgb(&work.join("draft-one/draft-frames/draft-000000.png")),
        frame(&out, 9)
    );
    ok(run(&[
        "timeline",
        "export",
        "project.json",
        "--output",
        "timeline.mp4",
    ]));
    let audio = ok(Command::new("ffmpeg")
        .current_dir(&work)
        .args([
            "-v",
            "error",
            "-i",
            "timeline.mp4",
            "-map",
            "0:a:0",
            "-f",
            "s16le",
            "-",
        ])
        .output()
        .unwrap());
    let samples = audio
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect::<Vec<_>>();
    let onset = samples
        .iter()
        .position(|&x| x.unsigned_abs() > 1200)
        .unwrap();
    assert!(
        (42_000..45_000).contains(&onset),
        "audio tone starts near the 0.9s picture cut: {onset} samples"
    );
    ok(run(&[
        "timeline",
        "export",
        "project.json",
        "--threads",
        "2",
        "--output",
        "threaded.mp4",
    ]));
    let original = fs::read(work.join("timeline.mp4")).unwrap();
    assert_eq!(original, fs::read(work.join("threaded.mp4")).unwrap());
    fails(
        run(&[
            "timeline",
            "export",
            "project.json",
            "--output",
            "timeline.mp4",
        ]),
        "already exists",
    );
    assert_eq!(fs::read(work.join("timeline.mp4")).unwrap(), original);
    let mut with_named: Value =
        serde_json::from_slice(&fs::read(work.join("project.json")).unwrap()).unwrap();
    with_named.as_object_mut().unwrap().remove("audio");
    let clips = with_named["clips"].as_array_mut().unwrap();
    let source = clips[1]["source"].clone();
    clips.push(
        json!({"source":source,"count":3,"transition":{"schema":1,"name":"dissolve","frames":3}}),
    );
    fs::write(
        work.join("named.json"),
        serde_json::to_vec(&with_named).unwrap(),
    )
    .unwrap();
    ok(run(&[
        "timeline",
        "preview",
        "named.json",
        "--frame",
        "12",
        "--output",
        "compressed-tail.png",
    ]));
    assert_eq!(rgb(&work.join("compressed-tail.png")), frame(&out, 11));
}

#[test]
fn screen_layers_use_project_frames_after_a_trim_and_never_burn_review_guides() {
    let s = Scratch::new();
    fs::create_dir(s.file("seq")).unwrap();
    for (i, r) in [20, 40, 60, 80].into_iter().enumerate() {
        render::save(
            &s.file(&format!("seq/frame-{i:06}.png")),
            16,
            24,
            &[r, 0, 0].repeat(16 * 24),
        )
        .unwrap();
    }
    render::save(&s.file("other.png"), 16, 24, &[0, 0, 220].repeat(16 * 24)).unwrap();
    let p = json!({"schema":1,"width":16,"height":24,"fps":6,"safe_area_percent":[12.5,12.5,12.5,12.5],
    "sources":{"a":{"kind":"png_sequence","path":"seq","fps":6},"b":{"kind":"still","path":"other.png"}},
    "clips":[{"source":"a","start":1,"count":3},{"source":"b","count":3}],
    "layers":[
        {"id":"on-top","at":1,"count":3,"z":5,"size":[4,4],"source":{"kind":"solid","rgba":[200,0,0,128]},"clip":[3,2,1,4],"keys":[{"frame":0,"position":[2,2],"opacity":0.5}]},
        {"id":"under","at":1,"count":3,"z":-2,"size":[4,4],"source":{"kind":"solid","rgba":[0,100,0,255]},"keys":[{"frame":0,"position":[2,2],"easing":"hold"},{"frame":2,"position":[3,2],"scale":1.5}]}
    ]});
    s.json("layers.json", &p);
    ok(s.cli(&[
        "timeline",
        "render",
        "layers.json",
        "--threads",
        "2",
        "--output",
        "flat",
    ]));
    let read = |dir: &str, i: usize, x: usize, y: usize| {
        let bytes = frame(&s.file(dir), i);
        let at = (y * 16 + x) * 3;
        <[u8; 3]>::try_from(&bytes[at..at + 3]).unwrap()
    };
    assert_eq!(read("flat", 0, 3, 2), [40, 0, 0]);
    assert_eq!(read("flat", 1, 3, 2), [50, 75, 0]); // opacity and PNG alpha multiply before source-over
    assert_eq!(read("flat", 1, 4, 2), [0, 100, 0]); // fixed clip excludes x=4 for the top layer
    assert_eq!(read("flat", 2, 2, 2), [0, 100, 0]); // hold keeps position through frame 2
    assert_eq!(read("flat", 3, 2, 2), [0, 0, 220]); // exact base cut with project-clock layer still active
    assert_eq!(read("flat", 3, 8, 2), [0, 100, 0]); // scale changes at the exact key frame
    assert_eq!(read("flat", 4, 3, 2), [0, 0, 220]); // end is exclusive
    ok(s.cli(&[
        "timeline",
        "preview",
        "layers.json",
        "--frame",
        "3",
        "--output",
        "clean.png",
    ]));
    ok(s.cli(&[
        "timeline",
        "preview",
        "layers.json",
        "--frame",
        "3",
        "--guides",
        "--output",
        "guides.png",
    ]));
    assert_eq!(rgb(&s.file("clean.png")), frame(&s.file("flat"), 3));
    assert_ne!(rgb(&s.file("guides.png")), frame(&s.file("flat"), 3));
    ok(s.cli(&[
        "timeline",
        "trim",
        "layers.json",
        "--clip",
        "0",
        "--start",
        "2",
        "--count",
        "2",
        "--output",
        "trimmed.json",
    ]));
    ok(s.cli(&["timeline", "render", "trimmed.json", "--output", "trimmed"]));
    assert_eq!(read("trimmed", 1, 3, 2), [50, 75, 0]);
    assert_eq!(read("trimmed", 2, 0, 0), [0, 0, 220]); // base cut came one frame earlier
    assert_eq!(read("trimmed", 3, 8, 2), [0, 100, 0]); // layer key stays at original project frame
    assert_eq!(read("trimmed", 4, 3, 2), [0, 0, 220]);
}

#[test]
fn invalid_layer_media_ranges_capacity_and_safe_text_fail_before_writing() {
    let s = Scratch::new();
    inputs(&s);
    let mut p = baseline();
    let layer = json!({"id":"ink","at":0,"count":4,"z":0,"size":[4,4],"source":{"kind":"solid","rgba":[255,255,255,255]},"keys":[{"frame":0,"position":[0,0]}]});
    let font =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/motion/NotoSansDisplay-Bold.ttf");
    fs::copy(font, s.file("type.ttf")).unwrap();
    for (field, v, why) in [
        (
            "source",
            json!({"kind":"png","path":"clip.mp4"}),
            "must be local PNG",
        ),
        (
            "source",
            json!({"kind":"png","path":"../escape.png"}),
            "relative paths",
        ),
        (
            "source",
            json!({"kind":"label","text":"A","font":"type.ttf","px":4,"color":[255,255,255]}),
            "leaves the safe area",
        ),
        (
            "keys",
            json!([{"frame":2,"position":[0,0]}]),
            "keys must start at 0",
        ),
        ("count", json!(5), "range must stay inside"),
    ] {
        let mut bad = layer.clone();
        bad[field] = v;
        p["layers"] = json!([bad]);
        p["safe_area_percent"] = json!([25, 25, 25, 25]);
        s.json("bad.json", &p);
        fails(
            s.cli(&["timeline", "render", "bad.json", "--output", "bad"]),
            why,
        );
        assert!(!s.file("bad").exists());
    }
    p["layers"] = json!((0..13)
        .map(|i| {
            let mut l = layer.clone();
            l["id"] = json!(format!("layer-{i}"));
            l
        })
        .collect::<Vec<_>>());
    s.json("bad.json", &p);
    fails(
        s.cli(&["timeline", "render", "bad.json", "--output", "bad"]),
        "12 simultaneous",
    );
    assert!(!s.file("bad").exists());
}

#[test]
fn portrait_25d_fixture_matches_preview_and_encoded_placement() {
    let s = Scratch::new();
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/timeline-layers/make.py");
    let python = Command::new("python3")
        .arg(&script)
        .arg(s.file("demo"))
        .arg("--tramavelo")
        .arg(env!("CARGO_BIN_EXE_tramavelo"))
        .output()
        .unwrap();
    ok(python);
    ok(s.cli(&[
        "timeline",
        "render",
        "demo/project.json",
        "--threads",
        "2",
        "--output",
        "rendered",
    ]));
    for i in [3, 4, 8, 11, 12] {
        let name = format!("sample-{i}.png");
        ok(s.cli(&[
            "timeline",
            "preview",
            "demo/project.json",
            "--frame",
            &i.to_string(),
            "--output",
            &name,
        ]));
        assert_eq!(rgb(&s.file(&name)), frame(&s.file("rendered"), i));
    }
    let pixel = |data: &[u8], x: usize, y: usize| {
        let at = (y * 360 + x) * 3;
        <[u8; 3]>::try_from(&data[at..at + 3]).unwrap()
    };
    assert_eq!(
        pixel(&frame(&s.file("rendered"), 11), 184, 403),
        [88, 117, 157]
    );
    assert_eq!(
        pixel(&frame(&s.file("rendered"), 12), 184, 403),
        [249, 188, 74]
    );
    if !["ffmpeg", "ffprobe"].iter().all(|program| {
        Command::new(program)
            .arg("-version")
            .output()
            .is_ok_and(|r| r.status.success())
    }) {
        assert!(std::env::var_os("TRAMAVELO_REQUIRE_FFMPEG").is_none());
        return;
    }
    ok(s.cli(&[
        "timeline",
        "export",
        "demo/project.json",
        "--output",
        "result.mp4",
    ]));
    let decoded = ok(Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(s.file("result.mp4"))
        .args(["-map", "0:v:0", "-f", "rawvideo", "-pix_fmt", "rgb24", "-"])
        .output()
        .unwrap());
    let frames: Vec<_> = decoded.chunks_exact(360 * 640 * 3).collect();
    assert_eq!(frames.len(), 16);
    let delta = |x: &[u8], y: &[u8]| {
        x.iter()
            .zip(y)
            .map(|(a, b)| a.abs_diff(*b) as u64)
            .sum::<u64>()
    };
    for (a, b) in [(3, 4), (4, 3), (8, 4), (11, 12), (12, 11)] {
        let right = frame(&s.file("rendered"), a);
        let wrong = frame(&s.file("rendered"), b);
        assert!(
            delta(frames[a], &right) < delta(frames[a], &wrong),
            "wrong scene or graphic at encoded frame {a}"
        );
    }
    let card = |image: &[u8]| -> i32 {
        (183..323)
            .map(|x| {
                let p = pixel(image, x, 403);
                i32::from(p[0]) - i32::from(p[2])
            })
            .sum()
    };
    assert!(
        card(frames[12]) - card(frames[11]) > 3000,
        "winner border should change in the same place on the exact encoded frame"
    );
}

#[test]
fn bounded_preview_range_matches_timeline_and_does_not_replace_a_folder() {
    let s = Scratch::new();
    inputs(&s);
    s.json("p.json", &baseline());
    let args = |start, count, step, out| {
        [
            "timeline",
            "preview-range",
            "p.json",
            "--start",
            start,
            "--count",
            count,
            "--step",
            step,
            "--output",
            out,
        ]
    };
    let report: Value = serde_json::from_slice(&ok(s.cli(&args("1", "3", "2", "review")))).unwrap();
    assert_eq!(
        report,
        json!({"command":"preview-range","first":1,"end":4,"step":2,"samples":2})
    );
    assert_eq!(frame(&s.file("review"), 0), [120, 0, 60].repeat(64));
    assert_eq!(frame(&s.file("review"), 1), [0, 0, 180].repeat(64));
    assert!(!s.file("review/frame-000002.png").exists());
    fails(
        s.cli(&args("1", "3", "1", "review")),
        "new output directory",
    );
    fails(s.cli(&args("1", "3", "0", "unsafe")), "in-bounds range");
    fails(s.cli(&args("1", "4", "1", "unsafe")), "in-bounds range");
    assert!(!s.file("unsafe").exists());
}

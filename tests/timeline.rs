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

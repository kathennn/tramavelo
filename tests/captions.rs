use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const BIN: &str = env!("CARGO_BIN_EXE_tramavelo");
static NEXT: AtomicUsize = AtomicUsize::new(0);
const WIDTH: usize = 480;
const HEIGHT: usize = 270;
const BG: [u8; 3] = [19, 36, 59];
const HOT: [u8; 3] = [246, 202, 91];

struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "tramavelo-caption-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        fs::create_dir(p.join("empty")).unwrap();
        Self(p)
    }
    fn write(&self, path: &str, doc: &Value) {
        fs::write(self.0.join(path), serde_json::to_vec_pretty(doc).unwrap()).unwrap();
    }
    fn cmd(&self, args: &[&str]) -> Output {
        Command::new(BIN)
            .current_dir(&self.0)
            .env("PATH", self.0.join("empty"))
            .env("FONTCONFIG_PATH", self.0.join("empty"))
            .env("FONTCONFIG_FILE", self.0.join("missing-fontconfig"))
            .args(args)
            .output()
            .unwrap()
    }
    fn rgb(&self, file: &str) -> Vec<u8> {
        imgdec::open(self.0.join(file))
            .unwrap()
            .into_rgb8()
            .into_raw()
    }
}
impl Drop for Temp {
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
fn fails(out: Output, match_text: &str) {
    assert!(
        !out.status.success() && String::from_utf8_lossy(&out.stderr).contains(match_text),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
}
fn pixels(color: [u8; 3], data: &[u8]) -> usize {
    data.chunks_exact(3).filter(|p| *p == color).count()
}
fn track(cues: &Value) -> Value {
    json!({"style":{"size":26,"color":[250,250,250,255],"align":"center","max_width":420},"cues":cues})
}
fn scene(caption: &Value) -> Value {
    let mut content = caption.clone();
    content["kind"] = json!("captions");
    json!({"schema":1,"width":WIDTH,"height":HEIGHT,"fps":10,"frames":9,"background":[BG[0],BG[1],BG[2],255],
        "layers":[{"transform":{"x":240,"y":193},"content":content}]})
}
fn timeline(source: Value, caption: &Value) -> Value {
    json!({"schema":1,"width":WIDTH,"height":HEIGHT,"fps":10,"sources":{"shot":source},"clips":[{"source":"shot","count":9}],
        "captions":{"x":240,"y":193,"track":caption}})
}

#[test]
fn imports_phrase_files_without_inventing_word_times() {
    let d = Temp::new();
    fs::write(
        d.0.join("captions.srt"),
        "\u{feff}1\r\n00:00:00,100 --> 00:00:00,300\r\n¿Frío o calor?\r\nSí, España.\r\n",
    )
    .unwrap();
    ok(d.cmd(&["captions", "import", "captions.srt", "--output", "srt.json"]));
    let srt: Value = serde_json::from_slice(&fs::read(d.0.join("srt.json")).unwrap()).unwrap();
    assert_eq!(
        srt,
        json!([{"start_ms":100,"end_ms":300,"text":"¿Frío o calor?\nSí, España."}])
    );
    fs::write(d.0.join("captions.vtt"),"WEBVTT - sample\n\nNOTE no speech times\n\nphrase-name\n00:00.100 --> 00:00.300\n¿Frío &amp; calor?\nSí, España.\n").unwrap();
    ok(d.cmd(&["captions", "import", "captions.vtt", "--output", "vtt.json"]));
    let vtt: Value = serde_json::from_slice(&fs::read(d.0.join("vtt.json")).unwrap()).unwrap();
    assert_eq!(
        vtt,
        json!([{"start_ms":100,"end_ms":300,"text":"¿Frío & calor?\nSí, España."}])
    );
    let mut style = track(&json!([]));
    style.as_object_mut().unwrap().remove("cues");
    style["file"] = json!("captions.vtt");
    d.write("motion.json", &scene(&style));
    let rgb = ok(d.cmd(&["motion", "motion.json", "--raw-rgb", "--threads", "1"]));
    let frames: Vec<_> = rgb.chunks_exact(WIDTH * HEIGHT * 3).collect();
    assert_eq!(frames.len(), 9);
    assert_eq!(frames[0], frames[3]);
    assert_eq!(frames[1], frames[2]);
    assert_ne!(frames[0], frames[1]);
    assert!(pixels([250; 3], frames[1]) > 250);
    assert_eq!(pixels(HOT, frames[1]), 0);
    let license = ok(d.cmd(&["captions", "font-license"]));
    assert!(String::from_utf8_lossy(&license).contains("SIL OPEN FONT LICENSE Version 1.1"));
}

#[test]
fn motion_and_timeline_use_identical_glyphs_layout_and_half_open_intervals() {
    let d = Temp::new();
    let cues = json!([
        {"start_ms":100,"end_ms":300,"text":"¿Frío o calor?\nSí, España."},
        {"start_ms":400,"end_ms":800,"words":[{"text":"Música","start_ms":400,"end_ms":500},{"text":"y"},{"text":"acción","start_ms":600,"end_ms":700}]}
    ]);
    d.write("words.json", &cues);
    let mut style = track(&cues);
    style.as_object_mut().unwrap().remove("cues");
    style["file"] = json!("words.json");
    d.write("motion.json", &scene(&style));
    let rendered = ok(d.cmd(&["motion", "motion.json", "--raw-rgb", "--threads", "1"]));
    tramavelo::render::save(
        &d.0.join("still.png"),
        WIDTH,
        HEIGHT,
        &BG.repeat(WIDTH * HEIGHT),
    )
    .unwrap();
    d.write(
        "timeline.json",
        &timeline(json!({"kind":"still","path":"still.png"}), &style),
    );
    ok(d.cmd(&[
        "timeline",
        "render",
        "timeline.json",
        "--output",
        "timeline",
    ]));
    let frames: Vec<_> = rendered.chunks_exact(WIDTH * HEIGHT * 3).collect();
    for (i, b) in frames.iter().enumerate() {
        assert_eq!(
            *b,
            d.rgb(&format!("timeline/frame-{i:06}.png")),
            "frame {i}"
        );
    }
    assert_eq!(frames[0], frames[3]);
    assert_eq!(frames[3], frames[8]);
    assert_eq!(frames[1], frames[2]);
    assert_ne!(frames[0], frames[1]);
    assert_eq!(frames[5], frames[7]);
    assert_ne!(frames[5], frames[0]);
    assert!(pixels(HOT, frames[4]) > 300 && pixels(HOT, frames[6]) > 300);
    assert_eq!(pixels(HOT, frames[5]), 0);
    assert!(pixels([250; 3], frames[5]) > 150);

    // Accent and inverted punctuation glyphs must be drawn, not substituted.
    let mut ascii = cues.clone();
    ascii[0]["text"] = json!("Frio o calor?\nSi, Espana.");
    d.write("plain.json", &scene(&track(&ascii)));
    let straightforward = ok(d.cmd(&["motion", "plain.json", "--raw-rgb", "--threads", "1"]));
    assert_ne!(
        frames[1],
        &straightforward[WIDTH * HEIGHT * 3..2 * WIDTH * HEIGHT * 3]
    );
}

#[test]
fn burns_captions_over_a_real_3d_render_and_keeps_output_times_on_trim() {
    let d = Temp::new();
    let fixture = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/orbital-relay.glb");
    ok(d.cmd(&[
        "render",
        fixture.to_str().unwrap(),
        "--rest",
        "--frames",
        "0..=8",
        "--fps",
        "10",
        "--size",
        "480x270",
        "--threads",
        "1",
        "--output",
        "shot",
    ]));
    let cues = json!([
        {"start_ms":100,"end_ms":300,"text":"¿Frío o calor?\nSí, España."},
        {"start_ms":400,"end_ms":800,"words":[{"text":"Música","start_ms":400,"end_ms":500},{"text":"y"},{"text":"acción","start_ms":600,"end_ms":700}]}
    ]);
    let doc = timeline(
        json!({"kind":"png_sequence","path":"shot","fps":10}),
        &track(&cues),
    );
    d.write("cut.json", &doc);
    ok(d.cmd(&[
        "timeline",
        "trim",
        "cut.json",
        "--clip",
        "0",
        "--start",
        "2",
        "--count",
        "7",
        "--output",
        "trimmed.json",
    ]));
    let trimmed: Value =
        serde_json::from_slice(&fs::read(d.0.join("trimmed.json")).unwrap()).unwrap();
    assert_eq!(trimmed["captions"]["track"]["cues"], cues);
    ok(d.cmd(&["timeline", "render", "trimmed.json", "--output", "trimmed"]));
    let get = |i| d.rgb(&format!("trimmed/frame-{i:06}.png"));
    for i in [0, 3] {
        assert_eq!(get(i), d.rgb(&format!("shot/frame-{:06}.png", i + 2)));
    }
    assert_ne!(get(1), d.rgb("shot/frame-000003.png"));
    assert!(pixels(HOT, &get(4)) > 300);
    assert_eq!(pixels(HOT, &get(5)), 0);
    assert!(pixels(HOT, &get(6)) > 300);
    #[cfg(feature = "native-media")]
    {
        ok(d.cmd(&[
            "timeline",
            "export",
            "trimmed.json",
            "--media",
            "native",
            "--output",
            "captions.mp4",
        ]));
        // Independent decoder for an actual H.264 burn-in, not used by Tramavelo.
        let oracle = Command::new("ffmpeg")
            .current_dir(&d.0)
            .args([
                "-nostdin",
                "-v",
                "error",
                "-i",
                "captions.mp4",
                "-vf",
                "select=eq(n\\,4)+eq(n\\,5)",
                "-fps_mode",
                "passthrough",
                "-threads",
                "1",
                "-pix_fmt",
                "rgb24",
                "-f",
                "rawvideo",
                "pipe:1",
            ])
            .output();
        if let Ok(decoded) = oracle {
            let frames = ok(decoded);
            let size = WIDTH * HEIGHT * 3;
            assert_eq!(frames.len(), 2 * size);
            let region = |frame: &[u8]| -> usize {
                frame
                    .chunks_exact(3)
                    .enumerate()
                    .filter(|(i, p)| {
                        (165..206).contains(&(i / WIDTH))
                            && p[0].abs_diff(HOT[0]) < 25
                            && p[1].abs_diff(HOT[1]) < 25
                            && p[2].abs_diff(HOT[2]) < 25
                    })
                    .count()
            };
            assert!(region(&frames[..size]) > 250);
            assert_eq!(region(&frames[size..]), 0);
        } else {
            assert!(
                std::env::var_os("TRAMAVELO_REQUIRE_FFMPEG").is_none(),
                "FFmpeg decoder required in this test run"
            );
        }
    }
    if let Some(out) = std::env::var_os("TRAMAVELO_CAPTION_FIXTURE_DIR") {
        let out = PathBuf::from(out);
        fs::create_dir_all(&out).unwrap();
        for (i, name) in [
            (1, "phrase-over-3d.png"),
            (4, "first-word-over-3d.png"),
            (5, "untimed-word-over-3d.png"),
            (6, "last-word-over-3d.png"),
        ] {
            fs::copy(
                d.0.join(format!("trimmed/frame-{i:06}.png")),
                out.join(name),
            )
            .unwrap();
        }
    }
}

#[test]
fn reports_bad_cues_and_missing_glyphs_before_writing() {
    let d = Temp::new();
    let run = || d.cmd(&["captions", "import", "bad.vtt", "--output", "bad.json"]);
    for (vtt, reason) in [
        (
            "WEBVTT\n\n00:00.000 --> 00:00.200 align:end\nText\n",
            "unsupported cue settings",
        ),
        (
            "WEBVTT\n\n00:00.000 --> 00:00.200\n<v Name>Text\n",
            "not markup",
        ),
        (
            "WEBVTT\n\n00:00.000 --> 00:00.200\nText\n\n00:00.150 --> 00:00.500\nOverlap\n",
            "not overlap",
        ),
    ] {
        fs::write(d.0.join("bad.vtt"), vtt).unwrap();
        fails(run(), reason);
        assert!(!d.0.join("bad.json").exists());
    }
    d.write(
        "missing.json",
        &scene(&track(&json!([{"start_ms":0,"end_ms":100,"text":"中"}]))),
    );
    fails(
        d.cmd(&["motion", "missing.json", "--check"]),
        "font default has no glyph for U+4E2D",
    );
    // The alias map lets local fonts replace the bundled face, not silently fall back.
    let custom =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/motion/NotoSansMono-Regular.ttf");
    fs::copy(custom, d.0.join("local.ttf")).unwrap();
    let mut custom_track = track(&json!([{"start_ms":0,"end_ms":100,"text":"¿Música?"}]));
    custom_track["style"]["font"] = json!("local");
    let mut local = scene(&custom_track);
    local["fonts"] = json!({"local":"local.ttf"});
    d.write("local.json", &local);
    ok(d.cmd(&["motion", "local.json", "--check"]));
    local["fonts"]["local"] = json!("../local.ttf");
    d.write("local.json", &local);
    fails(
        d.cmd(&["motion", "local.json", "--check"]),
        "relative path inside the scene folder",
    );
}

#[test]
fn short_groups_preserve_source_timing_punctuation_and_untimed_words() {
    let d = Temp::new();
    let cues = json!([
        {"start_ms":0,"end_ms":850,"words":[
            {"text":"¿Cuándo","start_ms":20,"end_ms":100},{"text":"brilla"},
            {"text":"más","start_ms":190,"end_ms":250},{"text":"la","start_ms":300,"end_ms":360},
            {"text":"señal?","start_ms":390,"end_ms":480},{"text":"¡Ahora,","start_ms":520,"end_ms":600},
            {"text":"sí!","start_ms":650,"end_ms":700},{"text":"España."}
        ]},
        {"start_ms":900,"end_ms":1250,"text":"¡Sí, música!\nEn España."}
    ]);
    d.write("source.json", &cues);
    ok(d.cmd(&[
        "captions",
        "group",
        "source.json",
        "--max-words",
        "5",
        "--output",
        "grouped.json",
    ]));
    let grouped: Vec<Value> =
        serde_json::from_slice(&fs::read(d.0.join("grouped.json")).unwrap()).unwrap();
    assert_eq!(grouped.len(), 3);
    assert_eq!(grouped[0]["start_ms"], 0);
    assert_eq!(grouped[1]["end_ms"], 850);
    assert_eq!(grouped[0]["end_ms"], grouped[1]["start_ms"]);
    assert_eq!(grouped[1]["start_ms"], grouped[1]["words"][0]["start_ms"]);
    assert!(grouped[..2]
        .iter()
        .all(|cue| (3..=5).contains(&cue["words"].as_array().unwrap().len())));
    let words: Vec<_> = grouped[..2]
        .iter()
        .flat_map(|cue| cue["words"].as_array().unwrap().iter().cloned())
        .collect();
    assert_eq!(&words, cues[0]["words"].as_array().unwrap());
    assert_eq!(grouped[2], cues[1]);
    let bad = json!([{"start_ms":0,"end_ms":500,"text":"Una frase larga sigue sin tener marcas"}]);
    d.write("bad.json", &bad);
    fails(
        d.cmd(&["captions", "group", "bad.json", "--output", "no.json"]),
        "no word timing",
    );
    assert!(!d.0.join("no.json").exists());
    d.write("bad.json",&json!([{"start_ms":0,"end_ms":500,"words":(0..8).map(|i|json!({"text":format!("w{i}")})).collect::<Vec<_>>()}]));
    fails(
        d.cmd(&["captions", "group", "bad.json", "--output", "no.json"]),
        "cannot split at real word boundaries",
    );
    assert!(!d.0.join("no.json").exists());
}

#[test]
fn portrait_caps_keep_word_positions_on_2d_and_3d_at_two_sizes() {
    let d = Temp::new();
    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/portrait-captions/make.py");
    for scale in [1usize, 2] {
        let (w, h) = (360 * scale, 640 * scale);
        let path = format!("demo-{scale}");
        ok(Command::new("python3")
            .arg(&file)
            .arg(d.0.join(&path))
            .arg("--width")
            .arg(w.to_string())
            .arg("--tramavelo")
            .arg(BIN)
            .output()
            .unwrap());
        let render = |frame: usize| {
            let out = format!("{scale}-{frame}.png");
            ok(d.cmd(&[
                "timeline",
                "preview",
                &format!("{path}/project.json"),
                "--frame",
                &frame.to_string(),
                "--output",
                &out,
            ]));
            d.rgb(&out)
        };
        let frames = [0, 1, 2, 3, 4, 5, 6, 7, 13].map(render);
        let crop = |data: &[u8], x: usize, y: usize, ww: usize, hh: usize| -> Vec<u8> {
            let (x, y, ww, hh) = (x * scale, y * scale, ww * scale, hh * scale);
            (y..y + hh)
                .flat_map(|j| data[(j * w + x) * 3..(j * w + x + ww) * 3].iter().copied())
                .collect()
        };
        let amber = [255, 199, 83];
        assert_eq!(pixels(amber, &frames[0]), 0);
        for i in [1, 2, 3, 5] {
            assert!(pixels(amber, &frames[i]) > 250 * scale * scale);
        }
        for i in [4, 6, 7, 8] {
            assert_eq!(pixels(amber, &frames[i]), 0);
        }
        assert_eq!(
            frames[6], frames[8],
            "take caption off at exact 600ms and 1300ms endings"
        );
        assert_ne!(frames[6], frames[7]); // phrase-only cue has glyphs but never highlights
        assert_eq!(
            crop(&frames[1], 65, 151, 228, 26),
            crop(&frames[2], 65, 151, 228, 26),
            "same second line while emphasis changes above it"
        );
        assert_eq!(
            crop(&frames[3], 65, 114, 228, 28),
            crop(&frames[4], 65, 114, 228, 28),
            "a word on the second line cannot move the first line"
        );
        assert_eq!(
            crop(&frames[3], 130, 151, 146, 26),
            crop(&frames[4], 130, 151, 146, 26),
            "untimed and neighboring words do not jump"
        );
        assert_eq!(
            crop(&frames[3], 30, 424, 300, 120),
            crop(&frames[6], 30, 424, 300, 120),
            "caption does not collide with the reserved device band"
        );
        assert_ne!(
            crop(&frames[1], 35, 245, 290, 110),
            crop(&frames[3], 35, 245, 290, 110),
            "real 2D-to-3D source cut"
        );
        let motion = ok(d.cmd(&[
            "motion",
            &format!("{path}/motion-captioned.json"),
            "--raw-rgb",
            "--threads",
            "1",
        ]));
        for i in [1, 2, 3, 4, 5] {
            assert_eq!(
                crop(
                    &motion[i * w * h * 3..(i + 1) * w * h * 3],
                    65,
                    114,
                    229,
                    62
                ),
                crop(&frames[i], 65, 114, 229, 62),
                "shared compositor at width {w}, frame {i}"
            );
        }
        let xy: Vec<_> = frames[1]
            .chunks_exact(3)
            .enumerate()
            .filter(|(_, rgb)| *rgb == amber)
            .map(|(i, _)| [i % w, i / w])
            .collect();
        assert!(xy.iter().all(|[x, y]| *x >= 52 * scale
            && *x <= 189 * scale
            && *y >= 108 * scale
            && *y <= 148 * scale));
        if scale == 1 {
            let mut project: Value =
                serde_json::from_slice(&fs::read(d.0.join(&path).join("project.json")).unwrap())
                    .unwrap();
            project["captions"]["track"]["portrait"]["top_percent"] = json!(69);
            d.write(&format!("{path}/collision.json"), &project);
            fails(
                d.cmd(&[
                    "timeline",
                    "preview",
                    &format!("{path}/collision.json"),
                    "--frame",
                    "1",
                    "--output",
                    "invalid.png",
                ]),
                "intersects a reserved overlay",
            );
            assert!(!d.0.join("invalid.png").exists());
            project["captions"]["track"]["portrait"]["top_percent"] = json!(17);
            project["captions"]["track"]["portrait"]["margins_percent"] = json!([45, 45]);
            d.write(&format!("{path}/tight.json"), &project);
            fails(
                d.cmd(&["timeline", "inspect", &format!("{path}/tight.json")]),
                "cannot fit between margins",
            );
        }
    }
}

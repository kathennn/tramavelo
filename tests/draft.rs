use imgdec::{imageops, RgbImage};
use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const BIN: &str = env!("CARGO_BIN_EXE_tramavelo");
static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Root(PathBuf);
impl Root {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "tramavelo-draft-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        fs::create_dir(p.join("empty")).unwrap();
        Self(p)
    }
    fn run(&self, args: &[&str]) -> Output {
        let mut cmd = Command::new(BIN);
        cmd.current_dir(&self.0).args(args);
        if cfg!(feature = "native-media") {
            cmd.env("PATH", self.0.join("empty"));
        }
        cmd.output().unwrap()
    }
    fn img(&self, p: &str) -> RgbImage {
        imgdec::open(self.0.join(p)).unwrap().to_rgb8()
    }
    fn json(&self, p: &str) -> Value {
        serde_json::from_slice(&fs::read(self.0.join(p)).unwrap()).unwrap()
    }
    fn write(&self, p: &str, v: Value) {
        fs::write(self.0.join(p), serde_json::to_vec(&v).unwrap()).unwrap();
    }
}
impl Drop for Root {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn ok(o: Output) -> Output {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    o
}
fn fails(o: Output, msg: &str) {
    assert!(
        !o.status.success() && String::from_utf8_lossy(&o.stderr).contains(msg),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}
fn backend() -> [&'static str; 2] {
    [
        "--media",
        if cfg!(feature = "native-media") {
            "native"
        } else {
            "ffmpeg"
        },
    ]
}
fn final_path(kind: &str, n: usize) -> String {
    format!("final-{kind}/frame-{n:06}.png")
}

#[test]
fn same_clock_for_portrait_2d_and_3d_cuts_captions_audio_and_checkpoints() {
    if !cfg!(feature = "native-media") && Command::new("ffprobe").arg("-version").output().is_err()
    {
        assert_ne!(
            std::env::var("TRAMAVELO_REQUIRE_FFMPEG").as_deref(),
            Ok("1")
        );
        eprintln!(
            "Skipping FFmpeg draft path: no ffprobe. The native-media build runs with empty PATH."
        );
        return;
    }
    let d = Root::new();
    ok(Command::new("python3")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/draft/make.py"))
        .arg(BIN)
        .arg(d.0.join("project"))
        .output()
        .unwrap());
    let media = backend();
    for kind in ["2d", "3d"] {
        let input = format!("project/portrait-{kind}.json");
        let before = fs::read(d.0.join(&input)).unwrap();
        let final_dir = format!("final-{kind}");
        let plain = format!("plain-{kind}");
        ok(d.run(&[
            "timeline", "render", &input, "--output", &final_dir, media[0], media[1],
        ]));
        let out = ok(d.run(&[
            "timeline",
            "draft",
            &input,
            "--fps",
            "7",
            "--start",
            "3",
            "--count",
            "27",
            "--output",
            &plain,
            "--format",
            "json",
            "--progress",
            "jsonl",
            media[0],
            media[1],
        ]));
        let m: Value = serde_json::from_slice(&out.stdout).unwrap();
        assert_eq!(m, d.json(&format!("{plain}/draft-preview.json")));
        assert_eq!(m["status"], "complete");
        assert_eq!(m["exact_duration"], json!({"frames":27,"fps":12}));
        assert_eq!(m["duration_seconds"], 2.25);
        assert!((m["nominal_picture_duration_seconds"].as_f64().unwrap() - 2.25) < 1. / 7.);
        let map = m["sampled_project_frames"].as_array().unwrap();
        assert_eq!(map.len(), 16);
        for (i, value) in map.iter().enumerate() {
            let f = value.as_u64().unwrap() as usize;
            assert_eq!(f, 3 + i * 12 / 7);
            assert_eq!(
                d.img(&format!("{plain}/draft-frames/draft-{i:06}.png")),
                d.img(&final_path(kind, f))
            );
        }
        let progress: Value = serde_json::from_slice(&out.stderr).unwrap();
        assert_eq!(progress["stage"], "draft_first_frame");
        assert_eq!(progress["project_frame"], 3);
        assert!(m["complete_ms"].as_f64().unwrap() >= progress["elapsed_ms"].as_f64().unwrap());
        for cue in [4, 13, 25] {
            let i = map.iter().position(|x| x.as_u64().unwrap() >= cue).unwrap();
            let wait = i as f64 / 7. - (cue - 3) as f64 / 12.;
            assert!((0. ..1. / 7.).contains(&wait));
            assert_ne!(
                d.img(&final_path(kind, cue as usize - 1)),
                d.img(&final_path(kind, cue as usize))
            );
        }
        let audio = &m["audio"];
        assert_eq!(audio["source_start_sample"], 12000);
        assert_eq!(audio["source_end_sample_exclusive"], 120000);
        assert_eq!(audio["samples"], 108000);
        assert_eq!(audio["padded_samples"], 0);
        let samples: Vec<i16> =
            hound::WavReader::open(d.0.join(format!("{plain}/draft-audio.wav")))
                .unwrap()
                .into_samples::<i16>()
                .map(Result::unwrap)
                .collect();
        let original: Vec<i16> = hound::WavReader::open(d.0.join("project/mix.wav"))
            .unwrap()
            .into_samples::<i16>()
            .map(Result::unwrap)
            .collect();
        assert_eq!(samples, original[12000..120000]);
        for (cue, pulse) in [(4, 9000), (13, -12000), (25, 16000)] {
            assert_eq!(samples[(cue - 3) * 4000 - 1], 0);
            assert_eq!(samples[(cue - 3) * 4000], pulse);
        }
        let review = format!("review-{kind}");
        ok(d.run(&[
            "timeline",
            "draft",
            &input,
            "--fps",
            "6",
            "--size",
            "90x160",
            "--safe-area",
            "10,12,10,15",
            "--checkpoints",
            "project/review.json",
            "--output",
            &review,
            media[0],
            media[1],
        ]));
        let m = d.json(&format!("{review}/draft-preview.json"));
        let points = m["checkpoints"].as_array().unwrap();
        assert_eq!(points.len(), 6);
        for (i, f) in [0, 4, 13, 15, 25, 31].into_iter().enumerate() {
            let p = &points[i];
            assert_eq!(p["project_frame"], f);
            assert_eq!(p["time_seconds"], f as f64 / 12.);
            let checkpoint = d.img(&format!("{review}/{}", p["file"].as_str().unwrap()));
            let original = d.img(&final_path(kind, f));
            let expected = imageops::resize(&original, 90, 160, imageops::FilterType::Triangle);
            let mut changes = 0usize;
            for (x, y, pixel) in checkpoint.enumerate_pixels() {
                if pixel != expected.get_pixel(x, y) {
                    assert!(matches!(x, 9 | 80) || matches!(y, 19 | 135));
                    changes += 1;
                }
            }
            assert!(changes > 50);
        }
        assert_eq!(points[5]["name"], "final card");
        assert_eq!(before, fs::read(d.0.join(&input)).unwrap());
        assert!(!d.0.join(&review).join("manifest.json").exists());
        let pics = format!("{review}/draft-frames");
        fails(
            d.run(&[
                "video",
                &pics,
                "--manifest",
                "--output",
                "bad.mp4",
                media[0],
                media[1],
            ]),
            "manifest",
        );
        fails(
            d.run(&[
                "timeline", "draft", &input, "--fps", "6", "--output", &review, media[0], media[1],
            ]),
            "already exists",
        );
        assert_eq!(m, d.json(&format!("{review}/draft-preview.json")));
    }
    ok(d.run(&[
        "motion",
        "draft",
        "project/motion-0.json",
        "--fps",
        "6",
        "--output",
        "draft-motion",
    ]));
    assert_eq!(
        d.img("draft-motion/draft-frames/draft-000002.png"),
        d.img("project/shot-0/frame-000004.png")
    );
    ok(d.run(&[
        "draft",
        "project/orbit.glb",
        "--camera",
        "camera",
        "--clip",
        "Motion",
        "--project-frames",
        "13",
        "--project-size",
        "180x320",
        "--project-fps",
        "12",
        "--quality",
        "preview",
        "--threads",
        "1",
        "--fps",
        "6",
        "--output",
        "draft-scene",
    ]));
    assert_eq!(
        d.img("draft-scene/draft-frames/draft-000002.png"),
        d.img("project/orbit/frame-000004.png")
    );
    d.write(
        "bad-checkpoint.json",
        json!([{"name":"after interval","frame":13}]),
    );
    fails(
        d.run(&[
            "motion",
            "draft",
            "project/motion-0.json",
            "--fps",
            "6",
            "--checkpoints",
            "bad-checkpoint.json",
            "--output",
            "invalid",
        ]),
        "outside the selected draft range",
    );
    fails(
        d.run(&[
            "motion",
            "draft",
            "project/motion-0.json",
            "--size",
            "120x160",
            "--output",
            "invalid",
        ]),
        "aspect ratio",
    );
    assert!(!d.0.join("invalid").exists());
}

use serde_json::Value;
use std::{
    fs,
    io::{BufRead, BufReader},
    path::{Path, PathBuf},
    process::{Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Scratch(PathBuf);
impl Scratch {
    fn new() -> Self {
        let n = NEXT.fetch_add(1, Ordering::Relaxed);
        let root =
            std::env::temp_dir().join(format!("tramavelo-animation-%-{}-{n}", std::process::id()));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn join(&self, p: &str) -> PathBuf {
        self.0.join(p)
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_tramavelo"))
}
fn scene() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden/scenes/skinning.glb")
}
fn render(scene: &Path, dir: &Path, flag: &str, frames: &str, size: &str) -> Command {
    let mut c = bin();
    c.arg("render")
        .arg(scene)
        .args([
            "--camera",
            "GoldenCamera",
            "--clip",
            "Bend",
            "--frames",
            frames,
            "--fps",
            "24",
            "--quality",
            "balanced",
            "--size",
            size,
            "--jobs",
            "1",
            "--threads",
            "2",
            "--progress",
            "jsonl",
            "--format",
            "json",
            flag,
            "--output",
        ])
        .arg(dir);
    c
}
fn frame(dir: &Path, n: usize) -> PathBuf {
    dir.join(format!("frame-{n:06}.png"))
}
fn video(dir: &Path, out: &Path) -> Command {
    let mut c = bin();
    c.arg("video")
        .arg(dir)
        .args(["--format", "json", "--progress", "jsonl", "--output"])
        .arg(out);
    c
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
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(
        !out.status.success() && text.contains(why),
        "wanted {why:?}, got {text}"
    );
}

#[test]
fn interrupted_render_resumes_exactly_and_refuses_drift_or_unrelated_data() {
    let scratch = Scratch::new();
    let root = scratch.join("interrupted");
    let copy = scratch.join("same.glb");
    let original = scene();
    fs::copy(&original, &copy).unwrap();
    let frames = "0..=17";
    let dim = "192x192";
    let mut child = render(&original, &root, "--manifest", frames, dim)
        .stderr(Stdio::piped())
        .stdout(Stdio::null())
        .spawn()
        .unwrap();
    let mut progress = BufReader::new(child.stderr.take().unwrap());
    let found = (&mut progress)
        .lines()
        .map_while(Result::ok)
        .any(|line| serde_json::from_str::<Value>(&line).is_ok_and(|o| o["status"] == "rendered"));
    let killed = child.kill();
    let status = child.wait().unwrap();
    assert!(found && killed.is_ok() && !status.success());
    let partial = (0..18).filter(|i| frame(&root, *i).is_file()).count();
    assert!(
        (1..18).contains(&partial),
        "should be genuinely incomplete; got {partial}"
    );
    let first = fs::read(frame(&root, 0)).unwrap();
    let manifest: Value =
        serde_json::from_slice(&fs::read(root.join("render-manifest.json")).unwrap()).unwrap();
    assert_eq!(manifest["camera"], "GoldenCamera");
    assert_eq!(manifest["clip"], "Bend");
    assert_eq!(manifest["frames"].as_array().unwrap().len(), 18);
    assert_eq!(manifest["settings"]["coverage_samples"], 9);
    assert_eq!(
        manifest["input_files"]["scene"]["sha256"]
            .as_str()
            .unwrap()
            .len(),
        64
    );
    fails(
        render(&copy, &root, "--resume", frames, "190x192")
            .output()
            .unwrap(),
        "incompatible output settings",
    );
    fails(
        render(&copy, &root, "--resume", "1..=17", dim)
            .output()
            .unwrap(),
        "incompatible requested frame indices",
    );
    let mut changed = fs::read(&copy).unwrap();
    let i = changed.windows(4).position(|w| w == b"Bend").unwrap();
    changed[i..i + 4].copy_from_slice(b"Wind");
    fs::write(&copy, &changed).unwrap();
    // Use the changed clip name so the altered GLB is otherwise valid.
    let altered = bin()
        .arg("render")
        .arg(&copy)
        .args([
            "--camera",
            "GoldenCamera",
            "--clip",
            "Wind",
            "--frames",
            frames,
            "--fps",
            "24",
            "--quality",
            "balanced",
            "--size",
            dim,
            "--resume",
            "--output",
        ])
        .arg(&root)
        .output()
        .unwrap();
    fails(altered, "incompatible scene");
    fs::copy(&original, &copy).unwrap();
    let report = ok(render(&copy, &root, "--resume", frames, dim)
        .output()
        .unwrap());
    assert_eq!(report["reused_frames"], partial);
    assert_eq!(report["rendered_frames"], 18 - partial);
    assert_eq!(fs::read(frame(&root, 0)).unwrap(), first);
    assert_ne!(
        fs::read(frame(&root, 17)).unwrap(),
        first,
        "clip should visibly change"
    );
    let fresh = scratch.join("complete");
    ok(render(&original, &fresh, "--manifest", frames, dim)
        .output()
        .unwrap());
    for i in 0..18 {
        assert_eq!(
            fs::read(frame(&root, i)).unwrap(),
            fs::read(frame(&fresh, i)).unwrap(),
            "frame {i}"
        );
    }
    // A committed receipt without a PNG is the state if interrupted before the last link.
    fs::remove_file(frame(&root, 4)).unwrap();
    let recovered = ok(render(&copy, &root, "--resume", frames, dim)
        .output()
        .unwrap());
    assert_eq!(recovered["rendered_frames"], 1);
    assert_eq!(
        fs::read(frame(&root, 4)).unwrap(),
        fs::read(frame(&fresh, 4)).unwrap()
    );
    let reused = ok(render(&copy, &root, "--resume", frames, dim)
        .output()
        .unwrap());
    assert_eq!(reused["reused_frames"], 18);
    assert_eq!(reused["rendered_frames"], 0);
    fs::write(frame(&root, 7), b"unrelated bytes").unwrap();
    fails(
        render(&copy, &root, "--resume", frames, dim)
            .output()
            .unwrap(),
        "unverified frame",
    );
    fails(
        render(&copy, &root, "--manifest", frames, dim)
            .output()
            .unwrap(),
        "directory is not empty",
    );
    assert_eq!(fs::read(frame(&root, 7)).unwrap(), b"unrelated bytes");
    let lost_receipt = root.join(".tramavelo-frames/frame-000008.json");
    fs::copy(frame(&fresh, 7), frame(&root, 7)).unwrap();
    fs::remove_file(lost_receipt).unwrap();
    fails(
        render(&copy, &root, "--resume", frames, dim)
            .output()
            .unwrap(),
        "unverified frame",
    );
}

#[test]
fn preflight_detects_gap_crc_dimensions_and_unavailable_encoder() {
    let scratch = Scratch::new();
    let root = scratch.join("legacy");
    let donor = scratch.join("other-size");
    let no_bin = scratch.join("empty-path");
    fs::create_dir(&no_bin).unwrap();
    let out = scratch.join("clip.mp4");
    ok(render(&scene(), &root, "--overwrite", "0..=2", "64x64")
        .output()
        .unwrap());
    let middle = fs::read(frame(&root, 1)).unwrap();
    fs::remove_file(frame(&root, 1)).unwrap();
    fails(
        video(&root, &out).env("PATH", &no_bin).output().unwrap(),
        "missing input PNG frame-000001.png",
    );
    let mut truncated = middle.clone();
    truncated.truncate(truncated.len() - 30);
    fs::write(frame(&root, 1), &truncated).unwrap();
    fails(
        video(&root, &out).env("PATH", &no_bin).output().unwrap(),
        "invalid input PNG frame-000001.png",
    );
    let mut broken_crc = middle.clone();
    *broken_crc.last_mut().unwrap() ^= 1;
    fs::write(frame(&root, 1), &broken_crc).unwrap();
    fails(
        video(&root, &out).env("PATH", &no_bin).output().unwrap(),
        "invalid input PNG frame-000001.png",
    );
    ok(render(&scene(), &donor, "--overwrite", "0..=0", "68x68")
        .output()
        .unwrap());
    fs::copy(frame(&donor, 0), frame(&root, 1)).unwrap();
    fails(
        video(&root, &out).env("PATH", &no_bin).output().unwrap(),
        "is 68x68, expected 64x64",
    );
    fs::write(frame(&root, 1), middle).unwrap();
    fails(
        video(&root, &out).arg("--manifest").output().unwrap(),
        "render-manifest.json not found",
    );
    fails(
        video(&root, &out).env("PATH", &no_bin).output().unwrap(),
        "ffmpeg not found on PATH",
    );
    assert!(!out.exists());
    fs::write(&out, b"previous MP4 bytes").unwrap();
    fails(
        video(&root, &out).env("PATH", &no_bin).output().unwrap(),
        "output exists",
    );
    fails(
        video(&root, &out)
            .arg("--overwrite")
            .env("PATH", &no_bin)
            .output()
            .unwrap(),
        "ffmpeg not found on PATH",
    );
    assert_eq!(fs::read(&out).unwrap(), b"previous MP4 bytes");
    assert_eq!(
        fs::read_dir(&scratch.0)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|e| e.file_name().to_string_lossy().starts_with(".render-temp-"))
            .count(),
        0
    );
}

#[test]
fn real_ffmpeg_exports_and_verifies_an_animated_mp4() {
    let available = ["ffmpeg", "ffprobe"].iter().all(|b| {
        Command::new(b)
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
    });
    if !available {
        assert!(
            std::env::var_os("TRAMAVELO_REQUIRE_FFMPEG").is_none(),
            "test requires FFmpeg and ffprobe"
        );
        eprintln!("skip real MP4 export: install FFmpeg and ffprobe");
        return;
    }
    let scratch = Scratch::new();
    let root = scratch.join("with spaces % here");
    let out = scratch.join("video preview.mp4");
    ok(render(&scene(), &root, "--manifest", "4..=12", "128x128")
        .output()
        .unwrap());
    assert_ne!(
        fs::read(frame(&root, 4)).unwrap(),
        fs::read(frame(&root, 12)).unwrap()
    );
    fails(
        video(&root, &out).args(["--fps", "25"]).output().unwrap(),
        "FPS disagrees",
    );
    fails(
        video(&root, &out).args(["--count", "10"]).output().unwrap(),
        "outside the render manifest",
    );
    let got = ok(video(&root, &out)
        .args(["--manifest", "--size", "128x128", "--codec", "h264"])
        .output()
        .unwrap());
    assert_eq!(got["count"], 9);
    assert_eq!(got["frame_first"], 4);
    assert_eq!(got["frame_last"], 12);
    assert_eq!(got["duration_seconds"], 0.375);
    assert_eq!(got["manifest_verified"], true);
    assert!(got["encode_ms"].as_f64().unwrap() > 0.);
    let status = Command::new("ffmpeg")
        .args(["-nostdin", "-v", "error", "-xerror", "-i"])
        .arg(&out)
        .args(["-map", "0:v:0", "-f", "null", "-"])
        .status()
        .unwrap();
    assert!(status.success(), "finished MP4 should decode cleanly");
    let before = fs::read(&out).unwrap();
    fs::remove_file(frame(&root, 10)).unwrap();
    fails(
        video(&root, &out).arg("--overwrite").output().unwrap(),
        "missing input PNG frame-000010.png",
    );
    assert_eq!(fs::read(&out).unwrap(), before);
    let selected = scratch.join("selected.mp4");
    let got = ok(video(&root, &selected)
        .args(["--start", "5", "--count", "3"])
        .output()
        .unwrap());
    assert_eq!(got["frame_first"], 5);
    assert_eq!(got["frame_last"], 7);
}

use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Child, Command, Output, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
    thread,
    time::{Duration, Instant},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Work(PathBuf);
impl Work {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!(
            "tramavelo-queue-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn cmd(&self, args: &[&str]) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tramavelo"));
        c.current_dir(&self.0)
            .args(args)
            .env("PATH", self.0.join("empty-path"));
        c
    }
    fn run(&self, args: &[&str]) -> Output {
        self.cmd(args).output().unwrap()
    }
    fn json(&self, name: &str, v: &Value) {
        fs::write(self.0.join(name), serde_json::to_vec_pretty(v).unwrap()).unwrap();
    }
    fn read(&self, name: &str) -> Value {
        self.try_read(name).unwrap()
    }
    fn try_read(&self, name: &str) -> Option<Value> {
        serde_json::from_slice(&fs::read(self.0.join(name)).ok()?).ok()
    }
    fn add(&self, kind: &str, project: &str, output: &str) {
        ok(self.run(&[
            "queue",
            "add",
            "queue.json",
            "--kind",
            kind,
            "--project",
            project,
            "--output",
            output,
        ]));
    }
    fn report(&self) -> Value {
        let o = ok(self.run(&["queue", "report", "queue.json", "--format", "json"]));
        serde_json::from_slice(&o.stdout).unwrap()
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn ok(o: Output) -> Output {
    assert!(
        o.status.success(),
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
    o
}
fn bad(o: Output, s: &str) {
    assert!(
        !o.status.success() && String::from_utf8_lossy(&o.stderr).contains(s),
        "{}\n{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    );
}
fn motion() -> Value {
    json!({"schema":1,"width":32,"height":32,"fps":10,"frames":3,"background":[10,20,30,255],"layers":[{"content":{"kind":"shape","shape":{"kind":"rect","x":3,"y":4,"w":9,"h":8},"fill":{"kind":"solid","color":[230,80,40,255]}}}]})
}

#[test]
fn queue_persists_order_and_continues_without_replacing_any_verified_output() {
    let w = Work::new();
    w.json("a.json", &motion());
    w.json("b.json", &motion());
    tramavelo::render::save(
        &w.0.join("green.png"),
        32,
        32,
        &[20, 160, 70].repeat(32 * 32),
    )
    .unwrap();
    w.json("timeline.json",&json!({"schema":1,"width":32,"height":32,"fps":10,"sources":{"still":{"kind":"still","path":"green.png"}},"clips":[{"source":"still","count":3}]}));
    ok(w.run(&["queue", "init", "queue.json"]));
    bad(w.run(&["queue", "init", "queue.json"]), "already exists");
    bad(
        w.run(&[
            "queue",
            "add",
            "queue.json",
            "--kind",
            "motion",
            "--project",
            "missing.json",
            "--output",
            "missing",
        ]),
        "queued input missing.json",
    );
    w.add("motion", "a.json", "a-out");
    bad(
        w.run(&[
            "queue",
            "add",
            "queue.json",
            "--kind",
            "motion",
            "--project",
            "a.json",
            "--output",
            "./a-out",
        ]),
        "collides with job 1",
    );
    bad(
        w.run(&[
            "queue",
            "add",
            "queue.json",
            "--kind",
            "timeline",
            "--project",
            "timeline.json",
            "--output",
            "x",
            "--frames",
            "0..=2",
        ]),
        "not supported for timeline",
    );
    w.add("motion", "b.json", "b-out");
    w.add("timeline", "timeline.json", "c-out");
    w.add("motion", "a.json", "canceled-out");
    ok(w.run(&["queue", "move", "queue.json", "--job", "3", "--to", "1"]));
    assert_eq!(w.report()["jobs"][1]["id"], 3);
    ok(w.run(&["queue", "move", "queue.json", "--job", "2", "--to", "1"]));
    ok(w.run(&["queue", "cancel", "queue.json", "--job", "4"]));
    fs::remove_file(w.0.join("b.json")).unwrap();
    bad(
        w.run(&[
            "queue",
            "run",
            "queue.json",
            "--on-failure",
            "stop",
            "--report",
            "stop.json",
        ]),
        "one or more failed jobs",
    );
    let stop = w.read("stop.json");
    assert_eq!(stop["run_job_ids"], json!([1, 2]));
    assert_eq!(
        stop["totals"],
        json!({"completed":1,"failed":1,"queued":1,"canceled":1,"running":0,"interrupted":0})
    );
    assert_eq!(stop["jobs"][0]["state"], "completed");
    assert!(stop["jobs"][1]["error"]
        .as_str()
        .unwrap()
        .contains("input is missing"));
    let saved = fs::read(w.0.join("a-out/frames/frame-000000.png")).unwrap();
    assert_eq!(w.read("a-out/queue-receipt.json")["job"], 1);
    let log = fs::read_to_string(
        stop["jobs"][0]["attempts"][0]["progress_log"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let lines: Vec<Value> = log
        .lines()
        .map(|x| serde_json::from_str(x).unwrap())
        .collect();
    assert_eq!(lines[0]["event"], "started");
    assert!(lines
        .iter()
        .any(|x| x["event"] == "progress" && x["visible_frames"] == 3));
    assert_eq!(lines.last().unwrap()["event"], "committed");
    assert!(!w.0.join("c-out").exists());
    bad(
        w.run(&["queue", "retry", "queue.json", "--job", "1"]),
        "only failed, interrupted or canceled",
    );
    bad(
        w.run(&[
            "queue",
            "retry",
            "queue.json",
            "--job",
            "2",
            "--verified-resume",
        ]),
        "only for GLB",
    );
    w.json("b.json", &motion());
    ok(w.run(&["queue", "retry", "queue.json", "--job", "2"]));
    fs::create_dir(w.0.join("b-out")).unwrap();
    fs::write(w.0.join("b-out/sentinel.txt"), b"existing").unwrap();
    bad(
        w.run(&[
            "queue",
            "run",
            "queue.json",
            "--on-failure",
            "continue",
            "--report",
            "continue.json",
        ]),
        "one or more failed jobs",
    );
    let end = w.read("continue.json");
    assert_eq!(end["run_job_ids"], json!([2, 3]));
    assert_eq!(end["jobs"][1]["attempts"].as_array().unwrap().len(), 2);
    assert_eq!(end["jobs"][2]["state"], "completed");
    assert_eq!(end["jobs"][3]["state"], "canceled");
    assert_eq!(
        saved,
        fs::read(w.0.join("a-out/frames/frame-000000.png")).unwrap()
    );
    assert_eq!(
        fs::read(w.0.join("b-out/sentinel.txt")).unwrap(),
        b"existing"
    );
    assert_eq!(fs::read_dir(w.0.join("b-out")).unwrap().count(), 1);
    assert!(!w.0.join("canceled-out").exists());
    assert!(w.0.join("c-out/frames/frame-000000.png").is_file());
    bad(
        w.run(&["queue", "run", "queue.json", "--report", "continue.json"]),
        "needs a new .json path",
    );
}

struct Kill(Child);
impl Drop for Kill {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn interrupted_queue_job_is_detected_and_only_verified_glb_frames_can_be_reused() {
    let w = Work::new();
    fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/orbital-relay.glb"),
        w.0.join("orbit.glb"),
    )
    .unwrap();
    ok(w.run(&["queue", "init", "queue.json"]));
    ok(w.run(&[
        "queue",
        "add",
        "queue.json",
        "--kind",
        "glb",
        "--project",
        "orbit.glb",
        "--output",
        "orbit-out",
        "--camera",
        "Camera",
        "--clip",
        "Motion",
        "--frames",
        "0..=48",
        "--fps",
        "24",
        "--size",
        "256x144",
        "--quality",
        "preview",
        "--threads",
        "1",
    ]));
    let mut active = Kill(
        w.cmd(&["queue", "run", "queue.json"])
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let deadline = Instant::now() + Duration::from_secs(15);
    let (saved, staged_first) = loop {
        assert!(
            Instant::now() < deadline,
            "render never saved its first frame"
        );
        assert!(
            active.0.try_wait().unwrap().is_none(),
            "render exited before it could be interrupted"
        );
        if let Some(q) = w.try_read("queue.json") {
            let attempt = &q["jobs"][0]["attempts"][0];
            if let (Some(queue), Some(stage)) = (q["key"].as_str(), attempt["stage"].as_str()) {
                let file = w.0.join(format!(
                    ".tramavelo-queue-{queue}-1-{stage}/frames/frame-000000.png"
                ));
                if file.is_file() {
                    break (fs::read(&file).unwrap(), file);
                }
            }
        }
        thread::sleep(Duration::from_millis(3));
    };
    bad(
        w.run(&["queue", "cancel", "queue.json", "--job", "1"]),
        "already running",
    );
    active.0.kill().unwrap();
    active.0.wait().unwrap();
    assert!(!w.0.join("orbit-out").exists());
    let interrupted = w.report();
    assert_eq!(interrupted["jobs"][0]["state"], "interrupted");
    assert_eq!(interrupted["jobs"][0]["elapsed_ms"], Value::Null);
    let retry = [
        "queue",
        "retry",
        "queue.json",
        "--job",
        "1",
        "--verified-resume",
    ];
    // A wrong but structurally readable frame must fail verification, not be silently reused.
    tramavelo::render::save(&staged_first, 256, 144, &[0, 0, 0].repeat(256 * 144)).unwrap();
    ok(w.run(&retry));
    bad(
        w.run(&["queue", "run", "queue.json"]),
        "receipt or PNG hash does not match",
    );
    assert!(!w.0.join("orbit-out").exists());
    fs::write(staged_first, &saved).unwrap();
    ok(w.run(&retry));
    let output = ok(w.run(&["queue", "run", "queue.json", "--report", "resume.json"]));
    let text = String::from_utf8(output.stdout).unwrap();
    let reused = text
        .lines()
        .find_map(|line| line.rsplit_once(" reused="))
        .and_then(|(_, n)| n.parse::<usize>().ok())
        .unwrap();
    assert!(reused > 0);
    let resumed = w.read("resume.json");
    assert_eq!(resumed["jobs"][0]["state"], "completed");
    assert_eq!(resumed["jobs"][0]["attempts"][0]["state"], "interrupted");
    assert_eq!(resumed["jobs"][0]["attempts"][1]["state"], "failed");
    assert_eq!(
        resumed["jobs"][0]["attempts"][2]["used_verified_glb_resume"],
        true
    );
    assert_eq!(
        resumed["jobs"][0]["attempts"][0]["staging_dir"],
        resumed["jobs"][0]["attempts"][2]["staging_dir"]
    );
    assert_eq!(
        fs::read(w.0.join("orbit-out/frames/frame-000000.png")).unwrap(),
        saved
    );
    assert!(w.0.join("orbit-out/frames/frame-000048.png").is_file());
    assert!(w.0.join("orbit-out/frames/render-manifest.json").is_file());
    assert_eq!(w.read("orbit-out/queue-receipt.json")["job"], 1);
}

#[cfg(feature = "native-media")]
#[test]
fn queue_can_commit_verified_native_video_without_external_executables() {
    let w = Work::new();
    tramavelo::render::save(
        &w.0.join("still.png"),
        32,
        32,
        &[55, 125, 195].repeat(32 * 32),
    )
    .unwrap();
    w.json("timeline.json",&json!({"schema":1,"width":32,"height":32,"fps":12,"sources":{"still":{"kind":"still","path":"still.png"}},"clips":[{"source":"still","count":5}]}));
    ok(w.run(&["queue", "init", "queue.json"]));
    ok(w.run(&[
        "queue",
        "add",
        "queue.json",
        "--kind",
        "mp4",
        "--project",
        "timeline.json",
        "--output",
        "mp4-out",
        "--media",
        "native",
    ]));
    ok(w.run(&["queue", "run", "queue.json"]));
    let bytes = fs::read(w.0.join("mp4-out/render.mp4")).unwrap();
    assert_eq!(&bytes[4..8], b"ftyp");
    assert_eq!(
        w.read("mp4-out/queue-receipt.json")["artifact"],
        "render.mp4"
    );
}

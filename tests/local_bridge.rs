#![cfg(feature = "local-bridge")]
use serde_json::{json, Value};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, ChildStdout, Command, Stdio},
};
#[cfg(feature = "native-media")]
use std::{thread, time::Duration};

const BIN: &str = env!("CARGO_BIN_EXE_tramavelo");
struct Client {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
    id: u64,
}
impl Client {
    fn start(project: &Path, output: &Path) -> Self {
        Self::start_with_temp(project, output, None)
    }
    fn start_with_temp(project: &Path, output: &Path, work: Option<&Path>) -> Self {
        let mut command = Command::new(BIN);
        if let Some(work) = work {
            command
                .env("TMPDIR", work)
                .env("TEMP", work)
                .env("TMP", work);
        }
        let mut child = command
            .arg("mcp")
            .arg("--authorize-local")
            .arg("--project")
            .arg(project)
            .arg("--output")
            .arg(output)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take();
        let output = BufReader::new(child.stdout.take().unwrap());
        Self {
            child,
            input,
            output,
            id: 0,
        }
    }
    fn send(&mut self, request: Value) {
        let input = self.input.as_mut().unwrap();
        writeln!(input, "{request}").unwrap();
        input.flush().unwrap();
    }
    fn req(&mut self, method: &str, params: Value) -> Value {
        self.id += 1;
        self.send(json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params}));
        let mut line = String::new();
        assert_ne!(self.output.read_line(&mut line).unwrap(), 0);
        let response: Value =
            serde_json::from_str(&line).unwrap_or_else(|_| panic!("non-protocol stdout: {line}"));
        assert_eq!(response["id"], self.id);
        response
    }
    fn initialize(&mut self) {
        assert_eq!(self.req("tools/list", json!({}))["error"]["code"], -32601);
        let result = &self.req("initialize",json!({"protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"test","version":"1"}}))["result"];
        assert_eq!(result["protocolVersion"], "2025-11-25");
        assert!(result["capabilities"]["tools"].is_object());
        self.send(json!({"jsonrpc":"2.0","method":"notifications/initialized"}));
    }
    fn tool(&mut self, name: &str, arguments: Value) -> Value {
        let response = self.req("tools/call", json!({"name":name,"arguments":arguments}));
        assert!(response["result"].is_object(), "{response}");
        assert!(response["result"]["structuredContent"].is_object());
        response["result"]["structuredContent"].clone()
    }
    fn finish(mut self) {
        drop(self.input.take());
        assert!(self.child.wait().unwrap().success());
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Fixture {
    _root: tempfile::TempDir,
    input: PathBuf,
    output: PathBuf,
}
impl Fixture {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let input = root.path().join("approved input");
        let output = root.path().join("approved output");
        fs::create_dir(&input).unwrap();
        fs::create_dir(&output).unwrap();
        imgdec::RgbImage::from_pixel(64, 48, imgdec::Rgb([20, 150, 220]))
            .save(input.join("blue.png"))
            .unwrap();
        imgdec::RgbImage::from_pixel(64, 48, imgdec::Rgb([255, 140, 40]))
            .save(input.join("orange.png"))
            .unwrap();
        let mut audio = hound::WavWriter::create(
            input.join("tone.wav"),
            hound::WavSpec {
                channels: 1,
                sample_rate: 48000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for i in 0..48000 {
            audio
                .write_sample(
                    (2500.0 * (std::f64::consts::TAU * 440.0 * i as f64 / 48000.0).sin()) as i16,
                )
                .unwrap();
        }
        audio.finalize().unwrap();
        fs::write(input.join("motion.json"),json!({"schema":1,"width":64,"height":48,"fps":12,"frames":12,
            "background":[0,0,0,255],"layers":[{"content":{"kind":"shape","shape":{"kind":"rect","x":10,"y":10,"w":20,"h":20},"fill":{"kind":"solid","color":[255,140,40,255]}}}]}).to_string()).unwrap();
        let nested = input.join("nested");
        fs::create_dir(&nested).unwrap();
        fs::copy(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/motion/NotoSansDisplay-Bold.ttf"),
            nested.join("type.ttf"),
        )
        .unwrap();
        fs::write(nested.join("motion.json"), json!({"schema":1,"width":64,"height":48,"fps":12,"frames":12,
            "background":[0,0,0,255],"fonts":{"local":"type.ttf"},"layers":[{"content":{
            "kind":"text","text":"Local data","style":{"font":"local","size":12,"color":[255,255,255,255]}}}]}).to_string()).unwrap();
        let build = Command::new(BIN)
            .args(["scene", "build"])
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/cinematic/stage.json"))
            .arg("--output")
            .arg(input.join("scene.glb"))
            .output()
            .unwrap();
        assert!(
            build.status.success(),
            "{}",
            String::from_utf8_lossy(&build.stderr)
        );
        let f = Self {
            _root: root,
            input,
            output,
        };
        f.project(6);
        f
    }
    fn project(&self, n: usize) {
        fs::write(self.input.join("project.json"),json!({"schema":1,"width":64,"height":48,"fps":12,
            "sources":{"a":{"kind":"still","path":"blue.png"},"b":{"kind":"still","path":"orange.png"}},
            "clips":[{"source":"a","count":n},{"source":"b","count":n}]}).to_string()).unwrap();
    }
    fn connect(&self) -> Client {
        let mut client = Client::start(&self.input.join("project.json"), &self.output);
        client.initialize();
        client
    }
}
#[cfg(feature = "native-media")]
fn wait(c: &mut Client, job: u64) -> Value {
    for _ in 0..200 {
        let status = c.tool("render_status", json!({"job":job}));
        if matches!(
            status["state"].as_str(),
            Some("verified" | "cancelled" | "failed")
        ) {
            return status;
        }
        thread::sleep(Duration::from_millis(20));
    }
    panic!("render did not finish in time");
}

#[test]
#[cfg(feature = "native-media")]
fn offline_client_edits_and_exports_without_changing_source_or_replacing_output() {
    let f = Fixture::new();
    let original = fs::read(f.input.join("project.json")).unwrap();
    let mut c = f.connect();
    let entries = c.req("tools/list", json!({}));
    assert_eq!(entries["result"]["tools"].as_array().unwrap().len(), 7);
    assert_eq!(
        c.tool("project_inspect", json!({}))["project"]["frames"],
        12
    );
    assert_eq!(
        c.tool(
            "scene_validate",
            json!({"kind":"motion2d","file":"motion.json"})
        )["valid"],
        true
    );
    assert_eq!(
        c.tool(
            "scene_validate",
            json!({"kind":"motion2d","file":"nested/motion.json"})
        )["valid"],
        true
    );
    assert_eq!(
        c.tool("scene_validate", json!({"kind":"glb","file":"scene.glb"}))["valid"],
        true
    );
    assert_eq!(
        c.tool(
            "timeline_edit",
            json!({"operation":"split","clip":0,"at":2})
        )["revision"],
        2
    );
    assert_eq!(
        c.tool("timeline_edit", json!({"operation":"move","clip":1,"to":2}))["revision"],
        3
    );
    assert_eq!(
        c.tool(
            "timeline_edit",
            json!({"operation":"audio","file":"tone.wav"})
        )["project"]["has_audio"],
        true
    );
    assert_eq!(
        c.tool(
            "timeline_edit",
            json!({"operation":"trim","clip":9,"start":0,"count":2})
        )["error"]["code"],
        "invalid_project"
    );
    assert_eq!(c.tool("project_inspect", json!({}))["revision"], 4);
    let start = c.tool("render_start", json!({}));
    let job = start["job"].as_u64().unwrap();
    assert_eq!(wait(&mut c, job)["state"], "verified");
    let exported = c.tool("export_mp4", json!({"job":job,"name":"local review.mp4"}));
    assert_eq!(exported["verified"], true);
    assert_eq!(exported["duration_seconds"], 1.0);
    let path = f.output.join("local review.mp4");
    let good = fs::read(&path).unwrap();
    assert!(good.windows(4).any(|v| v == b"ftyp"));
    assert_eq!(
        c.tool("export_mp4", json!({"job":job,"name":"local review.mp4"}))["error"]["code"],
        "output_exists"
    );
    assert_eq!(
        c.tool("export_mp4", json!({"job":job,"name":"../denied.mp4"}))["error"]["code"],
        "scope_denied"
    );
    let problem = f.input.join("broken.wav");
    fs::write(problem, b"not PCM").unwrap();
    assert_eq!(
        c.tool(
            "timeline_edit",
            json!({"operation":"audio","file":"broken.wav"})
        )["error"]["code"],
        "invalid_project"
    );
    assert_eq!(fs::read(path).unwrap(), good);
    assert_eq!(fs::read(f.input.join("project.json")).unwrap(), original);
    c.finish();
}

#[test]
#[cfg(feature = "native-media")]
fn cancellation_keeps_the_previous_output_and_the_process_can_be_revoked() {
    let f = Fixture::new();
    f.project(700);
    let prior = f.output.join("prior.mp4");
    fs::write(&prior, b"preserve existing output").unwrap();
    let mut c = f.connect();
    let job = c.tool("render_start", json!({}))["job"].as_u64().unwrap();
    assert!(matches!(
        c.tool("render_cancel", json!({"job":job}))["state"].as_str(),
        Some("cancelling" | "cancelled")
    ));
    assert_eq!(wait(&mut c, job)["state"], "cancelled");
    assert_eq!(
        c.tool("export_mp4", json!({"job":job,"name":"prior.mp4"}))["error"]["code"],
        "not_verified"
    );
    assert_eq!(fs::read(&prior).unwrap(), b"preserve existing output");
    c.finish();
}

#[test]
fn rejects_unscoped_files_and_never_offers_shell_or_writable_input() {
    let f = Fixture::new();
    let run = Command::new(BIN)
        .args(["mcp", "--project"])
        .arg(f.input.join("project.json"))
        .arg("--output")
        .arg(&f.output)
        .output()
        .unwrap();
    assert!(!run.status.success() && run.stdout.is_empty());
    let nested_output = f.input.join("nested");
    let run = Command::new(BIN)
        .args(["mcp", "--authorize-local", "--project"])
        .arg(f.input.join("project.json"))
        .arg("--output")
        .arg(&nested_output)
        .output()
        .unwrap();
    assert!(!run.status.success() && run.stdout.is_empty());
    let mut c = f.connect();
    assert_eq!(
        c.tool("timeline_edit", json!({"operation":"audio"}))["error"]["code"],
        "invalid_arguments"
    );
    fs::hard_link(f.input.join("tone.wav"), f.input.join("alias.wav")).unwrap();
    assert_eq!(
        c.tool(
            "timeline_edit",
            json!({"operation":"audio","file":"alias.wav"})
        )["error"]["code"],
        "scope_denied"
    );
    for p in [
        "../outside.wav",
        "/outside.wav",
        "C:/outside.wav",
        "sub\\audio.wav",
        "NUL.wav",
    ] {
        assert_eq!(
            c.tool("timeline_edit", json!({"operation":"audio","file":p}))["error"]["code"],
            "scope_denied"
        );
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(f.input.join("tone.wav"), f.input.join("link.wav")).unwrap();
        assert_eq!(
            c.tool(
                "timeline_edit",
                json!({"operation":"audio","file":"link.wav"})
            )["error"]["code"],
            "scope_denied"
        );
        std::os::unix::fs::symlink(&f.output, f.input.join("external-directory")).unwrap();
        assert_eq!(
            c.tool(
                "timeline_edit",
                json!({"operation":"audio","file":"external-directory/anything.wav"})
            )["error"]["code"],
            "scope_denied"
        );
    }
    assert_eq!(c.tool("shell", json!({}))["error"]["code"], "unknown_tool");
    assert_eq!(
        c.tool("project_inspect", json!({"path":"anything"}))["error"]["code"],
        "invalid_arguments"
    );
    c.finish();
}

#[cfg(unix)]
#[test]
#[cfg(feature = "native-media")]
fn a_replaced_output_folder_requires_new_approval() {
    let f = Fixture::new();
    let mut c = f.connect();
    let job = c.tool("render_start", json!({}))["job"].as_u64().unwrap();
    assert_eq!(wait(&mut c, job)["state"], "verified");
    let moved = f.output.with_file_name("moved output");
    fs::rename(&f.output, &moved).unwrap();
    fs::create_dir(&f.output).unwrap();
    assert_eq!(
        c.tool("export_mp4", json!({"job":job,"name":"do not create.mp4"}))["error"]["code"],
        "scope_denied"
    );
    assert_eq!(fs::read_dir(&moved).unwrap().count(), 0);
    assert_eq!(fs::read_dir(&f.output).unwrap().count(), 0);
    c.finish();
}

#[cfg(unix)]
#[test]
#[cfg(feature = "native-media")]
fn compiler_and_assets_use_the_same_canonical_private_root() {
    let f = Fixture::new();
    let temp = f.output.with_file_name("private tmp");
    let alias = f.output.with_file_name("tmp alias");
    fs::create_dir(&temp).unwrap();
    std::os::unix::fs::symlink(&temp, &alias).unwrap();
    let mut c = Client::start_with_temp(&f.input.join("project.json"), &f.output, Some(&alias));
    c.initialize();
    assert_eq!(
        c.tool("project_inspect", json!({}))["project"]["frames"],
        12
    );
    let job = c.tool("render_start", json!({}))["job"].as_u64().unwrap();
    assert_eq!(wait(&mut c, job)["state"], "verified");
    assert_eq!(
        c.tool("export_mp4", json!({"job":job,"name":"canonical.mp4"}))["verified"],
        true
    );
    c.finish();
    assert_eq!(fs::read_dir(&temp).unwrap().count(), 0);
}

#[test]
#[cfg(not(feature = "native-media"))]
fn codec_free_bridge_keeps_local_edits_but_never_offers_mp4_tools() {
    let fixture = Fixture::new();
    let original = fs::read(fixture.input.join("project.json")).unwrap();
    let mut client = fixture.connect();
    let catalog = client.req("tools/list", json!({}));
    let names: Vec<_> = catalog["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|tool| tool["name"].as_str())
        .collect();
    assert_eq!(
        names,
        ["project_inspect", "scene_validate", "timeline_edit"]
    );
    let project = client.tool("project_inspect", json!({}));
    assert_eq!(project["project"]["frames"], 12);
    let edit = client.tool("timeline_edit", json!({"operation":"move","clip":0,"to":1}));
    assert_eq!(edit["revision"], 2);
    let with_audio = client.tool(
        "timeline_edit",
        json!({"operation":"audio","file":"tone.wav"}),
    );
    assert_eq!(with_audio["revision"], 3);
    assert_eq!(with_audio["project"]["has_audio"], true);
    for name in [
        "render_start",
        "render_status",
        "render_cancel",
        "export_mp4",
    ] {
        assert_eq!(
            client.tool(name, json!({}))["error"]["code"],
            "unknown_tool"
        );
    }
    assert_eq!(
        fs::read(fixture.input.join("project.json")).unwrap(),
        original
    );
    assert!(fs::read_dir(fixture.output).unwrap().next().is_none());
}

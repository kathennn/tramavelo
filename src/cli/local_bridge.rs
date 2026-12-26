//! Opt-in, offline MCP adapter for a single owner-selected project and output directory.
mod scope;
use super::{
    timeline::bridge_ops::{Change, SessionProject},
    Opt, R,
};
use scope::Scope;
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    fmt,
    io::{self, BufRead, Write},
    path::Path,
};
#[cfg(feature = "native-media")]
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
};

const PROTOCOL: &str = "2025-11-25";
const API: &str = "1.0.0";
const LIMIT: usize = 64 * 1024;
type Result<T> = std::result::Result<T, Fault>;

#[derive(Debug)]
struct Fault {
    code: &'static str,
    message: &'static str,
}
impl Fault {
    fn new(code: &'static str, message: &'static str) -> Self {
        Self { code, message }
    }
    fn scope() -> Self {
        Self::new(
            "scope_denied",
            "The path is outside the approved scope, not a regular local file, or uses a link.",
        )
    }
    fn io() -> Self {
        Self::new("io_error", "A local file operation did not complete.")
    }
    fn budget() -> Self {
        Self::new(
            "budget_exceeded",
            "The session exceeded a local input or rendering limit.",
        )
    }
    #[cfg(feature = "native-media")]
    fn exists() -> Self {
        Self::new(
            "output_exists",
            "An existing file will not be overwritten. Choose a new output name.",
        )
    }
    fn invalid() -> Self {
        Self::new(
            "invalid_project",
            "The local project, media or requested edit is invalid.",
        )
    }
    fn arguments() -> Self {
        Self::new(
            "invalid_arguments",
            "The tool arguments do not match the declared schema.",
        )
    }
}
impl fmt::Display for Fault {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}
impl std::error::Error for Fault {}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct NoArgs {}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SceneArg {
    kind: SceneKind,
    file: String,
}
#[derive(Deserialize)]
#[serde(rename_all = "snake_case")]
enum SceneKind {
    Motion2d,
    Glb,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg(feature = "native-media")]
struct JobArg {
    job: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
#[cfg(feature = "native-media")]
struct ExportArg {
    job: u64,
    name: String,
}
#[derive(Deserialize)]
struct Call {
    name: String,
    #[serde(default = "empty")]
    arguments: Value,
}
fn empty() -> Value {
    json!({})
}
fn arg<T: serde::de::DeserializeOwned>(v: Value) -> Result<T> {
    serde_json::from_value(v).map_err(|_| Fault::arguments())
}

#[cfg(feature = "native-media")]
struct Work {
    id: u64,
    total: usize,
    done: Arc<AtomicUsize>,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<Option<f64>>>,
    output: PathBuf,
    status: &'static str,
    duration: Option<f64>,
}
#[cfg(feature = "native-media")]
impl Work {
    fn poll(&mut self) {
        if self
            .thread
            .as_ref()
            .is_some_and(|thread| thread.is_finished())
        {
            self.duration = self
                .thread
                .take()
                .and_then(|thread| thread.join().ok().flatten());
            self.status = if self.stop.load(Ordering::Acquire) {
                "cancelled"
            } else if self.duration.is_some() {
                "verified"
            } else {
                "failed"
            };
            if self.status != "verified" {
                let _ = fs::remove_file(&self.output);
            }
        }
    }
    fn info(&mut self) -> Value {
        self.poll();
        json!({"job":self.id,"state":self.status,"frames_done":self.done.load(Ordering::Acquire),
            "frames_total":self.total,"verified":self.status=="verified","duration_seconds":self.duration,
            "error":if self.status=="failed" {Some(json!({"code":"render_failed","message":"The local render or MP4 verification did not complete."}))} else {None}})
    }
}
#[cfg(feature = "native-media")]
impl Drop for Work {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        let _ = fs::remove_file(&self.output);
    }
}
struct Session {
    #[cfg(feature = "native-media")]
    work: Option<Work>, // Drop and join the worker before removing the private directory.
    scope: Scope,
    project: SessionProject,
    summary: Value,
    #[cfg(feature = "native-media")]
    next: u64,
    revision: u64,
}
impl Session {
    fn open(project: &Path, output: &Path) -> Result<Self> {
        let (mut scope, bytes) = Scope::new(project, output)?;
        let project = SessionProject::parse(&bytes).map_err(|_| Fault::invalid())?;
        let summary = stage(&mut scope, &project).map_err(|error| match error.code {
            "scope_denied" => Fault::new(
                "project_asset_denied",
                "A declared project asset could not be opened within the approved scope.",
            ),
            "io_error" => Fault::new(
                "project_snapshot_failed",
                "A declared project asset could not be copied to the private working directory.",
            ),
            _ => error,
        })?;
        Ok(Self {
            #[cfg(feature = "native-media")]
            work: None,
            scope,
            project,
            summary,
            #[cfg(feature = "native-media")]
            next: 1,
            revision: 1,
        })
    }
    fn busy(&mut self) -> Result<()> {
        #[cfg(feature = "native-media")]
        if let Some(work) = &mut self.work {
            work.poll();
            if work.thread.is_some() {
                return Err(Fault::new(
                    "render_busy",
                    "Wait for or cancel the active render first.",
                ));
            }
        }
        Ok(())
    }
    #[cfg(feature = "native-media")]
    fn find(&mut self, id: u64) -> Result<&mut Work> {
        self.work
            .as_mut()
            .filter(|work| work.id == id)
            .ok_or_else(|| {
                Fault::new(
                    "unknown_job",
                    "This render job is not available in this session.",
                )
            })
    }
    fn operate(&mut self, call: Call) -> Result<Value> {
        match call.name.as_str() {
            "project_inspect" => {
                let _: NoArgs = arg(call.arguments)?;
                Ok(json!({"api":API,"revision":self.revision,"project":self.summary}))
            }
            "scene_validate" => {
                let SceneArg { kind, file } = arg(call.arguments)?;
                self.busy()?;
                let expected = match kind {
                    SceneKind::Motion2d => "json",
                    SceneKind::Glb => "glb",
                };
                if Path::new(&file).extension().and_then(|s| s.to_str()) != Some(expected) {
                    return Err(Fault::arguments());
                }
                let source = self.scope.file(&file)?;
                // Stage only dependencies named by the typed motion manifest, relative to the
                // selected scene. GLB validation accepts internal buffers only.
                let details = match kind {
                    SceneKind::Motion2d => {
                        let files = tramavelo::motion::local_scene_files(&source)
                            .map_err(|_| Fault::invalid())?;
                        let prefix = file.rsplit_once('/').map(|(dir, _)| dir);
                        for rel in files {
                            scope::relative(&rel)?;
                            self.scope.file(&match prefix {
                                Some(dir) => format!("{dir}/{rel}"),
                                None => rel,
                            })?;
                        }
                        let p = tramavelo::motion::Project::open(&source)
                            .map_err(|_| Fault::invalid())?;
                        p.check_samples().map_err(|_| Fault::invalid())?;
                        let i = p.info();
                        json!({"width":i.width,"height":i.height,"fps":i.fps,"frames":i.frames})
                    }
                    SceneKind::Glb => {
                        tramavelo::Asset::read(&source).map_err(|_| Fault::invalid())?;
                        json!({"self_contained":true})
                    }
                };
                Ok(json!({"valid":true,"details":details}))
            }
            "timeline_edit" => {
                let change: Change = arg(call.arguments)?;
                self.busy()?;
                let next = self.project.apply(change).map_err(|_| Fault::invalid())?;
                let summary = stage(&mut self.scope, &next)?;
                self.project = next;
                self.summary = summary;
                self.revision += 1;
                Ok(json!({"revision":self.revision,"project":self.summary}))
            }
            #[cfg(feature = "native-media")]
            "render_start" => {
                let _: NoArgs = arg(call.arguments)?;
                self.busy()?;
                let bytes = self.project.snapshot().map_err(|_| Fault::invalid())?;
                let root = self.scope.root.clone();
                let id = self.next;
                self.next += 1;
                let output = self.scope.work().join(format!("render-{id}.mp4"));
                let total = self.summary["frames"].as_u64().ok_or_else(Fault::invalid)? as usize;
                let done = Arc::new(AtomicUsize::new(0));
                let stop = Arc::new(AtomicBool::new(false));
                let (job_out, job_stop, job_done) = (output.clone(), stop.clone(), done.clone());
                let thread = thread::Builder::new()
                    .name("tramavelo-local-render".into())
                    .spawn(move || {
                        let work = SessionProject::parse(&bytes).ok()?;
                        work.encode(&root, &job_out, &job_stop, &job_done).ok()
                    })
                    .map_err(|_| Fault::io())?;
                self.work = Some(Work {
                    id,
                    total,
                    done,
                    stop,
                    thread: Some(thread),
                    output,
                    status: "running",
                    duration: None,
                });
                Ok(
                    json!({"job":id,"state":"running","frames_total":total,"revision":self.revision}),
                )
            }
            #[cfg(feature = "native-media")]
            "render_status" => {
                let JobArg { job } = arg(call.arguments)?;
                Ok(self.find(job)?.info())
            }
            #[cfg(feature = "native-media")]
            "render_cancel" => {
                let JobArg { job } = arg(call.arguments)?;
                let work = self.find(job)?;
                work.poll();
                if work.thread.is_some() {
                    work.stop.store(true, Ordering::Release);
                    work.status = "cancelling";
                }
                Ok(work.info())
            }
            #[cfg(feature = "native-media")]
            "export_mp4" => {
                let ExportArg { job, name } = arg(call.arguments)?;
                let work = self.find(job)?;
                work.poll();
                if work.status != "verified" {
                    return Err(Fault::new(
                        "not_verified",
                        "Only a completed, verified render can be exported.",
                    ));
                }
                let path = work.output.clone();
                let seconds = work.duration;
                let path = self.scope.publish(&path, &name, "mp4")?;
                Ok(json!({"job":job,"path":path,"duration_seconds":seconds,"verified":true}))
            }
            _ => Err(Fault::new(
                "unknown_tool",
                "This tool is unavailable in the local bridge.",
            )),
        }
    }
}
fn stage(scope: &mut Scope, project: &SessionProject) -> Result<Value> {
    for path in project.assets().map_err(|_| Fault::invalid())? {
        scope.file(&path)?;
    }
    project.summary(&scope.root).map_err(|_| Fault::invalid())
}

fn schema(properties: Value, required: &[&str]) -> Value {
    json!({"type":"object","properties":properties,"required":required,"additionalProperties":false})
}
fn tools() -> Vec<Value> {
    let string = json!({"type":"string","minLength":1,"maxLength":384});
    let number = json!({"type":"integer","minimum":0,"maximum":1_000_000});
    #[cfg(feature = "native-media")]
    let job = schema(json!({"job":{"type":"integer","minimum":1}}), &["job"]);
    let tool = |name: &str, description: &str, input: Value, read_only: bool| {
        json!({"name":name,"description":description,"inputSchema":input,
            "annotations":{"readOnlyHint":read_only,"destructiveHint":false,"openWorldHint":false}})
    };
    vec![
        tool("project_inspect", "Inspect the approved session timeline without returning project prose or source paths.", schema(empty(), &[]), true),
        tool("scene_validate", "Validate a self-contained 2D motion JSON or a binary GLB in the approved project directory.",
            schema(json!({"file":string,"kind":{"enum":["motion2d","glb"]}}), &["file","kind"]), true),
        tool("timeline_edit", "Edit the in-memory timeline; the source project file is never overwritten.", json!({"type":"object","oneOf":[
            schema(json!({"operation":{"const":"split"},"clip":number,"at":number}), &["operation","clip","at"]),
            schema(json!({"operation":{"const":"move"},"clip":number,"to":number}), &["operation","clip","to"]),
            schema(json!({"operation":{"const":"trim"},"clip":number,"start":number,"count":number}), &["operation","clip","start","count"]),
            schema(json!({"operation":{"const":"audio"},"file":string}), &["operation","file"]),
            schema(json!({"operation":{"const":"clear_audio"}}), &["operation"])
        ]}), false),
        #[cfg(feature = "native-media")]
        tool("render_start", "Start a local timeline render and verified MP4 encode.", schema(empty(), &[]), false),
        #[cfg(feature = "native-media")]
        tool("render_status", "Read local progress and verification state.", job.clone(), true),
        #[cfg(feature = "native-media")]
        tool("render_cancel", "Cancel or report the current render state.", job, false),
        #[cfg(feature = "native-media")]
        tool("export_mp4", "Save the verified MP4 under a new filename in the approved output directory.",
            schema(json!({"job":{"type":"integer","minimum":1},"name":string}), &["job","name"]), false),
    ]
}
fn result(id: Value, body: Value) -> Value {
    json!({"jsonrpc":"2.0","id":id,"result":body})
}
fn error(id: Value, code: i32, message: &str) -> Value {
    json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":message}})
}
fn tool_result(response: Result<Value>) -> Value {
    let (body, is_error) = match response {
        Ok(v) => (v, false),
        Err(e) => (json!({"error":{"code":e.code,"message":e.message}}), true),
    };
    json!({"content":[{"type":"text","text":body.to_string()}],"structuredContent":body,"isError":is_error})
}

fn next_line(input: &mut impl BufRead, out: &mut Vec<u8>) -> io::Result<usize> {
    out.clear();
    let n = io::Read::take(input, (LIMIT + 1) as u64).read_until(b'\n', out)?;
    if n > LIMIT {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "oversized bridge message",
        ));
    }
    Ok(n)
}
fn dispatch(request: Value, session: &mut Session, ready: &mut u8) -> Option<Value> {
    let id = request.get("id").cloned().unwrap_or(Value::Null);
    let invalid = request["jsonrpc"] != "2.0"
        || request["method"].as_str().is_none()
        || !(id.is_null() || id.as_i64().is_some() || id.as_str().is_some_and(|s| s.len() <= 128));
    if invalid {
        return Some(error(Value::Null, -32600, "Invalid Request"));
    }
    let method = request["method"].as_str()?;
    if id.is_null() {
        if *ready == 1 && method == "notifications/initialized" {
            *ready = 2;
        }
        return None;
    }
    if method == "ping" {
        return Some(result(id, empty()));
    }
    if *ready == 0 && method == "initialize" {
        if request["params"]["protocolVersion"].as_str().is_none() {
            return Some(error(id, -32602, "Missing protocol version"));
        }
        *ready = 1;
        return Some(result(
            id,
            json!({"protocolVersion":PROTOCOL,"capabilities":{"tools":{}},
            "serverInfo":{"name":"tramavelo","version":API}}),
        ));
    }
    if *ready < 2 {
        return Some(error(
            id,
            -32601,
            "Method unavailable before MCP initialization",
        ));
    }
    Some(match method {
        "tools/list" => result(id, json!({"tools":tools()})),
        "tools/call" => match arg::<Call>(request["params"].clone()) {
            Ok(call) => result(id, tool_result(session.operate(call))),
            Err(_) => error(id, -32602, "Invalid tool call"),
        },
        _ => error(id, -32601, "Method not found"),
    })
}

pub(super) fn run(args: &[String]) -> R<()> {
    if matches!(args, [help] if help == "--help" || help == "help") {
        println!("tramavelo mcp --project ABSOLUTE_PROJECT.json --output ABSOLUTE_OUTPUT_DIRECTORY --authorize-local");
        return Ok(());
    }
    let opt = Opt::parse(args, &["project", "output"], &["authorize-local"])?;
    if !opt.has("authorize-local") {
        return Err(
            "the local MCP bridge is disabled unless explicitly authorized at launch".into(),
        );
    }
    let (project, output) = (
        opt.get("project").ok_or("select one local project JSON")?,
        opt.get("output")
            .ok_or("select one existing output directory")?,
    );
    std::panic::set_hook(Box::new(|_| {
        eprintln!("Tramavelo local bridge worker stopped unexpectedly.")
    }));
    let mut session = Session::open(project.as_ref(), output.as_ref())?;
    let mut ready = 0;
    let mut input = io::stdin().lock();
    let mut output = io::stdout().lock();
    let mut line = Vec::new();
    while next_line(&mut input, &mut line)? != 0 {
        let response = match serde_json::from_slice(&line) {
            Ok(value) => dispatch(value, &mut session, &mut ready),
            Err(_) => Some(error(Value::Null, -32700, "Parse error")),
        };
        if let Some(value) = response {
            serde_json::to_writer(&mut output, &value)?;
            output.write_all(b"\n")?;
            output.flush()?;
        }
    }
    Ok(())
}

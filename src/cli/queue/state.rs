use super::{ensure, json_write, Opt, R};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs::{self, File, OpenOptions},
    io::Read,
    path::{Component, Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

pub(super) const MAX_BYTES: u64 = 8 << 20;
pub(super) const MAX_JOBS: usize = 256;
const MAX_ATTEMPTS: usize = 24;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Queue {
    pub schema: u32,
    pub key: String,
    pub next_id: u32,
    pub jobs: Vec<Job>,
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Job {
    pub id: u32,
    pub project: PathBuf,
    pub output: PathBuf,
    pub settings: Settings,
    pub state: State,
    pub attempts: Vec<Attempt>,
    pub resume_stage: Option<String>,
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(super) enum State {
    Queued,
    Running,
    Completed,
    Failed,
    Interrupted,
    Canceled,
}
impl State {
    pub fn name(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
            Self::Canceled => "canceled",
        }
    }
}
#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Attempt {
    pub token: String,
    pub stage: String,
    pub state: State,
    pub started_ms: u64,
    pub finished_ms: Option<u64>,
    pub elapsed_ms: Option<u64>,
    pub error: Option<String>,
    pub resumed_verified_frames: bool,
}
#[derive(Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub(super) enum Settings {
    Motion {
        frames: Option<String>,
        threads: u8,
    },
    Timeline {
        media: Media,
    },
    Mp4 {
        media: Media,
    },
    Glb {
        frames: String,
        threads: u8,
        size: String,
        fps: u16,
        camera: Option<String>,
        clip: Option<String>,
        quality: Quality,
    },
}
#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum Media {
    Ffmpeg,
    Native,
}
impl Media {
    fn parse(s: &str) -> R<Self> {
        let m = match s {
            "ffmpeg" => Self::Ffmpeg,
            "native" => Self::Native,
            _ => return Err("queue media must be ffmpeg or native".into()),
        };
        if matches!(m, Self::Native) && !cfg!(feature = "native-media") {
            return Err("queue --media native requires --features native-media".into());
        }
        Ok(m)
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Ffmpeg => "ffmpeg",
            Self::Native => "native",
        }
    }
}
#[derive(Deserialize, Serialize, Clone, Copy)]
#[serde(rename_all = "snake_case")]
pub(super) enum Quality {
    Preview,
    Balanced,
    Max,
}
impl Quality {
    fn parse(s: &str) -> R<Self> {
        match s {
            "preview" => Ok(Self::Preview),
            "balanced" => Ok(Self::Balanced),
            "max" => Ok(Self::Max),
            _ => Err("queue quality must be preview, balanced or max".into()),
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Preview => "preview",
            Self::Balanced => "balanced",
            Self::Max => "max",
        }
    }
}

impl Settings {
    pub fn from_opts(o: &Opt<'_>) -> R<Self> {
        let kind = o
            .get("kind")
            .ok_or("queue add requires --kind motion|timeline|mp4|glb")?;
        let project_settings = match kind {
            "motion" => &["frames", "threads"][..],
            "timeline" | "mp4" => &["media"][..],
            "glb" => &[
                "frames", "threads", "size", "fps", "camera", "clip", "quality",
            ][..],
            _ => return Err("queue kind must be motion, timeline, mp4 or glb".into()),
        };
        for &k in o.flags.keys() {
            ensure(
                matches!(k, "kind" | "project" | "output") || project_settings.contains(&k),
                format!("queue --{k} is not supported for {kind} jobs"),
            )?;
        }
        let s = match kind {
            "motion" => Self::Motion {
                frames: o.get("frames").map(str::to_owned),
                threads: o.val("threads", 1u8)?,
            },
            "timeline" => Self::Timeline {
                media: Media::parse(o.get("media").unwrap_or("ffmpeg"))?,
            },
            "mp4" => Self::Mp4 {
                media: Media::parse(o.get("media").unwrap_or("ffmpeg"))?,
            },
            "glb" => Self::Glb {
                frames: o.get("frames").unwrap_or("0..=0").to_owned(),
                threads: o.val("threads", 1u8)?,
                size: o.get("size").unwrap_or("720x1280").to_owned(),
                fps: o.val("fps", 24u16)?,
                camera: o.get("camera").map(str::to_owned),
                clip: o.get("clip").map(str::to_owned),
                quality: Quality::parse(o.get("quality").unwrap_or("max"))?,
            },
            _ => unreachable!(),
        };
        s.validate()?;
        Ok(s)
    }
    pub fn validate(&self) -> R<()> {
        let range = |s: &str| -> R<()> {
            let (a, b) = s
                .split_once("..=")
                .ok_or("queue frame range requires A..=B")?;
            let a = a.parse::<usize>()?;
            let b = b.parse::<usize>()?;
            ensure(
                b >= a && b - a < 10000 && b <= 999999,
                "invalid queue frame range (max 10000 frames)",
            )
        };
        match self {
            Self::Motion { frames, threads } => {
                ensure((1..=8).contains(threads), "motion threads must be 1..=8")?;
                if let Some(f) = frames {
                    range(f)?;
                }
            }
            Self::Glb {
                frames,
                threads,
                size,
                fps,
                camera,
                clip,
                ..
            } => {
                ensure(
                    (1..=64).contains(threads) && (1..=240).contains(fps),
                    "GLB queue threads must be 1..=64 and FPS 1..=240",
                )?;
                super::super::size(size)?;
                range(frames)?;
                for val in [camera, clip].iter().filter_map(|v| v.as_ref()) {
                    ensure(
                        !val.is_empty()
                            && val.len() <= 256
                            && !val.starts_with("--")
                            && !val.chars().any(char::is_control),
                        "invalid camera or clip name in queued GLB settings",
                    )?;
                }
            }
            Self::Timeline { .. } | Self::Mp4 { .. } => {}
        }
        Ok(())
    }
    pub fn artifact(&self) -> &'static str {
        if matches!(self, Self::Mp4 { .. }) {
            "render.mp4"
        } else {
            "frames"
        }
    }
    pub fn expected_extension(&self) -> &'static str {
        if matches!(self, Self::Glb { .. }) {
            "glb"
        } else {
            "json"
        }
    }
}

impl Queue {
    pub fn open(path: &Path) -> R<Self> {
        let data = read(path, MAX_BYTES)?;
        let q: Self = serde_json::from_slice(&data)?;
        ensure(
            q.schema == 1 && digits(&q.key) && q.jobs.len() <= MAX_JOBS && q.next_id > 0,
            "unsupported or oversized render queue",
        )?;
        let mut ids = BTreeSet::new();
        for j in &q.jobs {
            ensure(
                j.id > 0
                    && j.id < q.next_id
                    && ids.insert(j.id)
                    && j.attempts.len() <= MAX_ATTEMPTS
                    && absolute(&j.project)
                    && absolute(&j.output),
                "invalid stored queue job identity or path",
            )?;
            j.settings.validate()?;
            let mut tokens = BTreeSet::new();
            for a in &j.attempts {
                ensure(
                    digits(&a.token) && digits(&a.stage) && tokens.insert(&a.token),
                    "invalid queue attempt identity",
                )?;
            }
            ensure(
                j.resume_stage
                    .as_ref()
                    .is_none_or(|s| digits(s) && j.attempts.iter().any(|a| a.stage == *s))
                    && (j.state != State::Running
                        || j.attempts.last().is_some_and(|a| a.state == State::Running)),
                "invalid queued resume or running state",
            )?;
        }
        Ok(q)
    }
    pub fn save(&self, path: &Path, overwrite: bool) -> R<()> {
        json_write(path, self, overwrite, MAX_BYTES)
    }
    pub fn add(&mut self, o: &Opt<'_>) -> R<u32> {
        ensure(self.jobs.len() < MAX_JOBS, "queue holds at most 256 jobs")?;
        let settings = Settings::from_opts(o)?;
        let input = o
            .get("project")
            .ok_or("queue add requires --project FILE")?;
        let project = fs::canonicalize(input).map_err(|e| format!("queued input {input}: {e}"))?;
        ensure(
            project.is_file()
                && project.extension().and_then(|s| s.to_str())
                    == Some(settings.expected_extension()),
            "queue project must be a regular file with the extension appropriate to its job kind",
        )?;
        let output = anchor(Path::new(
            o.get("output")
                .ok_or("queue add requires --output NEW_DIRECTORY")?,
        ))?;
        ensure(
            !super::super::sequence::exists(&output)?,
            format!("queue output already exists: {}", output.display()),
        )?;
        for existing in self.jobs.iter().filter(|j| j.state != State::Canceled) {
            ensure(
                !existing.output.starts_with(&output) && !output.starts_with(&existing.output),
                format!(
                    "queue output collides with job {}: {}",
                    existing.id,
                    existing.output.display()
                ),
            )?;
        }
        let id = self.next_id;
        self.next_id = id.checked_add(1).ok_or("queue ID counter exhausted")?;
        self.jobs.push(Job {
            id,
            project,
            output,
            settings,
            state: State::Queued,
            attempts: Vec::new(),
            resume_stage: None,
        });
        Ok(id)
    }
    pub fn index(&self, id: u32) -> R<usize> {
        self.jobs
            .iter()
            .position(|j| j.id == id)
            .ok_or_else(|| format!("no render queue job {id}").into())
    }
}
impl Job {
    pub fn retry(&mut self, resume: bool) -> R<()> {
        ensure(
            matches!(
                self.state,
                State::Failed | State::Interrupted | State::Canceled
            ),
            "only failed, interrupted or canceled jobs can be retried",
        )?;
        ensure(
            self.attempts.len() < MAX_ATTEMPTS,
            "queue job already has 24 attempts; add a new job with a new output",
        )?;
        if resume {
            ensure(
                matches!(self.settings, Settings::Glb { .. }),
                "verified queue frame resume is available only for GLB jobs",
            )?;
            self.resume_stage = Some(
                self.attempts
                    .last()
                    .ok_or("no previous queue attempt to resume")?
                    .stage
                    .clone(),
            );
        } else {
            self.resume_stage = None;
        }
        ensure(
            !super::super::sequence::exists(&self.output)?,
            "retry destination already exists; preserve it and choose a new output for a new job",
        )?;
        self.state = State::Queued;
        Ok(())
    }
    pub fn begin(&mut self, token: String) -> R<()> {
        ensure(
            self.attempts.len() < MAX_ATTEMPTS,
            "queue job already has 24 attempts",
        )?;
        let stage = self.resume_stage.take().unwrap_or_else(|| token.clone());
        self.attempts.push(Attempt {
            resumed_verified_frames: stage != token,
            token,
            stage,
            state: State::Running,
            started_ms: epoch_ms(),
            finished_ms: None,
            elapsed_ms: None,
            error: None,
        });
        self.state = State::Running;
        Ok(())
    }
    pub fn finish(&mut self, new: State, elapsed: Option<u64>, error: Option<String>) {
        self.state = new;
        if let Some(a) = self.attempts.last_mut() {
            a.state = new;
            a.finished_ms = Some(epoch_ms());
            a.elapsed_ms = elapsed;
            a.error = error;
        }
    }
    pub fn stage(&self, key: &str, stage: &str) -> PathBuf {
        self.output
            .with_file_name(format!(".tramavelo-queue-{key}-{}-{stage}", self.id))
    }
    pub fn artifact(&self) -> PathBuf {
        self.output.join(self.settings.artifact())
    }
}

pub(super) fn digits(s: &str) -> bool {
    (1..=56).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_digit())
}
fn absolute(path: &Path) -> bool {
    path.is_absolute()
        && path.file_name().is_some()
        && !path
            .components()
            .any(|x| matches!(x, Component::ParentDir | Component::CurDir))
        && path.to_str().is_some()
}
pub(super) fn anchor(path: &Path) -> R<PathBuf> {
    let name = path
        .file_name()
        .ok_or("queue paths must name a file or directory under an existing parent")?;
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let p = fs::canonicalize(parent)?.join(name);
    ensure(absolute(&p), "queue paths must be normal UTF-8 paths")?;
    Ok(p)
}
pub(super) fn lock(path: &Path) -> R<File> {
    let mut name = path
        .file_name()
        .ok_or("queue needs a file name")?
        .to_os_string();
    name.push(".lock");
    let lock = path.with_file_name(name);
    if let Ok(meta) = lock.symlink_metadata() {
        ensure(
            meta.is_file() && !meta.file_type().is_symlink(),
            "queue lock must be a regular file, not a link",
        )?;
    }
    let f = OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(&lock)?;
    f.try_lock()
        .map_err(|e| format!("queue is already running or cannot lock its local file: {e}"))?;
    Ok(f)
}
pub(super) fn read(path: &Path, limit: u64) -> R<Vec<u8>> {
    let meta = fs::symlink_metadata(path)?;
    ensure(
        meta.is_file() && meta.len() <= limit,
        format!(
            "queue input needs a regular file within {limit} bytes: {}",
            path.display()
        ),
    )?;
    let file = File::open(path)?;
    let mut b = Vec::new();
    file.take(limit + 1).read_to_end(&mut b)?;
    ensure(
        b.len() as u64 <= limit,
        "queue input exceeds its size budget",
    )?;
    Ok(b)
}
pub(super) fn epoch_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
        .min(u64::MAX as u128) as u64
}
pub(super) fn token() -> String {
    format!(
        "{}{:010}",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos(),
        std::process::id()
    )
}

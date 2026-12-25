use super::{
    ensure, json_write,
    state::{self, Job, Queue, Settings, State},
    R,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::{self, File, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

const RECEIPT: &str = "queue-receipt.json";
const MAX_RECEIPT: u64 = 16 << 10;
const MAX_ERROR_CHARS: usize = 2048;

#[derive(Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Receipt {
    schema: u32,
    queue: String,
    job: u32,
    attempt: String,
    artifact: String,
}
fn receipt(q: &str, j: &Job) -> Receipt {
    let a = j.attempts.last().expect("receipt of an attempted job");
    Receipt {
        schema: 1,
        queue: q.to_owned(),
        job: j.id,
        attempt: a.token.clone(),
        artifact: j.settings.artifact().to_owned(),
    }
}
fn complete(q: &str, j: &Job) -> bool {
    let expected = receipt(q, j);
    state::read(&j.output.join(RECEIPT), MAX_RECEIPT)
        .ok()
        .and_then(|b| serde_json::from_slice::<Receipt>(&b).ok())
        .is_some_and(|actual| actual == expected)
        && payload_ok(&j.artifact(), &j.settings).is_ok()
}
fn payload_ok(path: &Path, settings: &Settings) -> R<()> {
    let metadata = fs::symlink_metadata(path)?;
    if matches!(settings, Settings::Mp4 { .. }) {
        ensure(
            metadata.is_file() && metadata.len() > 0,
            "queue MP4 artifact is missing or empty",
        )?;
    } else {
        ensure(
            metadata.is_dir(),
            "queue frame artifact must be a directory",
        )?;
        ensure(frame_count(path) > 0, "queue frame artifact is empty")?;
        if matches!(settings, Settings::Glb { .. }) {
            ensure(
                path.join(super::super::sequence::MANIFEST).is_file(),
                "queue GLB artifact has no verified render manifest",
            )?;
        }
    }
    Ok(())
}
pub(super) fn recover(q: &mut Queue) -> bool {
    let mut changed = false;
    for j in &mut q.jobs {
        if j.state != State::Running {
            continue;
        }
        if complete(&q.key, j) {
            j.finish(State::Completed, None, None);
        } else {
            j.finish(State::Interrupted,None,Some("previous queue process stopped before committing a complete result; retry into fresh staging or request verified GLB resume".into()));
        }
        changed = true;
    }
    changed
}

fn preflight(j: &Job) -> R<()> {
    ensure(
        fs::canonicalize(&j.project).ok().as_ref() == Some(&j.project) && j.project.is_file(),
        format!(
            "queued input is missing or path changed: {}",
            j.project.display()
        ),
    )?;
    ensure(
        j.project.extension().and_then(|s| s.to_str()) == Some(j.settings.expected_extension()),
        "queued input extension does not match its job type",
    )?;
    ensure(
        state::anchor(&j.output)? == j.output,
        "queue output parent changed since staging",
    )?;
    ensure(
        !super::super::sequence::exists(&j.output)?,
        format!(
            "queue output already exists; it was not changed: {}",
            j.output.display()
        ),
    )?;
    Ok(())
}
fn frame_count(dir: &Path) -> usize {
    fs::read_dir(dir)
        .ok()
        .into_iter()
        .flatten()
        .filter_map(Result::ok)
        .filter(|e| {
            e.file_type().is_ok_and(|t| t.is_file())
                && e.file_name().to_str().is_some_and(|s| {
                    s.strip_prefix("frame-")
                        .and_then(|s| s.strip_suffix(".png"))
                        .is_some_and(|n| n.len() == 6 && n.bytes().all(|b| b.is_ascii_digit()))
                })
        })
        .count()
}
fn push(log: &mut File, row: &Value) -> R<()> {
    let mut record = serde_json::to_vec(row)?;
    record.push(b'\n');
    log.write_all(&record)?;
    Ok(())
}
pub(super) fn log_path(j: &Job, q: &str, a: &state::Attempt) -> PathBuf {
    j.stage(q, &a.stage)
        .join(format!("attempt-{}.jsonl", a.token))
}
fn observed_render(j: &Job, q: &str, stage: &Path, artifact: &Path) -> R<()> {
    let a = j.attempts.last().expect("attempt present while rendering");
    let mut log = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(log_path(j, q, a))?;
    push(
        &mut log,
        &json!({"event":"started","job":j.id,"at_ms":state::epoch_ms(),"resumed_verified_frames":a.resumed_verified_frames}),
    )?;
    let (tx, rx) = mpsc::channel::<()>();
    let id = j.id;
    let mut args = Vec::new();
    let path = j.project.to_str().ok_or("invalid project path")?;
    match &j.settings {
        Settings::Motion { frames, threads } => {
            args.extend([
                "motion".to_owned(),
                path.to_owned(),
                "--threads".to_owned(),
                threads.to_string(),
            ]);
            if let Some(r) = frames {
                args.extend(["--frames".to_owned(), r.clone()]);
            }
        }
        Settings::Timeline { media } | Settings::Mp4 { media } => {
            let action = if matches!(j.settings, Settings::Mp4 { .. }) {
                "export"
            } else {
                "render"
            };
            args.extend([
                "timeline".to_owned(),
                action.to_owned(),
                path.to_owned(),
                "--media".to_owned(),
                media.name().to_owned(),
            ]);
        }
        Settings::Glb {
            frames,
            threads,
            size,
            fps,
            camera,
            clip,
            quality,
        } => {
            args.extend([
                "render".to_owned(),
                path.to_owned(),
                "--frames".to_owned(),
                frames.clone(),
                "--threads".to_owned(),
                threads.to_string(),
                "--size".to_owned(),
                size.clone(),
                "--fps".to_owned(),
                fps.to_string(),
                "--quality".to_owned(),
                quality.name().to_owned(),
            ]);
            args.push(
                if a.resumed_verified_frames {
                    "--resume"
                } else {
                    "--manifest"
                }
                .to_owned(),
            );
            if let Some(c) = camera {
                args.extend(["--camera".to_owned(), c.clone()]);
            }
            if let Some(c) = clip {
                args.extend(["--clip".to_owned(), c.clone()]);
            }
        }
    }
    args.extend([
        "--output".to_owned(),
        artifact
            .to_str()
            .ok_or("invalid staging artifact path")?
            .to_owned(),
    ]);
    let (result, mut log) = thread::scope(|scope| -> R<(R<()>, File)> {
        let running=scope.spawn(move || ->Result<File,String> {
            let mut last=usize::MAX;
            loop {
                let wait=rx.recv_timeout(Duration::from_millis(125));
                let n=frame_count(artifact);
                if last!=n {
                    push(&mut log,&json!({"event":"progress","job":id,"at_ms":state::epoch_ms(),"visible_frames":n})).map_err(|e|e.to_string())?;
                    last=n;
                }
                if !matches!(wait,Err(mpsc::RecvTimeoutError::Timeout)){break;}
            }
            Ok(log)
        });
        // Execute only the typed, fixed in-process render operations above. An OS interruption
        // kills the renderer with this process and releases the one queue lock.
        let rendered =
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| super::super::run(&args)))
                .unwrap_or_else(|_| Err("renderer stopped unexpectedly".into()));
        let _ = tx.send(());
        let log = running
            .join()
            .map_err(|_| "queue progress logger stopped unexpectedly")??;
        Ok((rendered, log))
    })?;
    let result = result
        .and_then(|()| payload_ok(artifact, &j.settings))
        .and_then(|()| publish(q, j, stage, artifact));
    push(
        &mut log,
        &json!({"event":if result.is_ok(){"committed"}else{"failed"},"job":id,"at_ms":state::epoch_ms(),"error":result.as_ref().err().map(|e|summary(&e.to_string()))}),
    )?;
    log.sync_all()?;
    result
}
fn publish(q: &str, j: &Job, stage: &Path, artifact: &Path) -> R<()> {
    ensure(
        state::anchor(&j.output)? == j.output,
        "queue output parent changed before commit",
    )?;
    let a = j.attempts.last().ok_or("missing queue attempt")?;
    let marker = stage.join(format!("commit-{}.json", a.token));
    json_write(&marker, &receipt(q, j), false, MAX_RECEIPT)?;
    // An exclusive root reservation protects existing outputs, including empty directories
    // and dangling links. The commit marker is linked only after moving a complete artifact.
    fs::create_dir(&j.output).map_err(|e| {
        format!(
            "cannot reserve output {}; no existing output was replaced: {e}",
            j.output.display()
        )
    })?;
    fs::rename(artifact, j.artifact())?;
    fs::hard_link(&marker, j.output.join(RECEIPT))?;
    Ok(())
}
fn create_stage(j: &Job, q: &str) -> R<PathBuf> {
    let a = j.attempts.last().ok_or("missing queue attempt")?;
    let stage = j.stage(q, &a.stage);
    if a.resumed_verified_frames {
        let metadata = fs::symlink_metadata(&stage)?;
        ensure(
            metadata.is_dir(),
            "verified queue resume requires the original private staging directory",
        )?;
        ensure(
            fs::symlink_metadata(stage.join("frames"))?.is_dir(),
            "verified queue resume requires existing staged frames",
        )?;
    } else {
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder
            .create(&stage)
            .map_err(|e| format!("could not reserve a new render staging directory: {e}"))?;
    }
    Ok(stage)
}
fn summary(s: &str) -> String {
    s.chars().take(MAX_ERROR_CHARS).collect()
}

pub(super) fn run(q: &mut Queue, path: &Path, stop_on_failure: bool) -> R<Vec<u32>> {
    let mut ids = Vec::new();
    for index in 0..q.jobs.len() {
        if q.jobs[index].state != State::Queued {
            continue;
        }
        let id = q.jobs[index].id;
        let started = Instant::now();
        let token = state::token();
        q.jobs[index].begin(token)?;
        q.save(path, true)?;
        let j = &q.jobs[index];
        eprintln!("Queue job {id}: running {}", j.project.display());
        let result = preflight(j).and_then(|()| {
            let stage = create_stage(j, &q.key)?;
            observed_render(j, &q.key, &stage, &stage.join(j.settings.artifact()))
        });
        let elapsed = started.elapsed().as_millis().min(u64::MAX as u128) as u64;
        let committed = result.is_ok() || complete(&q.key, j);
        let (next, error) = if committed {
            (State::Completed, None)
        } else {
            (
                State::Failed,
                result.as_ref().err().map(|e| summary(&e.to_string())),
            )
        };
        if let Some(e) = &error {
            eprintln!("Queue job {id}: {e}");
        }
        q.jobs[index].finish(next, Some(elapsed), error);
        q.save(path, true)?;
        ids.push(id);
        if !committed && stop_on_failure {
            break;
        }
    }
    Ok(ids)
}

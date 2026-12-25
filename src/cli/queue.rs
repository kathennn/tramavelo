//! Experimental serial render queue. No daemon, shell commands or publishing.
mod runner;
mod state;
use super::{atomic, Opt, R};
use serde::Serialize;
use serde_json::{json, Value};
use state::{Job, Queue, State};
use std::{fs::File, io::Write, path::Path};

const HELP: &str = "Experimental local serial render queue
  queue init QUEUE.json
  queue add QUEUE.json --kind motion|timeline|mp4|glb --project FILE --output NEW_DIRECTORY
  queue list QUEUE.json [--format json]
  queue move QUEUE.json --job ID --to POSITION
  queue cancel QUEUE.json --job ID
  queue retry QUEUE.json --job ID [--verified-resume]
  queue run QUEUE.json [--on-failure stop|continue] [--report NEW_REPORT.json]
  queue report QUEUE.json [--format json]
Positions start at zero. See docs/render-queue.md.
";

fn ensure(value: bool, description: impl Into<String>) -> R<()> {
    if value {
        Ok(())
    } else {
        Err(description.into().into())
    }
}
fn json_write(dst: &Path, v: &impl Serialize, overwrite: bool, limit: u64) -> R<()> {
    let mut data = serde_json::to_vec_pretty(v)?;
    data.push(b'\n');
    ensure(
        data.len() as u64 <= limit,
        "queue record exceeds its size budget",
    )?;
    atomic(dst, overwrite, |stage| {
        let mut f = File::create(stage)?;
        f.write_all(&data)?;
        f.sync_all()?;
        Ok(())
    })
}
fn only_jobs(q: &Queue, range: Option<&[u32]>) -> Vec<Value> {
    q.jobs.iter().enumerate().filter(|(_,j)|range.is_none_or(|ids|ids.contains(&j.id))).map(|(position,j)|{
        let attempts:Vec<_>=j.attempts.iter().map(|a|{
            let path=runner::log_path(j,&q.key,a);
            let progress_log=path.is_file().then_some(path);
            json!({"state":a.state,"started_unix_ms":a.started_ms,"finished_unix_ms":a.finished_ms,"elapsed_ms":a.elapsed_ms,"error":a.error,
                "progress_log":progress_log,"staging_dir":j.stage(&q.key,&a.stage),"used_verified_glb_resume":a.resumed_verified_frames})
        }).collect();
        let output_path=matches!(j.state,State::Completed).then(||j.artifact());
        json!({"id":j.id,"position":position,"state":j.state,"project":j.project,"output_directory":j.output,
            "output":output_path,"settings":j.settings,"attempts":attempts,
            "elapsed_ms":j.attempts.last().and_then(|a|a.elapsed_ms),"error":j.attempts.last().and_then(|a|a.error.as_ref())})
    }).collect()
}
fn print(q: &Queue) {
    if q.jobs.is_empty() {
        println!("Render queue is empty.");
    }
    for (i, j) in q.jobs.iter().enumerate() {
        println!(
            "{i:>3} | job {} | {} | {} -> {}",
            j.id,
            j.state.name(),
            j.project.display(),
            j.output.display()
        );
        if let Some(a) = j.attempts.last() {
            if let Some(ms) = a.elapsed_ms {
                println!("      {ms} ms");
            }
            if let Some(e) = &a.error {
                println!("      {e}");
            }
            let log = runner::log_path(j, &q.key, a);
            if log.is_file() {
                println!("      log: {}", log.display());
            }
        }
    }
}
fn report(q: &Queue, path: &Path, policy: Option<&str>, run: Option<&[u32]>) -> Value {
    let count = |state| q.jobs.iter().filter(|j| j.state == state).count();
    json!({"schema":1,"experimental":true,"queue":path,"policy":policy,"run_job_ids":run,"jobs":only_jobs(q,None),"totals":{
        "queued":count(State::Queued),"running":count(State::Running),"completed":count(State::Completed),"failed":count(State::Failed),"interrupted":count(State::Interrupted),"canceled":count(State::Canceled)}})
}
fn overlaps(a: &Path, b: &Path) -> bool {
    a.starts_with(b) || b.starts_with(a)
}
fn check_output_for_queue(j: &Job, path: &Path) -> R<()> {
    let mut locked = path.as_os_str().to_os_string();
    locked.push(".lock");
    ensure(
        !overlaps(&j.output, path) && !overlaps(&j.output, Path::new(&locked)),
        "render output conflicts with the queue or its lock file",
    )
}

pub(super) fn run(a: &[String]) -> R<()> {
    let action = a.first().map(String::as_str).unwrap_or("help");
    if matches!(action, "help" | "--help" | "-h") {
        print!("{HELP}");
        return Ok(());
    }
    let path = state::anchor(Path::new(
        a.get(1).ok_or("queue requires a QUEUE.json path")?,
    ))?;
    ensure(
        path.extension().and_then(|s| s.to_str()) == Some("json"),
        "queue state must use a .json extension",
    )?;
    let args = &a[2..];
    let opts = match action {
        "init" => Opt::parse(args, &[], &[])?,
        "add" => Opt::parse(
            args,
            &[
                "kind", "project", "output", "frames", "threads", "size", "fps", "camera", "clip",
                "quality", "media",
            ],
            &[],
        )?,
        "list" | "report" => Opt::parse(args, &["format"], &[])?,
        "move" => Opt::parse(args, &["job", "to"], &[])?,
        "cancel" => Opt::parse(args, &["job"], &[])?,
        "retry" => Opt::parse(args, &["job"], &["verified-resume"])?,
        "run" => Opt::parse(args, &["on-failure", "report"], &[])?,
        _ => return Err(format!("unknown queue action {action}; run queue help").into()),
    };
    if matches!(action, "list" | "report") {
        let mut q = Queue::open(&path)?;
        // A read snapshot can distinguish an abandoned running state when it can
        // acquire the lock. Persisted recovery is performed by the next write/run.
        if q.jobs.iter().any(|j| j.state == State::Running) {
            if let Ok(_lock) = state::lock(&path) {
                q = Queue::open(&path)?;
                runner::recover(&mut q);
            }
        }
        if opts.json()? {
            println!("{}", report(&q, &path, None, None));
        } else {
            print(&q);
        }
        return Ok(());
    }
    let _lock = state::lock(&path)?;
    if action == "init" {
        ensure(
            !super::sequence::exists(&path)?,
            "queue file already exists",
        )?;
        Queue {
            schema: 1,
            key: state::token(),
            next_id: 1,
            jobs: Vec::new(),
        }
        .save(&path, false)?;
        println!("Created queue {}", path.display());
        return Ok(());
    }
    let mut q = Queue::open(&path)?;
    for (i, j) in q.jobs.iter().enumerate() {
        check_output_for_queue(j, &path)?;
        if j.state != State::Canceled {
            ensure(
                !q.jobs[..i].iter().any(|other| {
                    other.state != State::Canceled && overlaps(&j.output, &other.output)
                }),
                "stored queue jobs have colliding output paths",
            )?;
        }
    }
    if runner::recover(&mut q) {
        q.save(&path, true)?;
    }
    if action == "add" {
        let id = q.add(&opts)?;
        check_output_for_queue(q.jobs.last().ok_or("missing staged job")?, &path)?;
        q.save(&path, true)?;
        println!("Queued job {id}");
        return Ok(());
    }
    if action == "run" {
        let policy = opts.get("on-failure").unwrap_or("stop");
        ensure(
            matches!(policy, "stop" | "continue"),
            "queue --on-failure must be stop or continue",
        )?;
        let report_dst = opts
            .get("report")
            .map(|p| state::anchor(Path::new(p)))
            .transpose()?;
        if let Some(dst) = &report_dst {
            ensure(
                dst.extension().and_then(|s| s.to_str()) == Some("json")
                    && !super::sequence::exists(dst)?,
                "queue report needs a new .json path",
            )?;
            ensure(
                !overlaps(dst, &path)
                    && !q
                        .jobs
                        .iter()
                        .any(|j| overlaps(dst, &j.output) || j.project == *dst),
                "queue report path collides with queue data, a project or a job output",
            )?;
        }
        let ids = runner::run(&mut q, &path, policy == "stop")?;
        print(&q);
        if let Some(dst) = report_dst {
            json_write(
                &dst,
                &report(&q, &path, Some(policy), Some(&ids)),
                false,
                24 << 20,
            )?;
            println!("Run report: {}", dst.display());
        }
        if q.jobs
            .iter()
            .any(|j| ids.contains(&j.id) && j.state == State::Failed)
        {
            return Err(
                "queue run completed with one or more failed jobs; inspect the report".into(),
            );
        }
        return Ok(());
    }
    let id = opts
        .get("job")
        .ok_or("queue action requires --job ID")?
        .parse::<u32>()?;
    let index = q.index(id)?;
    match action {
        "cancel" => {
            ensure(
                q.jobs[index].state == State::Queued,
                "only queued jobs can be canceled; interrupt a running queue at the process level",
            )?;
            q.jobs[index].state = State::Canceled;
            q.jobs[index].resume_stage = None;
        }
        "retry" => {
            ensure(
                !q.jobs.iter().any(|j| {
                    j.id != id
                        && j.state != State::Canceled
                        && overlaps(&j.output, &q.jobs[index].output)
                }),
                "another job reserves this output path",
            )?;
            q.jobs[index].retry(opts.has("verified-resume"))?;
        }
        "move" => {
            ensure(
                q.jobs[index].state == State::Queued,
                "only queued jobs can be reordered",
            )?;
            let to = opts
                .get("to")
                .ok_or("queue move requires --to POSITION")?
                .parse::<usize>()?;
            ensure(to < q.jobs.len(), "queue position is out of bounds")?;
            let job = q.jobs.remove(index);
            q.jobs.insert(to, job);
        }
        _ => unreachable!(),
    }
    q.save(&path, true)?;
    println!("Queue {action}: job {id}");
    Ok(())
}

use super::{atomic, frame_range, ms, Opt, R};
use rayon::prelude::*;
use serde_json::json;
use std::{
    fs,
    io::{self, IsTerminal, Write},
    path::Path,
    sync::atomic::{AtomicUsize, Ordering},
    time::Instant,
};
use tramavelo::{motion::Project, render};

pub(super) fn run(scene: &Path, o: &Opt<'_>) -> R<()> {
    let start = Instant::now();
    let is_json = o.json()?;
    let progress = match o.get("progress") {
        None => false,
        Some("jsonl") => true,
        _ => return Err("--progress must be jsonl".into()),
    };
    let project = Project::open(scene).map_err(|e| e.to_string())?;
    let info = project.info();
    let load_ms = ms(start);
    if o.has("check") {
        if o.flags.keys().any(|k| !matches!(*k, "format" | "check")) {
            return Err("--check only accepts --format".into());
        }
        project.check_samples().map_err(|e| e.to_string())?;
        if is_json {
            println!(
                "{}",
                json!({"command":"motion","experimental":false,"info":info,"load_ms":load_ms,"total_ms":ms(start)})
            );
        } else {
            let effects = if info.effects == 0 {
                String::new()
            } else {
                format!(
                    ", {} layer effect{} ({} cost)",
                    info.effects,
                    if info.effects == 1 { "" } else { "s" },
                    info.effects_cost
                )
            };
            println!(
                "Motion scene valid: {}x{}, {} frames at {} fps{}",
                info.width, info.height, info.frames, info.fps, effects
            );
        }
        return Ok(());
    }
    let raw = o.has("raw-rgb");
    if raw && o.has("output") {
        return Err("--raw-rgb streams to stdout and cannot be combined with --output".into());
    }
    if raw && io::stdout().is_terminal() {
        return Err(
            "pipe --raw-rgb into a program or redirect it to a file; it is binary RGB24, not text"
                .into(),
        );
    }
    let out = if raw {
        None
    } else {
        Some(Path::new(o.get("output").ok_or(
            "motion requires --output PATH, --raw-rgb or --check",
        )?))
    };
    let single = out.and_then(Path::extension).and_then(|s| s.to_str()) == Some("png");
    let (first, last) = if o.has("frame") || o.has("frames") {
        frame_range(o, "render")?
    } else if single {
        (0, 0)
    } else {
        (0, info.frames - 1)
    };
    if last >= info.frames || (single && first != last) {
        return Err("motion output needs a valid scene frame range; use a directory for more than one frame".into());
    }
    let threads = o.val(
        "threads",
        std::thread::available_parallelism()
            .map(usize::from)
            .unwrap_or(1)
            .clamp(1, 4),
    )?;
    if !(1..=8).contains(&threads) {
        return Err("motion --threads must be 1..8".into());
    }
    let pool = rayon::ThreadPoolBuilder::new()
        .num_threads(threads)
        .build()?;
    let n = last - first + 1;
    let render_start = Instant::now();
    let notify = |frames_done: usize| {
        if progress && (frames_done == n || frames_done % 25 == 0) {
            eprintln!(
                "{}",
                json!({"stage":"motion","frames_done":frames_done,"frames_total":n})
            );
        }
    };
    let mode = if let Some(out) = out {
        if !single {
            fs::create_dir(out)
                .map_err(|e| format!("motion requires a new output directory: {e}"))?;
        }
        let done = AtomicUsize::new(0);
        pool.install(|| {
            (first..=last)
                .into_par_iter()
                .try_for_each(|i| -> Result<(), String> {
                    let rgb = project.frame(i).map_err(|e| e.to_string())?;
                    let path = if single {
                        out.to_owned()
                    } else {
                        out.join(format!("frame-{i:06}.png"))
                    };
                    atomic(&path, false, |temp| {
                        render::save(temp, info.width as usize, info.height as usize, &rgb)
                    })
                    .map_err(|e| e.to_string())?;
                    notify(done.fetch_add(1, Ordering::Relaxed) + 1);
                    Ok(())
                })
        })?;
        "png"
    } else {
        let mut output = io::stdout().lock();
        for left in (first..=last).step_by(threads) {
            let right = (left + threads - 1).min(last);
            let rows = pool.install(|| {
                (left..=right)
                    .into_par_iter()
                    .map(|i| project.frame(i))
                    .collect::<Vec<_>>()
            });
            for (i, row) in rows.into_iter().enumerate() {
                output.write_all(&row.map_err(|e| e.to_string())?)?;
                notify(left - first + i + 1);
            }
        }
        output.flush()?;
        "rgb24"
    };
    if is_json {
        let report = json!({"command":"motion","experimental":false,"info":info,"frame_first":first,"frame_last":last,"rendered_frames":n,"threads":threads,"load_ms":load_ms,"render_and_output_ms":ms(render_start),"total_ms":ms(start),"output_format":mode});
        if raw {
            eprintln!("{report}");
        } else {
            println!("{report}");
        }
    } else {
        let report = format!(
            "Rendered {n} motion frames in {:.2} s ({mode} output included)",
            start.elapsed().as_secs_f64()
        );
        if raw {
            eprintln!("{report}");
        } else {
            println!("{report}");
        }
    }
    Ok(())
}

pub(super) fn draft(args: &[String]) -> R<()> {
    let started = Instant::now();
    if args
        .first()
        .is_some_and(|s| matches!(s.as_str(), "help" | "--help" | "-h"))
    {
        print!("motion draft SCENE.json\n{}", super::draft::HELP);
        return Ok(());
    }
    let file = Path::new(args.first().ok_or("motion draft requires SCENE.json")?);
    let opt = Opt::parse(&args[1..], super::draft::OPTIONS, &[])?;
    if opt.has("media") {
        return Err(
            "motion draft does not accept --media; motion scenes have no audio track".into(),
        );
    }
    let project = Project::open(file).map_err(|e| e.to_string())?;
    let info = project.info();
    let plan = super::draft::Plan::new(&opt, [info.width, info.height], info.fps, info.frames)?;
    let source = |frame| -> R<Vec<u8>> { Ok(project.frame(frame).map_err(|e| e.to_string())?) };
    let record = plan.begin("motion")?;
    let first = plan.first(source(plan.first)?, started)?;
    plan.finish(record, source, None, first, started)
}

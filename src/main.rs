mod cli;
use glam::Vec3;
use std::{error::Error, path::Path, time::Instant};
use tramavelo::Asset;
fn main() {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if let Err(e) = if cli::is_command(&args) {
        cli::run(&args)
    } else {
        legacy()
    } {
        eprintln!("error: {e}");
        std::process::exit(1);
    }
}
fn legacy() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.first().is_some_and(|a| a == "render") {
        let a = args.get(1).ok_or("expected .glb")?;
        let m = args.get(2).ok_or("expected manifest JSON")?;
        let out = args.get(3).ok_or("expected output directory")?;
        let w: usize = args.get(4).ok_or("expected width")?.parse()?;
        let h: usize = args.get(5).ok_or("expected height")?.parse()?;
        let shadows: usize = std::env::var("AXIOM_SHADOWS")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(1);
        let reference = std::env::var_os("AXIOM_REFERENCE_SETTINGS");
        let exposure: f32 = std::env::var("AXIOM_EXPOSURE")
            .ok()
            .and_then(|s| s.parse().ok())
            .unwrap_or(if reference.is_some() { 1.0 } else { 1.15 });
        if w < 16
            || h < 16
            || w > 3840
            || h > 3840
            || (args.len() <= 6)
            || shadows > 4
            || !exposure.is_finite()
            || exposure <= 0.
        {
            return Err(
                "invalid output dimensions, frame range, shadow or exposure setting".into(),
            );
        }
        std::fs::create_dir_all(out)?;
        let start = Instant::now();
        let asset = Asset::read(Path::new(a))?;
        let mut emit = tramavelo::render::Area::from_manifest(Path::new(m))?;
        let reference = if let Some(settings) = reference {
            let lut = std::env::var_os("AXIOM_AGX_LUT")
                .map(|p| tramavelo::render::DisplayLut::read(Path::new(&p)))
                .transpose()?;
            Some(tramavelo::render::ReferenceLook::apply(
                Path::new(&settings),
                &mut emit,
                lut,
            )?)
        } else {
            None
        };
        println!("load_ms={:.2}", start.elapsed().as_secs_f64() * 1000.);
        for stamp in &args[6..] {
            let index: usize = stamp.parse()?;
            let stamp = index as f32 / 24.0;
            let t = Instant::now();
            let pose = asset.pose(Some(0), stamp)?;
            let prep = Instant::now();
            let rgb = tramavelo::render::frame_with_look(
                &asset,
                &pose,
                &emit,
                w,
                h,
                shadows,
                exposure,
                reference.as_ref(),
            )?;
            let ran = Instant::now();
            tramavelo::render::save(
                &Path::new(out).join(format!("frame-{index:03}.png")),
                w,
                h,
                &rgb,
            )?;
            println!(
                "frame={index} scene_time={stamp:.6} pose_ms={:.2} png_ms={:.2} full_ms={:.2}",
                prep.duration_since(t).as_secs_f64() * 1000.,
                ran.elapsed().as_secs_f64() * 1000.,
                t.elapsed().as_secs_f64() * 1000.
            );
        }
        println!("total_ms={:.2}", start.elapsed().as_secs_f64() * 1000.);
        return Ok(());
    }
    let time = Instant::now();
    let asset = Asset::read(Path::new(
        args.first()
            .ok_or("usage: tramavelo ASSET.glb [SECONDS...] ")?,
    ))?;
    println!(
        "load {:.3} s: {}",
        time.elapsed().as_secs_f64(),
        asset.summary()
    );
    for stamp in args.iter().skip(1) {
        let time = Instant::now();
        let pose = asset.pose(
            if stamp == "rest" { None } else { Some(0) },
            if stamp == "rest" { 0. } else { stamp.parse()? },
        )?;
        let mut lo = Vec3::splat(f32::INFINITY);
        let mut hi = Vec3::splat(f32::NEG_INFINITY);
        let mut n = 0;
        let mut v = 0;
        for m in &pose.instances {
            for p in &m.primitives {
                n += p.indices.len() / 3;
                v += p.vertices.len();
                for q in &p.vertices {
                    lo = lo.min(q.position);
                    hi = hi.max(q.position);
                }
            }
        }
        println!(
            "{stamp}: {:.3} s, {n} triangles, {v} vertices, {} instances, min {lo:?} max {hi:?}",
            time.elapsed().as_secs_f64(),
            pose.instances.len()
        );
        for (name, p, m) in &pose.cameras {
            println!("camera {name} {p:?} at {:?}", m.w_axis.truncate());
        }
    }
    Ok(())
}

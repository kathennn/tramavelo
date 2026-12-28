//! `tramavelo post`: the post-processing stack over a rendered PNG.
//!
//! The engine renders a frame and stops at the colour buffer. This command is
//! the last pass: depth of field from a depth map, bloom, a colour grade and
//! film grain, applied to any frame the engine produced.

use super::Opt;
use std::{error::Error, fs::File, io::BufReader, path::Path, time::Instant};
use tramavelo::{
    post::{Bloom, Dof, Grade, Grain, Stack},
    render,
};
type R<T> = Result<T, Box<dyn Error>>;

pub const HELP: &str = "post IN.png --output OUT.png [stages]

Stages (each one is skipped when its options are absent):
  --depth PATH          depth map, one grey level per pixel: 0 = --near, 255 = --far
  --near N --far N      linear range of the depth map (default 0 and 100)
  --focus N             distance that stays sharp (default 6)
  --aperture N          how fast focus falls off (default 2)
  --max-radius N        largest blur radius in pixels (default 14)
  --dof-scale N         downscale for the blur pass, 2, 4 or 8 (default 4)
  --bloom-threshold N   luma where the glow starts (default 200)
  --bloom-radius N      glow radius in pixels (default 24)
  --bloom-intensity N   how much glow is added back (default 0.8)
  --exposure N          stops of exposure (default 0)
  --contrast N          contrast around mid grey (default 1.1)
  --saturation N        saturation (default 1.1)
  --temperature N       warm positive, cool negative (default 0.05)
  --vignette N          corner darkening (default 0.25)
  --grain N             film grain strength in levels (default 6)
  --grain-seed N        grain seed, so a re-render matches (default 1)
  --no-grade --no-bloom --no-grain   drop a stage the defaults would add
  --format json         machine-readable timings";

fn frame_rgb(path: &Path) -> R<(Vec<u8>, usize, usize)> {
    let mut decoder = png::Decoder::new(BufReader::new(File::open(path)?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("PNG is too large to decode")?];
    let info = reader.next_frame(&mut buf)?;
    let (w, h) = (info.width as usize, info.height as usize);
    let data = &buf[..info.buffer_size()];
    let mut rgb = Vec::with_capacity(w * h * 3);
    match info.color_type {
        png::ColorType::Rgb => rgb.extend_from_slice(data),
        png::ColorType::Rgba => data.chunks_exact(4).for_each(|p| rgb.extend(&p[..3])),
        png::ColorType::Grayscale => data.iter().for_each(|&x| rgb.extend([x; 3])),
        png::ColorType::GrayscaleAlpha => data.chunks_exact(2).for_each(|p| rgb.extend([p[0]; 3])),
        other => return Err(format!("frame must be rgb or grey, got {other:?}").into()),
    }
    if rgb.len() < w * h * 3 {
        return Err("frame is short".into());
    }
    rgb.truncate(w * h * 3);
    Ok((rgb, w, h))
}

fn grey(path: &Path) -> R<(Vec<u8>, usize, usize)> {
    let mut decoder = png::Decoder::new(BufReader::new(File::open(path)?));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info()?;
    let mut buf = vec![0; reader.output_buffer_size().ok_or("PNG is too large to decode")?];
    let info = reader.next_frame(&mut buf)?;
    buf.truncate(info.buffer_size());
    let (w, h) = (info.width as usize, info.height as usize);
    let mut out = Vec::with_capacity(w * h);
    match info.color_type {
        png::ColorType::Grayscale => out.extend_from_slice(&buf),
        png::ColorType::GrayscaleAlpha => out.extend(buf.chunks_exact(2).map(|p| p[0])),
        png::ColorType::Rgb => out.extend(buf.chunks_exact(3).map(|p| {
            ((0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]))
                .round()) as u8
        })),
        png::ColorType::Rgba => out.extend(buf.chunks_exact(4).map(|p| {
            ((0.2126 * f32::from(p[0]) + 0.7152 * f32::from(p[1]) + 0.0722 * f32::from(p[2]))
                .round()) as u8
        })),
        other => return Err(format!("depth map must be grey, got {other:?}").into()),
    }
    if out.len() < w * h {
        return Err("depth map is short".into());
    }
    out.truncate(w * h);
    Ok((out, w, h))
}

pub fn run(path: &Path, o: &Opt<'_>) -> R<()> {
    let output = Path::new(o.get("output").ok_or("post needs --output PATH")?);
    let json_output = o.json()?;
    let (mut rgb, w, h) = frame_rgb(path)?;
    let mut stack = Stack::default();
    let mut timings: Vec<(&str, f64)> = Vec::new();
    if let Some(depth_path) = o.get("depth") {
        let (grey, dw, dh) = grey(Path::new(depth_path))?;
        if (dw, dh) != (w, h) {
            return Err(format!("depth map is {dw}x{dh} but the frame is {w}x{h}").into());
        }
        let near: f32 = o.val("near", 0.)?;
        let far: f32 = o.val("far", 100.)?;
        let span = far - near;
        let depth: Vec<f32> = grey
            .iter()
            .map(|v| near + span * (f32::from(*v) / 255.))
            .collect();
        stack.dof = Some(Dof {
            focus: o.val("focus", 6.)?,
            aperture: o.val("aperture", 2.)?,
            max_radius: o.val("max-radius", 14.)?,
            scale: o.val("dof-scale", 4u32)?,
        });
        let start = Instant::now();
        stack.dof.expect("just set").apply(&mut rgb, &depth, w, h);
        timings.push(("dof", start.elapsed().as_secs_f64() * 1000.));
    }
    if !o.has("no-bloom") {
        let bloom = Bloom {
            threshold: o.val("bloom-threshold", 200.)?,
            radius: o.val("bloom-radius", 24.)?,
            intensity: o.val("bloom-intensity", 0.8)?,
            scale: 4,
        };
        let start = Instant::now();
        bloom.apply(&mut rgb, w, h);
        timings.push(("bloom", start.elapsed().as_secs_f64() * 1000.));
        stack.bloom = Some(bloom);
    }
    if !o.has("no-grade") {
        let grade = Grade {
            exposure: o.val("exposure", 0.)?,
            contrast: o.val("contrast", 1.1)?,
            saturation: o.val("saturation", 1.1)?,
            temperature: o.val("temperature", 0.05)?,
            vignette: o.val("vignette", 0.25)?,
        };
        let start = Instant::now();
        grade.apply(&mut rgb, w, h);
        timings.push(("grade", start.elapsed().as_secs_f64() * 1000.));
        stack.grade = Some(grade);
    }
    if !o.has("no-grain") {
        let grain = Grain {
            amount: o.val("grain", 6.)?,
            seed: o.val("grain-seed", 1u32)?,
        };
        let start = Instant::now();
        grain.apply(&mut rgb, w, h);
        timings.push(("grain", start.elapsed().as_secs_f64() * 1000.));
        stack.grain = Some(grain);
    }
    render::save(output, w, h, &rgb)?;
    let total: f64 = timings.iter().map(|(_, ms)| ms).sum();
    if json_output {
        let stages: serde_json::Map<String, serde_json::Value> = timings
            .iter()
            .map(|(name, ms)| ((*name).to_string(), serde_json::json!(ms)))
            .collect();
        println!(
            "{}",
            serde_json::json!({
                "command": "post",
                "input": path.display().to_string(),
                "output": output.display().to_string(),
                "size": [w, h],
                "depth": o.get("depth").is_some(),
                "stages_ms": stages,
                "total_ms": total,
            })
        );
    } else {
        for (name, ms) in &timings {
            println!("{name}: {ms:.1} ms");
        }
        println!(
            "post: {w}x{h} in {total:.1} ms -> {}",
            output.display()
        );
    }
    Ok(())
}

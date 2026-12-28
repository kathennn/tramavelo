use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
};
const BIN: &str = env!("CARGO_BIN_EXE_tramavelo");
const FIX: &str = "tests/fixtures/triangle.glb";
fn run(a: &[&str]) -> Output {
    Command::new(BIN).args(a).output().unwrap()
}
struct Temp(PathBuf);
impl Temp {
    fn new(name: &str) -> Self {
        let p = std::env::temp_dir().join(format!("tramavelo-test-{}-{name}", std::process::id()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn inspect_and_validate_fixture() {
    let x = run(&["inspect", FIX, "--format", "json"]);
    assert!(x.status.success(), "{}", String::from_utf8_lossy(&x.stderr));
    let d: serde_json::Value = serde_json::from_slice(&x.stdout).unwrap();
    assert_eq!(d["triangles"], 1);
    assert_eq!(d["cameras"][0]["name"], "TestCamera");
    assert!(run(&["validate", FIX]).status.success());
    assert!(!run(&["validate", FIX, "--camera", "missing"])
        .status
        .success());
    assert!(!run(&["inspect", FIX, "--overwite"]).status.success());
    assert!(!run(&["inspect", FIX, "--output", "x"]).status.success());
}
#[test]
fn render_refuses_overwrite_and_rejects_bad_time() {
    let t = Temp::new("out");
    let file = t.0.join("frame.png");
    let file_s = file.to_str().unwrap();
    let a = [
        "render",
        FIX,
        "--size",
        "128x128",
        "--frame",
        "0",
        "--output",
        file_s,
        "--threads",
        "1",
    ];
    let x = run(&a);
    assert!(
        x.status.success(),
        "{:?}",
        String::from_utf8_lossy(&x.stderr)
    );
    let first = fs::read(&file).unwrap();
    assert!(first.starts_with(b"\x89PNG"));
    assert!(!run(&a).status.success());
    assert_eq!(first, fs::read(&file).unwrap());
    let wrong = t.0.join("wrong.png");
    assert!(!run(&[
        "render",
        FIX,
        "--size",
        "128x128",
        "--frame",
        "25",
        "--output",
        wrong.to_str().unwrap()
    ])
    .status
    .success());
    assert!(!wrong.exists());
}
#[test]
fn input_validation_rejects_truncated_glb() {
    let t = Temp::new("input");
    let p = t.0.join("bad.glb");
    let b = fs::read(Path::new(FIX)).unwrap();
    fs::write(&p, &b[..b.len() - 16]).unwrap();
    assert!(!run(&["validate", p.to_str().unwrap()]).status.success());
}

#[test]
fn shadowless_area_is_still_luminous_and_modes_agree() {
    use serde_json::json;
    let t = Temp::new("area-shadows");
    // Camera sees the receiver center; an off-axis blocker intercepts light to center.
    let mut b = Vec::new();
    let p: [[f32; 3]; 8] = [
        [-2.0, -2.0, 0.0],
        [2.0, -2.0, 0.0],
        [2.0, 2.0, 0.0],
        [-2.0, 2.0, 0.0],
        [-1.38, -0.56, 1.0],
        [-0.40, -0.56, 1.0],
        [-0.40, 0.56, 1.0],
        [-1.38, 0.56, 1.0],
    ];
    for v in p {
        for x in v {
            b.extend_from_slice(&x.to_le_bytes());
        }
    }
    for _ in 0..8 {
        for x in [0.0f32, 0.0, 1.0] {
            b.extend_from_slice(&x.to_le_bytes());
        }
    }
    for x in [0u16, 1, 2, 0, 2, 3, 4, 5, 6, 4, 6, 7] {
        b.extend_from_slice(&x.to_le_bytes());
    }
    let f = json!({"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0,1]}],
        "nodes":[{"mesh":0},{"name":"Test Camera","camera":0,"translation":[0,0,4]}],
        "cameras":[{"type":"perspective","perspective":{"yfov":0.82,"znear":0.06,"zfar":40}}],
        "meshes":[{"primitives":[{"attributes":{"POSITION":0,"NORMAL":1},"indices":2,"material":0}]}],
        "materials":[{"pbrMetallicRoughness":{"baseColorFactor":[0.64,0.64,0.64,1.0],"metallicFactor":0,"roughnessFactor":0.8}}],
        "buffers":[{"byteLength":b.len()}],
        "bufferViews":[{"buffer":0,"byteOffset":0,"byteLength":96,"target":34962},
            {"buffer":0,"byteOffset":96,"byteLength":96,"target":34962},
            {"buffer":0,"byteOffset":192,"byteLength":24,"target":34963}],
        "accessors":[{"bufferView":0,"componentType":5126,"count":8,"type":"VEC3","min":[-2,-2,0],"max":[2,2,1]},
            {"bufferView":1,"componentType":5126,"count":8,"type":"VEC3"},
            {"bufferView":2,"componentType":5123,"count":12,"type":"SCALAR"}]});
    let mut j = serde_json::to_vec(&f).unwrap();
    while j.len() % 4 != 0 {
        j.push(b' ');
    }
    let mut glb = b"glTF".to_vec();
    for u in [2u32, (28 + j.len() + b.len()) as u32, j.len() as u32] {
        glb.extend_from_slice(&u.to_le_bytes());
    }
    glb.extend_from_slice(b"JSON");
    glb.extend(j);
    glb.extend_from_slice(&(b.len() as u32).to_le_bytes());
    glb.extend_from_slice(b"BIN\0");
    glb.extend(b);
    let fixture = t.0.join("two-planes.glb");
    fs::write(&fixture, glb).unwrap();
    let lamp = json!({"name":"Synthetic area","position_m_gltf":[-1.65,0.0,2.2],
        "direction_gltf":[0.6,0,-0.8],"shape":"DISK","size_m":0.15,"linear_rgb":[1.0,0.9,0.8],"power_w_blender":28.0});
    let mut id = 0;
    let mut draw = |props: serde_json::Value,
                    shadows: &str,
                    backend: &str|
     -> Result<Vec<u8>, String> {
        id += 1;
        let file = t.0.join(format!("f{id}.png"));
        let man = t.0.join(format!("l{id}.json"));
        let mut l = lamp.clone();
        for (k, v) in props.as_object().unwrap() {
            l[k] = v.clone();
        }
        fs::write(
            &man,
            serde_json::to_vec(&json!({"formats":[{"camera":{},"area_lights_and_proxies":[l]}]}))
                .unwrap(),
        )
        .unwrap();
        let out = run(&[
            "render",
            fixture.to_str().unwrap(),
            "--size",
            "64x64",
            "--rest",
            "--quality",
            "max",
            "--frame",
            "0",
            "--backend",
            backend,
            "--shadows",
            shadows,
            "--threads",
            "1",
            "--lighting",
            man.to_str().unwrap(),
            "--output",
            file.to_str().unwrap(),
        ]);
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned());
        }
        let mut reader = png::Decoder::new(std::io::BufReader::new(fs::File::open(file).unwrap()))
            .read_info()
            .unwrap();
        let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgb).unwrap();
        assert_eq!(info.buffer_size(), 64 * 64 * 3);
        assert_eq!(info.color_type, png::ColorType::Rgb);
        Ok(rgb)
    };
    let on = draw(json!({"casts_shadow":true}), "2", "reference").unwrap();
    let off = draw(json!({"casts_shadow":false}), "2", "reference").unwrap();
    let center = (32 * 64 + 32) * 3;
    assert!(
        off[center] > on[center] + 20,
        "center red lit={} occluded={}",
        off[center],
        on[center]
    );
    assert_eq!(on, draw(json!({}), "2", "reference").unwrap());
    assert_eq!(
        off,
        draw(json!({"blender_casts_shadow":false}), "2", "reference").unwrap()
    );
    assert_eq!(
        off,
        draw(
            json!({"casts_shadow":false,"blender_casts_shadow":true}),
            "2",
            "reference"
        )
        .unwrap()
    );
    assert_eq!(
        on,
        draw(
            json!({"casts_shadow":true,"blender_casts_shadow":false}),
            "2",
            "reference"
        )
        .unwrap()
    );
    assert_eq!(
        off,
        draw(json!({"casts_shadow":true}), "0", "reference").unwrap()
    );
    assert!(draw(json!({"casts_shadow":"false"}), "2", "reference")
        .unwrap_err()
        .contains("casts_shadow must be boolean"));
    #[cfg(target_arch = "x86_64")]
    for (backend, enabled) in [
        ("avx2", std::arch::is_x86_feature_detected!("avx2")),
        (
            "avx512",
            std::arch::is_x86_feature_detected!("avx512f")
                && std::arch::is_x86_feature_detected!("avx512dq"),
        ),
    ] {
        if enabled {
            assert_eq!(
                on,
                draw(json!({"casts_shadow":true}), "2", backend).unwrap(),
                "{backend} (on)"
            );
            assert_eq!(
                off,
                draw(json!({"casts_shadow":false}), "2", backend).unwrap(),
                "{backend} (off)"
            );
        }
    }
}

#[test]
fn quality_presets_report_requested_and_effective_settings() {
    use serde_json::Value;
    let t = Temp::new("presets");
    let scene = "tests/golden/scenes/depth-clipping.glb";
    let path = t.0.join("preset.png");
    let out = path.to_str().unwrap();
    let render = |extra: &[&str]| {
        let mut a = vec![
            "render",
            scene,
            "--camera",
            "GoldenCamera",
            "--size",
            "80x80",
            "--threads",
            "1",
            "--format",
            "json",
            "--output",
            out,
            "--overwrite",
        ];
        a.extend(extra);
        let x = run(&a);
        assert!(x.status.success(), "{}", String::from_utf8_lossy(&x.stderr));
        let d: Value = serde_json::from_slice(&x.stdout).unwrap();
        (d, fs::read(&path).unwrap())
    };
    let (def, def_png) = render(&[]);
    assert_eq!(def["quality"], "max");
    assert_eq!(def["coverage_samples"], 25);
    assert_eq!(def["shadow_setting"], 2);
    assert_eq!(def_png, render(&["--quality", "max"]).1);
    let (preview, pre_png) = render(&["--quality", "preview"]);
    assert_eq!(preview["coverage_samples"], 4);
    assert_eq!(preview["shadow_setting"], 2);
    let (balanced, bal_png) = render(&["--quality", "balanced"]);
    assert_eq!(balanced["coverage_samples"], 9);
    assert_eq!(balanced["shadow_setting"], 2);
    assert_ne!(bal_png, pre_png);
    assert_ne!(bal_png, def_png);
    let (custom, custom_png) = render(&[
        "--quality",
        "custom",
        "--coverage-samples",
        "9",
        "--shadows",
        "0",
    ]);
    assert_eq!(custom["quality"], "custom");
    assert_eq!(custom["coverage_samples"], 9);
    assert_eq!(custom["shadow_setting"], 0);
    assert_eq!(bal_png, custom_png); // The fixture has no shadow-casting area lights.
    let (over, over_png) = render(&["--quality", "preview", "--coverage-samples", "25"]);
    assert_eq!(over["quality"], "preview");
    assert_eq!(over["coverage_samples"], 25);
    assert_eq!(over_png, def_png);
    let x = run(&[
        "bench",
        scene,
        "--camera",
        "GoldenCamera",
        "--size",
        "80x80",
        "--threads",
        "1",
        "--rest",
        "--frame",
        "0",
        "--quality",
        "balanced",
        "--warmup",
        "0",
        "--repeat",
        "1",
    ]);
    assert!(x.status.success(), "{}", String::from_utf8_lossy(&x.stderr));
    assert!(String::from_utf8_lossy(&x.stdout).contains(
        "quality=balanced coverage_samples=9 shadow_setting=2 backend_requested=reference"
    ));
}

#[test]
fn invalid_quality_combinations_explain_the_error() {
    for (flags, expected) in [
        (
            &["--quality", "custom"][..],
            "--quality custom requires --coverage-samples",
        ),
        (
            &["--coverage-samples", "16"][..],
            "--coverage-samples must be 4, 9 or 25",
        ),
        (
            &["--quality", "balanced", "--backend", "avx2"][..],
            "SIMD backends require 25 coverage samples",
        ),
        (
            &["--quality", "fast"][..],
            "--quality must be preview, balanced, max or custom",
        ),
    ] {
        let mut args = vec!["bench", FIX, "--size", "80x80", "--threads", "1"];
        args.extend(flags);
        let x = run(&args);
        assert!(!x.status.success());
        assert!(
            String::from_utf8_lossy(&x.stderr).contains(expected),
            "{}",
            String::from_utf8_lossy(&x.stderr)
        );
    }
}

#[test]
fn auto_falls_back_for_small_coverage_but_explicit_incompatible_backend_errors() {
    let args = [
        "bench",
        FIX,
        "--size",
        "80x80",
        "--threads",
        "1",
        "--rest",
        "--frame",
        "0",
        "--repeat",
        "1",
        "--warmup",
        "0",
        "--format",
        "json",
    ];
    let x = run(&[&args[..], &["--backend", "auto", "--quality", "balanced"]].concat());
    assert!(x.status.success(), "{}", String::from_utf8_lossy(&x.stderr));
    let d: serde_json::Value = serde_json::from_slice(&x.stdout).unwrap();
    assert_eq!(d["backend_requested"], "auto");
    assert_eq!(d["backend_selected"], "reference");
    assert_eq!(d["visibility_backends"], serde_json::json!(["scalar"]));
    assert_eq!(d["shading_backends"], serde_json::json!(["scalar"]));
    let unavailable = if cfg!(target_arch = "aarch64") {
        "avx2"
    } else {
        "neon"
    };
    let error = run(&[&args[..], &["--backend", unavailable]].concat());
    assert!(!error.status.success());
    assert!(String::from_utf8_lossy(&error.stderr).contains(&format!(
        "requested backend {unavailable} unavailable on this CPU"
    )));
}

#[cfg(not(feature = "native-media"))]
#[test]
fn default_binary_explains_missing_native_media_feature() {
    for args in [
        &["video", "unused", "--media", "native"][..],
        &["timeline", "inspect", "unused", "--media", "native"][..],
    ] {
        let out = run(args);
        assert!(!out.status.success());
        assert!(String::from_utf8_lossy(&out.stderr).contains("build with --features native-media"));
    }
}

/// #78: under ambient light alone the flat term cannot tell a polished metal
/// from a rough one. The hemispheric look must separate them, lift a matte
/// control, and leave the default render untouched.
#[test]
fn hemispheric_ambient_separates_metals_and_keeps_the_default() {
    let t = Temp::new("ambient");
    let glb = t.0.join("amb.glb");
    let build = run(&[
        "scene",
        "build",
        "examples/procedural/ambient-hemispheric.json",
        "--output",
        glb.to_str().unwrap(),
    ]);
    assert!(build.status.success(), "{}", String::from_utf8_lossy(&build.stderr));
    let lights = t.0.join("lights.json");
    fs::write(
        &lights,
        r#"{"formats":[{"camera":{"name":"camera"},"area_lights_and_proxies":[]}]}"#,
    )
    .unwrap();
    let render = |name: &str, extra: &[&str]| -> Vec<u8> {
        let out = t.0.join(format!("{name}.png"));
        let mut args = vec![
            "render",
            glb.to_str().unwrap(),
            "--output",
            out.to_str().unwrap(),
            "--size",
            "320x180",
            "--quality",
            "balanced",
            "--lighting",
            lights.to_str().unwrap(),
            "--overwrite",
        ];
        args.extend_from_slice(extra);
        let r = run(&args);
        assert!(r.status.success(), "{name}: {}", String::from_utf8_lossy(&r.stderr));
        fs::read(out).unwrap()
    };
    let flat = render("flat", &[]);
    let flat_again = render("flat-again", &[]);
    assert_eq!(flat, flat_again, "the default render is deterministic");
    let hemi = render(
        "hemi",
        &[
            "--reference-settings",
            "examples/ambient-hemispheric.look.json",
        ],
    );
    assert_ne!(flat, hemi, "the look changes the frame");
    let px = |bytes: &[u8], x: u32, y: u32| -> (i32, i32, i32) {
        let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes.to_vec()));
        decoder.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = decoder.read_info().unwrap();
        let mut buf = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut buf).unwrap();
        let bpp = match info.color_type {
            png::ColorType::Rgb => 3,
            png::ColorType::Rgba => 4,
            _ => panic!("unexpected colour type"),
        };
        let i = (y as usize * info.width as usize + x as usize) * bpp;
        (buf[i] as i32, buf[i + 1] as i32, buf[i + 2] as i32)
    };
    let at = |bytes: &[u8], x: u32| px(bytes, x, 95);
    let delta = |a: (i32, i32, i32), b: (i32, i32, i32)| {
        (a.0 - b.0).abs() + (a.1 - b.1).abs() + (a.2 - b.2).abs()
    };
    let (flat_polished, flat_brushed) = (at(&flat, 75), at(&flat, 160));
    assert!(
        delta(flat_polished, flat_brushed) < 12,
        "flat ambient cannot separate the metals: {flat_polished:?} vs {flat_brushed:?}"
    );
    let (polished, brushed, matte) = (at(&hemi, 75), at(&hemi, 160), at(&hemi, 245));
    assert!(
        delta(polished, brushed) > 40,
        "the look must separate the metals: {polished:?} vs {brushed:?}"
    );
    assert!(
        matte.0 > brushed.0,
        "the matte control faces the bright sky: {matte:?} vs {brushed:?}"
    );
}

/// #80: the first-video workflow from the README must work end to end on a
/// fresh checkout, and every example in the gallery must validate.
#[test]
fn first_video_workflow_and_gallery_examples() {
    let t = Temp::new("first-video");
    let still = t.0.join("signal.png");
    let r = run(&[
        "motion",
        "examples/motion/signal.json",
        "--frame",
        "32",
        "--output",
        still.to_str().unwrap(),
    ]);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let bytes = fs::read(&still).unwrap();
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().unwrap();
    assert_eq!((reader.info().width, reader.info().height), (360, 640));

    let frames = t.0.join("frames");
    let r = run(&[
        "motion",
        "examples/motion/signal.json",
        "--frames",
        "0..=3",
        "--output",
        frames.to_str().unwrap(),
    ]);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    for i in 0..4 {
        assert!(
            frames.join(format!("frame-{i:06}.png")).exists(),
            "frame {i} missing from the sequence"
        );
    }

    for example in [
        "examples/motion/signal.json",
        "examples/motion/next-version-demo.json",
        "examples/motion/particles-demo.json",
        "examples/motion/effects-demo.json",
        "examples/motion/effect-stack.json",
        "examples/motion/orbital-anchors.json",
        "examples/motion/metal-wood.json",
        "examples/motion/built-demo.json",
    ] {
        let r = run(&["motion", example, "--check"]);
        assert!(
            r.status.success(),
            "{example}: {}",
            String::from_utf8_lossy(&r.stderr)
        );
    }
    for scene in ["examples/orbital-relay.glb", "examples/prism-steps.glb"] {
        let r = run(&["validate", scene, "--format", "json"]);
        assert!(
            r.status.success(),
            "{scene}: {}",
            String::from_utf8_lossy(&r.stderr)
        );
    }
}

fn decode_png(bytes: &[u8]) -> (usize, usize, Vec<[u8; 4]>) {
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes.to_vec()));
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().unwrap();
    let mut buf = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut buf).unwrap();
    let bpp = match info.color_type {
        png::ColorType::Rgb => 3,
        png::ColorType::Rgba => 4,
        other => panic!("unexpected color type {other:?}"),
    };
    let pixels = buf[..info.buffer_size()]
        .chunks_exact(bpp)
        .map(|p| [p[0], p[1], p[2], if bpp == 4 { p[3] } else { 255 }])
        .collect();
    (info.width as usize, info.height as usize, pixels)
}

fn max_channel_delta(a: &[[u8; 4]], b: &[[u8; 4]]) -> Vec<i32> {
    a.iter()
        .zip(b)
        .map(|(p, q)| (0..3).map(|k| (i32::from(p[k]) - i32::from(q[k])).abs()).max().unwrap())
        .collect()
}

/// #73: view-dependent rim opacity for stylized glass. Face-on the shell stays
/// clear enough to read the lamp through it; toward the silhouette the rim
/// term thickens, and it follows the camera when the pose changes.
#[test]
fn rim_opacity_thickens_glass_at_grazing_angles() {
    let t = Temp::new("rim");
    let scene = fs::read_to_string("examples/procedural/rim-glass.json").unwrap();
    let flat = scene.replace("\"rim_opacity\": 0.9", "\"rim_opacity\": 0.0");
    assert_ne!(flat, scene, "the example still carries a rim opacity");
    let build = |name: &str, text: &str| -> PathBuf {
        let src = t.0.join(format!("{name}.json"));
        fs::write(&src, text).unwrap();
        let glb = t.0.join(format!("{name}.glb"));
        let r = run(&[
            "scene",
            "build",
            src.to_str().unwrap(),
            "--output",
            glb.to_str().unwrap(),
        ]);
        assert!(
            r.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&r.stderr)
        );
        glb
    };
    let glass = build("rim", &scene);
    let plain = build("flat", &flat);
    let lights = t.0.join("lights.json");
    fs::write(
        &lights,
        r#"{"formats":[{"camera":{"name":"camera"},"area_lights_and_proxies":[]}]}"#,
    )
    .unwrap();
    let shot = |glb: &Path, camera: &str, name: &str| -> (usize, usize, Vec<[u8; 4]>) {
        let out = t.0.join(format!("{name}.png"));
        let r = run(&[
            "render",
            glb.to_str().unwrap(),
            "--output",
            out.to_str().unwrap(),
            "--size",
            "320x180",
            "--quality",
            "balanced",
            "--camera",
            camera,
            "--lighting",
            lights.to_str().unwrap(),
            "--overwrite",
        ]);
        assert!(
            r.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&r.stderr)
        );
        decode_png(&fs::read(out).unwrap())
    };
    let center = |(w, h, _): &(usize, usize, Vec<[u8; 4]>), delta: &[i32]| -> f64 {
        let (cx, cy) = (w / 2, h / 2);
        let mut sum = 0;
        let mut n = 0;
        for y in cy - 5..=cy + 5 {
            for x in cx - 5..=cx + 5 {
                sum += delta[y * w + x];
                n += 1;
            }
        }
        f64::from(sum) / f64::from(n)
    };
    for camera in ["front", "oblique"] {
        let rim = shot(&glass, camera, &format!("rim-{camera}"));
        let flat = shot(&plain, camera, &format!("flat-{camera}"));
        let delta = max_channel_delta(&rim.2, &flat.2);
        let peak = *delta.iter().max().unwrap();
        let band = delta.iter().filter(|d| **d > 20).count();
        let (w, h, _) = rim;
        assert!(
            peak > 40,
            "{camera}: the rim never reaches a visible opacity (peak delta {peak})"
        );
        assert!(
            band > 150 && band < w * h / 2,
            "{camera}: the rim should be a band at the silhouette, not the whole shell ({band} pixels of {})",
            w * h
        );
        let face = center(&rim, &delta);
        assert!(
            face < 6.,
            "{camera}: face-on glass must stay clear (mean delta {face:.1})"
        );
    }
    let a = shot(&glass, "front", "pose-a");
    let b = shot(&glass, "oblique", "pose-b");
    assert_ne!(a.2, b.2, "the rim follows the camera");
}

/// #72: a revolved profile with UVs, embedded project images and a marked
/// texture that shows the seam is duplicated instead of smeared.
#[test]
fn lathe_vessel_carries_uvs_textures_and_a_clean_seam() {
    let t = Temp::new("lathe");
    let glb = t.0.join("vessel.glb");
    let build = run(&[
        "scene",
        "build",
        "examples/procedural/turned-vessel.json",
        "--output",
        glb.to_str().unwrap(),
        "--format",
        "json",
    ]);
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let report: serde_json::Value = serde_json::from_slice(&build.stdout).unwrap();
    assert_eq!(report["images"], 3, "the example embeds its three textures");
    assert_eq!(report["lathe_profiles"], 2, "two distinct profiles are revolved");
    assert!(
        report["expanded_triangles"].as_u64().unwrap() > 2_000,
        "the profiles tessellate: {report}"
    );
    let check = run(&["validate", glb.to_str().unwrap(), "--camera", "front"]);
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stdout)
    );
    assert!(
        !String::from_utf8_lossy(&check.stdout).contains("tangent"),
        "the builder supplies tangents, so a normal map needs no warning"
    );
    let lights = t.0.join("lights.json");
    fs::write(
        &lights,
        r#"{"formats":[{"camera":{"name":"camera"},"area_lights_and_proxies":[]}]}"#,
    )
    .unwrap();
    let shot = |camera: &str| -> (usize, usize, Vec<[u8; 4]>) {
        let out = t.0.join(format!("{camera}.png"));
        let r = run(&[
            "render",
            glb.to_str().unwrap(),
            "--output",
            out.to_str().unwrap(),
            "--size",
            "360x240",
            "--quality",
            "balanced",
            "--camera",
            camera,
            "--lighting",
            lights.to_str().unwrap(),
            "--overwrite",
        ]);
        assert!(
            r.status.success(),
            "{camera}: {}",
            String::from_utf8_lossy(&r.stderr)
        );
        decode_png(&fs::read(out).unwrap())
    };
    let front = shot("front");
    let close = shot("close");
    assert_ne!(front.2, close.2, "the grain stays attached as the camera moves");
    // The marked texture carries a pure red line on the u=0 seam. A duplicated
    // seam draws it once as a thin vertical run; a shared seam would stretch it
    // across the whole wrap and light up many columns.
    let (w, h, px) = front;
    let red = |p: &[u8; 4]| {
        i32::from(p[0]) > 50
            && i32::from(p[0]) > 3 * i32::from(p[1])
            && i32::from(p[0]) > 3 * i32::from(p[2])
    };
    let mut columns = Vec::new();
    for x in 0..w {
        let count = (0..h).filter(|y| red(&px[y * w + x])).count();
        if count >= 20 {
            columns.push(x);
        }
    }
    assert!(!columns.is_empty(), "the marked seam is visible in the frame");
    let first = columns[0];
    let last = *columns.last().unwrap();
    assert_eq!(
        last - first + 1,
        columns.len(),
        "the seam shows as one contiguous run, not scattered columns: {columns:?}"
    );
    assert!(
        last - first < 12,
        "the seam stays a thin line instead of smearing over the wrap ({} columns)",
        last - first + 1
    );
}

fn lathe_scene(primitive: &str) -> String {
    format!(
        r#"{{"schema":1,"materials":{{"m":{{"base_color":[0.8,0.8,0.8]}}}},
        "nodes":[{{"id":"p","primitive":{primitive}}},
                 {{"id":"c","translation":[0,0,3],"camera":{{"look_at":[0,0,0]}}}}]}}"#
    )
}

/// #72: a bad profile fails with a diagnostic that names the problem.
#[test]
fn lathe_rejects_invalid_profiles_and_geometry_budgets() {
    let t = Temp::new("lathe-bad");
    let check = |name: &str, scene: String, want: &str| {
        let path = t.0.join(format!("{name}.json"));
        fs::write(&path, scene).unwrap();
        let r = run(&["scene", "check", path.to_str().unwrap()]);
        assert!(!r.status.success(), "{name} should fail");
        let stderr = String::from_utf8_lossy(&r.stderr);
        assert!(stderr.contains(want), "{name}: {stderr}");
    };
    check(
        "flat",
        lathe_scene(r#"{"shape":"lathe","material":"m","profile":[[0.5,0.0],[0.5,0.0]]}"#),
        "strictly increase",
    );
    check(
        "axis",
        lathe_scene(r#"{"shape":"lathe","material":"m","profile":[[0.0,0.0],[0.0,1.0]]}"#),
        "on the axis",
    );
    check(
        "short",
        lathe_scene(r#"{"shape":"lathe","material":"m","profile":[[0.5,0.0]]}"#),
        "2..=64 samples",
    );
    check(
        "wide",
        lathe_scene(r#"{"shape":"lathe","material":"m","profile":[[20.0,0.0],[1.0,1.0]]}"#),
        "radius in 0..=16",
    );
    check(
        "coarse",
        lathe_scene(
            r#"{"shape":"lathe","material":"m","segments":4,"profile":[[0.5,0.0],[1.0,1.0]]}"#,
        ),
        "segments must be 8..=128",
    );
    check(
        "unrelated",
        lathe_scene(r#"{"shape":"sphere","material":"m","profile":[[0.5,0.0],[1.0,1.0]]}"#),
        "only a lathe primitive takes a profile",
    );
    // The scene budget stops a project that would explode into too much geometry.
    let profile = r#"[[0.5,0.0],[0.9,0.4],[0.5,0.8],[0.7,1.2],[0.5,1.6],[0.8,2.0],[0.5,2.4],
        [0.7,2.8],[0.5,3.2],[0.6,3.6],[0.5,4.0],[0.8,4.4],[0.5,4.8],[0.7,5.2],[0.5,5.6],
        [0.6,6.0],[0.5,6.4],[0.8,6.8],[0.5,7.2],[0.7,7.6],[0.5,8.0],[0.6,8.4],[0.5,8.8],
        [0.8,9.2],[0.5,9.6],[0.7,10.0],[0.5,10.4],[0.6,10.8],[0.5,11.2],[0.8,11.6],
        [0.5,12.0],[0.7,12.4],[0.5,12.8]]"#;
    let nodes: Vec<String> = (0..40)
        .map(|i| {
            format!(
                r#"{{"id":"p{i}","translation":[0,0,{i}],"primitive":{{"shape":"lathe","material":"m","segments":128,"profile":{profile}}}}}"#
            )
        })
        .collect();
    let scene = format!(
        r#"{{"schema":1,"materials":{{"m":{{"base_color":[0.8,0.8,0.8]}}}},
        "nodes":[{}]}}"#,
        nodes.join(",")
    );
    check("budget", scene, "budget exceeded");
}

/// #72: images stay inside the project folder and must be real PNG or JPEG.
#[test]
fn lathe_textures_must_be_local_and_decodable() {
    let t = Temp::new("lathe-tex");
    let scene = |path: &str| {
        format!(
            r#"{{"schema":1,"materials":{{"m":{{"base_color":[1,1,1],"base_color_map":"{path}"}}}},
            "nodes":[{{"id":"p","primitive":{{"shape":"lathe","material":"m","profile":[[0.5,0.0],[0.5,1.0]]}}}},
                     {{"id":"c","translation":[0,0,3],"camera":{{"look_at":[0,0,0]}}}}]}}"#
        )
    };
    for (name, path, want) in [
        ("escape", "../outside.png", "inside the project folder"),
        ("missing", "tex/none.png", "image"),
    ] {
        let file = t.0.join(format!("{name}.json"));
        fs::write(&file, scene(path)).unwrap();
        let r = run(&["scene", "check", file.to_str().unwrap()]);
        assert!(!r.status.success(), "{name} should fail");
        assert!(
            String::from_utf8_lossy(&r.stderr).contains(want),
            "{name}: {}",
            String::from_utf8_lossy(&r.stderr)
        );
    }
    let junk = t.0.join("junk.png");
    fs::write(&junk, b"not an image").unwrap();
    let file = t.0.join("junk.json");
    fs::write(&file, scene("junk.png")).unwrap();
    let r = run(&["scene", "check", file.to_str().unwrap()]);
    assert!(!r.status.success());
    assert!(
        String::from_utf8_lossy(&r.stderr).contains("PNG or JPEG"),
        "{}",
        String::from_utf8_lossy(&r.stderr)
    );
}

/// #77: a minified base colour is filtered in linear light, so a moving camera
/// shimmers less and the texture keeps its known average instead of darkening.
#[test]
fn linear_light_mips_reduce_minified_shimmer() {
    let t = Temp::new("shimmer");
    let glb = t.0.join("shimmer.glb");
    let build = run(&[
        "scene",
        "build",
        "examples/procedural/texture-shimmer.json",
        "--output",
        glb.to_str().unwrap(),
    ]);
    assert!(
        build.status.success(),
        "{}",
        String::from_utf8_lossy(&build.stderr)
    );
    let lights = t.0.join("lights.json");
    fs::write(
        &lights,
        r#"{"formats":[{"camera":{"name":"camera"},"area_lights_and_proxies":[]}]}"#,
    )
    .unwrap();
    let shot = |frame: u32, level0: bool| -> (usize, usize, Vec<[u8; 4]>) {
        let out = t
            .0
            .join(format!("{}-{frame}.png", if level0 { "level0" } else { "mips" }));
        let mut cmd = Command::new(BIN);
        cmd.args([
            "render",
            glb.to_str().unwrap(),
            "--output",
            out.to_str().unwrap(),
            "--frame",
            &frame.to_string(),
            "--fps",
            "8",
            "--size",
            "480x320",
            "--quality",
            "balanced",
            "--camera",
            "camera",
            "--lighting",
            lights.to_str().unwrap(),
            "--overwrite",
        ]);
        if level0 {
            cmd.env("TRAMAVELO_TEXTURE_LEVEL0", "1");
        }
        let r = cmd.output().unwrap();
        assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
        decode_png(&fs::read(out).unwrap())
    };
    // The textured prop sits left of centre, the flat-colour control right.
    let textured = (90, 90, 220, 240);
    let control = (262, 90, 392, 240);
    let mean = |(w, _, px): &(usize, usize, Vec<[u8; 4]>),
                (x0, y0, x1, y1): (usize, usize, usize, usize)|
     -> Vec<f64> {
        let mut sum = [0f64; 3];
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let p = px[y * w + x];
                for c in 0..3 {
                    sum[c] += f64::from(p[c]);
                }
                n += 1;
            }
        }
        sum.iter().map(|s| s / n as f64).collect()
    };
    let delta = |a: &(usize, usize, Vec<[u8; 4]>),
                 b: &(usize, usize, Vec<[u8; 4]>),
                 (x0, y0, x1, y1): (usize, usize, usize, usize)|
     -> f64 {
        let w = a.0;
        let mut sum = 0f64;
        let mut n = 0;
        for y in y0..y1 {
            for x in x0..x1 {
                let (p, q) = (a.2[y * w + x], b.2[y * w + x]);
                sum += (0..3)
                    .map(|c| (i32::from(p[c]) - i32::from(q[c])).abs())
                    .max()
                    .unwrap() as f64;
                n += 1;
            }
        }
        sum / n as f64
    };
    let frames = |level0: bool| -> Vec<(usize, usize, Vec<[u8; 4]>)> {
        (0..4).map(|f| shot(f, level0)).collect()
    };
    let shimmer = |f: &[(usize, usize, Vec<[u8; 4]>)]| -> f64 {
        (0..3).map(|i| delta(&f[i], &f[i + 1], textured)).sum::<f64>() / 3.
    };
    let mips = frames(false);
    let level0 = frames(true);
    let (filtered, unfiltered) = (shimmer(&mips), shimmer(&level0));
    assert!(
        filtered < unfiltered * 0.85,
        "filtering should cut the frame-to-frame change: {filtered:.2} against {unfiltered:.2}"
    );
    let still = (0..3)
        .map(|i| delta(&mips[i], &mips[i + 1], control))
        .sum::<f64>()
        / 3.;
    assert!(
        still < 1.5,
        "the flat control barely changes with the camera: {still:.2}"
    );
    // A minified colour keeps the texture's known average: the byte-averaged
    // chain lands several levels darker than the flat control.
    let textured_avg = mean(&mips[0], textured);
    let control_avg = mean(&mips[0], control);
    let offset = textured_avg
        .iter()
        .zip(&control_avg)
        .map(|(a, b)| (a - b).abs())
        .fold(0f64, f64::max);
    assert!(
        offset < 8.,
        "the minified colour stays near the flat control ({offset:.1} levels): {textured_avg:?} against {control_avg:?}"
    );
}

/// #74: a water surface fits the vessel profile, its waterline follows the fill
/// level, the ripple moves under a still camera and re-renders identically.
#[test]
fn water_surface_fits_the_vessel_and_ripples_deterministically() {
    let t = Temp::new("water");
    let build = |name: &str, text: &str| -> PathBuf {
        let src = t.0.join(format!("{name}.json"));
        fs::write(&src, text).unwrap();
        let glb = t.0.join(format!("{name}.glb"));
        let r = run(&[
            "scene",
            "build",
            src.to_str().unwrap(),
            "--output",
            glb.to_str().unwrap(),
        ]);
        assert!(
            r.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&r.stderr)
        );
        glb
    };
    let scene = fs::read_to_string("examples/procedural/water-vessel.json").unwrap();
    // Turn every ripple off, whatever amplitude the example carries today.
    let mut still = String::with_capacity(scene.len());
    let mut rest = scene.as_str();
    while let Some(at) = rest.find("\"amplitude\"") {
        let (head, tail) = rest.split_at(at + "\"amplitude\"".len());
        still.push_str(head);
        let mut end = tail.len();
        for (i, c) in tail.char_indices() {
            if c == ':' || c == ' ' || c == '\t' || c == '\n' {
                continue;
            }
            let start = i;
            for (j, d) in tail[start..].char_indices() {
                if !(d.is_ascii_digit() || d == '.' || d == '-') {
                    end = start + j;
                    break;
                }
            }
            break;
        }
        still.push_str(": 0.0");
        rest = &tail[end..];
    }
    still.push_str(rest);
    assert!(still != scene, "the fixture still carries a ripple amplitude");
    let glb = build("water", &scene);
    let still_glb = build("water-still", &still);
    let lights = t.0.join("lights.json");
    fs::write(
        &lights,
        r#"{"formats":[{"camera":{"name":"camera"},"area_lights_and_proxies":[]}]}"#,
    )
    .unwrap();
    let shot = |asset: &Path, frame: u32, name: &str| -> (usize, usize, Vec<[u8; 4]>) {
        let out = t.0.join(format!("{name}.png"));
        let r = run(&[
            "render",
            asset.to_str().unwrap(),
            "--output",
            out.to_str().unwrap(),
            "--frame",
            &frame.to_string(),
            "--fps",
            "24",
            "--size",
            "640x400",
            "--quality",
            "balanced",
            "--camera",
            "wide",
            "--lighting",
            lights.to_str().unwrap(),
            "--overwrite",
        ]);
        assert!(
            r.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&r.stderr)
        );
        decode_png(&fs::read(out).unwrap())
    };
    let first = shot(&glb, 0, "frame0");
    let later = shot(&glb, 6, "frame6");
    let again = shot(&glb, 0, "frame0-again");
    assert_eq!(first.2, again.2, "the same frame renders identically");
    assert_ne!(first.2, later.2, "the surface moves under a still camera");
    let quiet = shot(&still_glb, 6, "still6");
    let quiet0 = shot(&still_glb, 0, "still0");
    assert_eq!(
        quiet0.2, quiet.2,
        "amplitude 0 turns the ripple off without changing anything else"
    );
    // The water is the dark teal surface. Its widest row is the waterline, and
    // it has to rise from the low fill to the high one.
    let water_row =
        |(w, h, px): &(usize, usize, Vec<[u8; 4]>), x0: usize, x1: usize| -> Option<usize> {
            let teal = |p: [u8; 4]| {
                let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
                (40..140).contains(&g) && g > r + 20 && b > r + 10 && r < 100
            };
            let (mut best, mut row) = (0, None);
            for y in 0..*h {
                let n = (x0..x1).filter(|x| teal(px[y * w + x])).count();
                if n > best {
                    best = n;
                    row = Some(y);
                }
            }
            row
        };
    // Three vessels across the frame; the wide camera puts them at these bands.
    let bands = [(80, 180), (250, 390), (460, 560)];
    let rows: Vec<Option<usize>> = bands
        .iter()
        .map(|(a, b)| water_row(&first, *a, *b))
        .collect();
    assert!(
        rows.iter().all(|r| r.is_some()),
        "every vessel shows a water surface: {rows:?}"
    );
    let (low, mid, high) = (rows[0].unwrap(), rows[1].unwrap(), rows[2].unwrap());
    assert!(
        low > mid && mid > high,
        "the waterline rises with the fill: low {low}, middle {mid}, high {high}"
    );
}

#[test]
fn sailboat_hourglass_holds_its_beats() {
    let t = Temp::new("hourglass");
    let src = PathBuf::from("examples/procedural/sailboat-hourglass.json");
    let glb = t.0.join("hourglass.glb");
    let r = run(&[
        "scene",
        "build",
        src.to_str().unwrap(),
        "--output",
        glb.to_str().unwrap(),
    ]);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let lights = t.0.join("lights.json");
    fs::write(
        &lights,
        r#"{"formats":[{"camera":{"name":"camera"},"area_lights_and_proxies":[]}]}"#,
    )
    .unwrap();
    let shot = |frame: u32, camera: &str, name: &str| -> (usize, usize, Vec<[u8; 4]>) {
        let out = t.0.join(format!("{name}.png"));
        let r = run(&[
            "render",
            glb.to_str().unwrap(),
            "--output",
            out.to_str().unwrap(),
            "--frame",
            &frame.to_string(),
            "--fps",
            "24",
            "--size",
            "320x568",
            "--quality",
            "max",
            "--camera",
            camera,
            "--lighting",
            lights.to_str().unwrap(),
            "--overwrite",
        ]);
        assert!(
            r.status.success(),
            "{name}: {}",
            String::from_utf8_lossy(&r.stderr)
        );
        decode_png(&fs::read(out).unwrap())
    };
    let opening = shot(24, "opening", "opening");
    let close = shot(78, "close", "close");
    let turn = shot(144, "opening", "turn");
    let back = shot(216, "opening", "back");
    let again = shot(144, "opening", "turn-again");
    assert_eq!(turn.2, again.2, "the same frame renders identically");
    assert_ne!(opening.2, turn.2, "the water rises between the opening and the turn");
    assert_ne!(turn.2, back.2, "the boat turns between the middle and the end");
    let waterline = |(w, h, px): &(usize, usize, Vec<[u8; 4]>)| -> usize {
        let teal = |p: [u8; 4]| {
            let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
            (30..130).contains(&g) && g > r + 15 && b > r + 10 && r < 90
        };
        (0..*h)
            .find(|y| (w / 3..w * 2 / 3).filter(|x| teal(px[y * w + x])).count() > w / 6)
            .unwrap_or(usize::MAX)
    };
    let (low, high) = (waterline(&opening), waterline(&turn));
    assert!(low != usize::MAX && high != usize::MAX, "both beats show water");
    assert!(low > high, "the waterline is lower in the opening: {low} vs {high}");
    let (cw, ch, cpx) = &close;
    let mut red = 0;
    for y in 0..*ch {
        for x in 0..*cw {
            let p = cpx[y * cw + x];
            let (r, g, b) = (i32::from(p[0]), i32::from(p[1]), i32::from(p[2]));
            // The hull reads as dark red through the glass: red well clear of
            // green and blue, but dimmer than the raw material colour.
            if r > 45 && r > g + 15 && r > b + 15 {
                red += 1;
            }
        }
    }
    assert!(red > 120, "the close-up shows the hull, {red} red pixels");
}

#[test]
fn an_extruded_outline_builds_a_flat_sail() {
    let t = Temp::new("extrude");
    let project = |profile: &str, name: &str| -> PathBuf {
        let path = t.0.join(name);
        fs::write(
            &path,
            format!(
                r#"{{"schema":1,
                    "materials":{{"sail":{{"base_color":[0.9,0.9,0.88],"roughness":0.8}}}},
                    "nodes":[
                        {{"id":"sail","primitive":{{"shape":"extrude","material":"sail","depth":0.01,"profile":{profile}}}}},
                        {{"id":"camera","translation":[0,0.4,2.4],"camera":{{"look_at":[0,0.4,0],"vertical_fov_deg":34}}}}
                    ]}}"#
            ),
        )
        .unwrap();
        path
    };
    let glb = t.0.join("sail.glb");
    let good = project("[[0,0],[1,0],[0,1]]", "sail.json");
    let r = run(&[
        "scene",
        "build",
        good.to_str().unwrap(),
        "--output",
        glb.to_str().unwrap(),
    ]);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    assert!(glb.exists(), "the extruded sail produced a GLB");

    let clockwise = project("[[0,0],[0,1],[1,0]]", "clockwise.json");
    let r = run(&[
        "scene",
        "build",
        clockwise.to_str().unwrap(),
        "--output",
        t.0.join("clockwise.glb").to_str().unwrap(),
    ]);
    assert!(!r.status.success(), "a clockwise outline is rejected");
    let stderr = String::from_utf8_lossy(&r.stderr);
    assert!(
        stderr.contains("counter-clockwise"),
        "the error names the winding: {stderr}"
    );

    let concave = project("[[0,0],[1,0],[0.5,0.3],[1,1],[0,1]]", "concave.json");
    let r = run(&[
        "scene",
        "build",
        concave.to_str().unwrap(),
        "--output",
        t.0.join("concave.glb").to_str().unwrap(),
    ]);
    assert!(!r.status.success(), "a concave outline is rejected");
    assert!(
        String::from_utf8_lossy(&r.stderr).contains("convex"),
        "the error asks for a convex outline"
    );
}

#[test]
fn a_component_instanced_at_another_scale_and_flipped_renders_mirrored() {
    let t = Temp::new("components");
    let scene = t.0.join("components.json");
    let built = std::process::Command::new("python3")
        .arg("examples/motion/build-components.py")
        .arg(&scene)
        .output();
    let built = match built {
        Ok(out) => out,
        Err(_) => {
            eprintln!("python3 is not installed; skipping the builder example");
            return;
        }
    };
    assert!(
        built.status.success(),
        "{}",
        String::from_utf8_lossy(&built.stderr)
    );
    let check = run(&["motion", scene.to_str().unwrap(), "--check"]);
    assert!(
        check.status.success(),
        "{}",
        String::from_utf8_lossy(&check.stderr)
    );
    let png = t.0.join("components.png");
    let r = run(&[
        "motion",
        scene.to_str().unwrap(),
        "--frame",
        "0",
        "--output",
        png.to_str().unwrap(),
    ]);
    assert!(r.status.success(), "{}", String::from_utf8_lossy(&r.stderr));
    let (w, h, px) = decode_png(&fs::read(&png).unwrap());
    let red = |x: usize, y: usize| {
        let p = px[y * w + x];
        p[0] > 140 && p[1] < 90 && p[2] < 90
    };
    let count = |x0: usize, x1: usize| -> usize {
        let mut n = 0;
        for y in 0..h {
            for x in x0..x1 {
                if red(x, y) {
                    n += 1;
                }
            }
        }
        n
    };
    // The plain instance sits at x = 200 with its block on the leading edge.
    assert!(
        count(100, 165) > 200,
        "the plain instance shows its block on the left"
    );
    assert_eq!(count(240, 300), 0, "and nothing on its right edge");
    // The flipped instance at x = 600, at 0.6 scale, puts the block on the right.
    assert!(
        count(618, 668) > 80,
        "the flipped instance shows its block on the right"
    );
    assert_eq!(count(540, 600), 0, "and nothing on its left edge");
}

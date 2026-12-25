use serde_json::Value;
use std::{
    collections::BTreeMap,
    env, fs,
    io::BufReader,
    path::{Path, PathBuf},
    process::Command,
    time::{SystemTime, UNIX_EPOCH},
};

const BIN: &str = env!("CARGO_BIN_EXE_tramavelo");

fn fixture_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/golden")
}

fn scratch(label: &str) -> PathBuf {
    let root = env::var_os("TRAMAVELO_GOLDEN_ARTIFACTS")
        .map(PathBuf::from)
        .unwrap_or_else(env::temp_dir);
    fs::create_dir_all(&root).unwrap();
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = root.canonicalize().unwrap().join(format!(
        "tramavelo-golden-{label}-{}-{stamp}",
        std::process::id()
    ));
    fs::create_dir(&dir).unwrap();
    dir
}

fn manifest(root: &Path) -> Value {
    let value: Value =
        serde_json::from_reader(fs::File::open(root.join("manifest.json")).unwrap()).unwrap();
    assert_eq!(value["schema"], 1);
    value
}

fn args(v: &Value) -> impl Iterator<Item = &str> {
    v.as_array().unwrap().iter().map(|x| x.as_str().unwrap())
}

#[derive(Debug, PartialEq, Eq)]
struct Rgb {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl Rgb {
    fn read(path: &Path) -> Self {
        let file = fs::File::open(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let mut dec = png::Decoder::new(BufReader::new(file));
        dec.set_transformations(png::Transformations::normalize_to_color8());
        let mut reader = dec.read_info().unwrap();
        let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
        let f = reader.next_frame(&mut bytes).unwrap();
        assert_eq!(f.bit_depth, png::BitDepth::Eight);
        let data = match f.color_type {
            png::ColorType::Rgb => bytes[..f.buffer_size()].to_vec(),
            png::ColorType::Rgba => bytes[..f.buffer_size()]
                .chunks_exact(4)
                .flat_map(|p| [p[0], p[1], p[2]])
                .collect(),
            other => panic!("expected RGB PNG at {}, got {other:?}", path.display()),
        };
        Self {
            width: f.width,
            height: f.height,
            data,
        }
    }
    fn pixel(&self, x: usize, y: usize) -> [u8; 3] {
        let offset = 3 * (y * self.width as usize + x);
        self.data[offset..offset + 3].try_into().unwrap()
    }
}

fn compare(expected: &Path, actual: &Path, failed: &Path) -> Result<(), String> {
    let a = Rgb::read(expected);
    let b = Rgb::read(actual);
    if a == b {
        return Ok(());
    }
    fs::create_dir_all(failed).unwrap();
    fs::copy(expected, failed.join("expected.png")).unwrap();
    fs::copy(actual, failed.join("actual.png")).unwrap();
    if (a.width, a.height) != (b.width, b.height) {
        let strip: Vec<_> = (0..(a.width * a.height))
            .flat_map(|_| [255, 0, 255])
            .collect();
        tramavelo::render::save(
            &failed.join("diff.png"),
            a.width as usize,
            a.height as usize,
            &strip,
        )
        .unwrap();
        return Err(format!(
            "dimensions {}x{} vs {}x{}; diff is magenta because images do not align; artifacts {}",
            a.width,
            a.height,
            b.width,
            b.height,
            failed.display()
        ));
    }
    let mut changed = 0;
    let mut max_delta = 0;
    let heat: Vec<_> = a
        .data
        .chunks_exact(3)
        .zip(b.data.chunks_exact(3))
        .flat_map(|(p, q)| {
            let delta = p.iter().zip(q).map(|(x, y)| x.abs_diff(*y)).max().unwrap();
            changed += usize::from(delta != 0);
            max_delta = max_delta.max(delta);
            if delta != 0 {
                [255, 255 - delta.saturating_mul(4), 255]
            } else {
                [0, 0, 0]
            }
        })
        .collect();
    tramavelo::render::save(
        &failed.join("diff.png"),
        a.width as usize,
        a.height as usize,
        &heat,
    )
    .unwrap();
    Err(format!(
        "{changed} changed pixels, max channel delta {max_delta}; artifacts {}",
        failed.display()
    ))
}

fn supported(backend: &str) -> bool {
    if matches!(backend, "reference" | "auto") {
        return true;
    }
    #[cfg(target_arch = "x86_64")]
    {
        match backend {
            "avx2" => std::arch::is_x86_feature_detected!("avx2"),
            "avx512" => {
                std::arch::is_x86_feature_detected!("avx2")
                    && std::arch::is_x86_feature_detected!("avx512f")
                    && std::arch::is_x86_feature_detected!("avx512dq")
            }
            _ => false,
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        backend == "neon" && std::arch::is_aarch64_feature_detected!("neon")
    }
    #[cfg(not(any(target_arch = "x86_64", target_arch = "aarch64")))]
    {
        false
    }
}

fn expected_auto() -> &'static str {
    ["avx512", "avx2", "neon", "reference"]
        .into_iter()
        .find(|b| supported(b))
        .unwrap()
}

fn goldens(backend: &str) {
    assert!(
        supported(backend),
        "backend {backend} unavailable; do not explicitly select this test on unsupported hardware"
    );
    let root = fixture_root();
    let m = manifest(&root);
    let work = scratch(backend);
    let mut errors = Vec::new();
    let mut images = BTreeMap::new();
    for case in m["cases"].as_array().unwrap() {
        let id = case["id"].as_str().unwrap();
        let seconds = case["seconds"].as_f64().unwrap();
        let golden = case["golden"].as_str().unwrap_or(id);
        let expected = root.join("expected").join(format!("{golden}.png"));
        let actual = work.join(format!("{id}.png"));
        let failure = work.join(id);
        let output = Command::new(BIN)
            .current_dir(&root)
            .arg("render")
            .arg(root.join("scenes").join(case["scene"].as_str().unwrap()))
            .args(args(&m["common_args"]))
            .args(args(&case["args"]))
            .args(["--backend", backend, "--profile", "--overwrite", "--output"])
            .arg(&actual)
            .output()
            .unwrap();
        let stderr = String::from_utf8_lossy(&output.stderr);
        let tag = format!("{id} @ {seconds}s ({backend})");
        if !output.status.success() {
            fs::create_dir_all(&failure).unwrap();
            fs::copy(&expected, failure.join("expected.png")).unwrap();
            fs::write(failure.join("render.stderr.txt"), &output.stderr).unwrap();
            errors.push(format!("{tag}: render failed: {stderr}"));
            continue;
        }
        let json: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(
            json["timings"][0]["sample_time"].as_f64(),
            Some(seconds),
            "{tag}"
        );
        assert_eq!(json["backend_requested"], backend, "{tag}");
        let selected = if backend == "auto" {
            expected_auto()
        } else {
            backend
        };
        assert_eq!(json["backend_selected"], selected, "{tag}");
        let visibility = match selected {
            "avx2" | "avx512" => "avx2",
            "neon" => "neon",
            _ => "scalar",
        };
        let shading = json["timings"][0]["shading_backend"].as_str().unwrap();
        assert_eq!(
            json["timings"][0]["visibility_backend"], visibility,
            "{tag}"
        );
        assert_eq!(
            json["visibility_backends"],
            serde_json::json!([visibility]),
            "{tag}"
        );
        assert_eq!(
            json["shading_backends"],
            serde_json::json!([shading]),
            "{tag}"
        );
        let effective = stderr
            .lines()
            .find(|x| x.starts_with("profile_backend "))
            .unwrap_or("profile backend missing");
        assert_eq!(
            effective,
            format!("profile_backend visibility={visibility} shading={shading}"),
            "{tag}"
        );
        println!("{tag}: {effective}");
        if matches!(selected, "reference" | "neon") {
            assert_eq!(shading, "scalar", "{tag}");
        } else if matches!(id, "shadow-cast" | "normals-uv" | "alpha-mask") {
            assert!(
                shading.starts_with(selected),
                "{tag}: silently fell back: {effective}"
            );
        }
        match compare(&expected, &actual, &failure) {
            Ok(()) => {
                images.insert(id, Rgb::read(&actual));
            }
            Err(error) => errors.push(format!("{tag}: {error}")),
        }
    }
    assert!(
        errors.is_empty(),
        "{}\n{}",
        work.display(),
        errors.join("\n")
    );
    assert_eq!(
        images["shadow-lit-only"],
        images["shadow-per-light-disabled"]
    );
    assert_ne!(
        images["shadow-lit-only"].pixel(60, 60),
        images["shadow-cast"].pixel(60, 60)
    );
    assert_eq!(
        images["shadow-lit-only"].pixel(20, 20),
        images["shadow-cast"].pixel(20, 20)
    );
    let depth = &images["depth-clipping"];
    let [r, g, b] = depth.pixel(42, 48);
    assert!(r > g && r > b, "middle red occluder must be visible");
    let [r, g, b] = depth.pixel(18, 39);
    assert!(g > r && g > b, "near-clipped triangle must survive");
    let [r, g, b] = depth.pixel(20, 66);
    assert!(b > r && b > g, "far-clipped triangle must survive");
    assert_eq!(images["skin-mid"], images["skin-mid-repeat"]);
    assert_ne!(images["skin-start"], images["skin-mid"]);
    assert_ne!(images["skin-mid"], images["skin-end"]);
    assert_ne!(images["skin-start"], images["skin-end"]);
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn scalar_matches_golden() {
    goldens("reference");
}
#[test]
fn auto_matches_golden() {
    goldens("auto");
}
#[test]
#[ignore = "requires AArch64 NEON; CI runs explicitly on capable hosts"]
fn neon_matches_golden() {
    goldens("neon");
}
#[test]
#[ignore = "requires AVX2; CI runs explicitly on capable hosts"]
fn avx2_matches_golden() {
    goldens("avx2");
}
#[test]
#[ignore = "requires AVX-512F/DQ; CI runs explicitly on capable hosts"]
fn avx512_matches_golden() {
    goldens("avx512");
}

fn render_blend(root: &Path, work: &Path, scene: &str, frame: &str, backend: &str) -> Rgb {
    let path = root.join("scenes").join(scene);
    let dest = work.join(format!("{scene}-{frame}-{backend}.png"));
    let output = Command::new(BIN)
        .arg("render")
        .arg(&path)
        .args([
            "--camera",
            "GoldenCamera",
            "--size",
            "80x80",
            "--threads",
            "1",
            "--exposure",
            "1",
            "--quality",
            "max",
            "--shadows",
            "0",
            "--fps",
            "4",
            "--frame",
            frame,
            "--backend",
            backend,
            "--profile",
            "--overwrite",
            "--output",
        ])
        .arg(&dest)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(String::from_utf8_lossy(&output.stderr)
        .contains("profile_transparency visibility=scalar shading=scalar"));
    Rgb::read(&dest)
}

fn linear_to_byte(x: f32) -> u8 {
    // Fixture emissions stay below the knee of the display curve. Only sRGB applies.
    assert!(x <= 0.67);
    let s = if x <= 0.0031308 {
        12.92 * x
    } else {
        1.055 * x.powf(1. / 2.4) - 0.055
    };
    (255. * s + 0.5) as u8
}
fn over(src: [f32; 3], dst: [f32; 3], alpha: f32) -> [f32; 3] {
    std::array::from_fn(|n| src[n] * alpha + dst[n] * (1. - alpha))
}

#[test]
fn blend_composites_per_sample_in_linear_light() {
    let root = fixture_root();
    let validate = Command::new(BIN)
        .arg("validate")
        .arg(root.join("scenes/blend-layers.glb"))
        .args(["--format", "json"])
        .output()
        .unwrap();
    assert!(
        validate.status.success(),
        "{}",
        String::from_utf8_lossy(&validate.stderr)
    );
    let report: Value = serde_json::from_slice(&validate.stdout).unwrap();
    assert!(report["diagnostics"]
        .as_array()
        .unwrap()
        .iter()
        .any(|d| d["code"] == "blend_shadow_limit"));
    let work = scratch("blend-equations");
    let first = render_blend(&root, &work, "blend-layers.glb", "0", "reference");
    let last = render_blend(&root, &work, "blend-layers.glb", "4", "reference");
    let cut = render_blend(&root, &work, "blend-intersecting.glb", "0", "reference");
    let base = [0.035, 0.050, 0.080];
    let red = [0.64, 0.03, 0.04];
    let green = [0.02, 0.62, 0.05];
    let blue = [0.03, 0.05, 0.62];
    let green_over = over(green, base, 0.4);
    assert_eq!(first.pixel(3, 3), base.map(linear_to_byte));
    assert_eq!(first.pixel(27, 34), green_over.map(linear_to_byte));
    assert_eq!(
        first.pixel(45, 37),
        over(red, green_over, 0.4).map(linear_to_byte)
    );
    assert_eq!(last.pixel(45, 37), green_over.map(linear_to_byte));
    assert_eq!(
        cut.pixel(23, 45),
        over(red, over(green, base, 0.5), 0.5).map(linear_to_byte)
    );
    assert_eq!(
        cut.pixel(57, 45),
        over(green, over(red, base, 0.5), 0.5).map(linear_to_byte)
    );
    assert_eq!(cut.pixel(24, 20), base.map(linear_to_byte));
    assert_eq!(cut.pixel(52, 20), over(blue, base, 0.6).map(linear_to_byte));
    let checker = render_blend(&root, &work, "alpha-blend-checker.glb", "0", "reference");
    assert_ne!(checker.pixel(24, 24), checker.pixel(56, 24));
    for backend in ["auto", "avx2", "avx512", "neon"] {
        if !supported(backend) {
            continue;
        }
        assert_eq!(
            first,
            render_blend(&root, &work, "blend-layers.glb", "0", backend),
            "{backend}"
        );
        assert_eq!(
            cut,
            render_blend(&root, &work, "blend-intersecting.glb", "0", backend),
            "{backend}"
        );
    }
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn changed_pixel_fails_and_writes_diff() {
    let work = scratch("check-mismatch");
    let expected = work.join("a.png");
    let actual = work.join("b.png");
    let failed = work.join("failure");
    tramavelo::render::save(&expected, 2, 1, &[5, 20, 90, 0, 0, 0]).unwrap();
    tramavelo::render::save(&actual, 2, 1, &[6, 20, 90, 0, 0, 0]).unwrap();
    let error = compare(&expected, &actual, &failed).unwrap_err();
    assert!(error.contains("1 changed pixels, max channel delta 1"));
    assert_eq!(
        Rgb::read(&failed.join("expected.png")).pixel(0, 0),
        [5, 20, 90]
    );
    assert_eq!(
        Rgb::read(&failed.join("actual.png")).pixel(0, 0),
        [6, 20, 90]
    );
    assert_eq!(
        Rgb::read(&failed.join("diff.png")).pixel(0, 0),
        [255, 251, 255]
    );
    assert_eq!(Rgb::read(&failed.join("diff.png")).pixel(1, 0), [0, 0, 0]);
    fs::remove_dir_all(work).unwrap();
}

#[test]
fn cpu_device_is_the_default_and_gpu_flags_are_explicit() {
    let root = fixture_root();
    let invoke = |options: &[&str]| {
        Command::new(BIN)
            .current_dir(&root)
            .args([
                "bench",
                "scenes/depth-clipping.glb",
                "--camera",
                "GoldenCamera",
                "--rest",
                "--frame",
                "0",
                "--size",
                "48x48",
                "--threads",
                "1",
                "--warmup",
                "0",
                "--repeat",
                "1",
                "--format",
                "json",
            ])
            .args(options)
            .output()
            .unwrap()
    };
    for args in [&[][..], &["--device", "cpu"][..]] {
        let output = invoke(args);
        assert!(output.status.success(), "{:?}", output);
        let report: Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(report["device_requested"], "cpu");
        assert!(report["gpu_adapter"].is_null());
        assert_eq!(report["timings"][0]["gpu_tiles"], 0);
    }
    let reject = |args: &[&str], msg: &str| {
        let output = invoke(args);
        assert!(!output.status.success(), "{args:?}");
        let err = String::from_utf8_lossy(&output.stderr);
        assert!(err.contains(msg), "{err}");
    };
    reject(&["--gpu-software"], "requires --device gpu");
    reject(
        &["--device", "gpu", "--backend", "auto"],
        "selects a CPU path",
    );
    reject(&["--device", "gpu", "--jobs", "2"], "requires --jobs 1");
    #[cfg(not(feature = "gpu"))]
    reject(&["--device", "gpu"], "GPU support was not built");
}

#[cfg(feature = "gpu")]
#[test]
#[ignore = "set the Vulkan ICD to Mesa lavapipe and run explicitly"]
fn vulkan_software_matches_reference() {
    let root = fixture_root();
    let work = scratch("vulkan-software");
    let invoke = |scene: &str, output: &Path, options: &[&str], gpu: &[&str]| {
        Command::new(BIN)
            .current_dir(&root)
            .arg("render")
            .arg(scene)
            .args([
                "--camera",
                "GoldenCamera",
                "--threads",
                "1",
                "--exposure",
                "1",
                "--format",
                "json",
                "--fps",
                "4",
                "--output",
            ])
            .arg(output)
            .args(options)
            .args(gpu)
            .output()
            .unwrap()
    };
    let success = |out: std::process::Output| -> Value {
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    };
    let software = ["--device", "gpu", "--gpu-software"];
    let depth = "scenes/depth-clipping.glb";
    let cases: [(&str, &[&str]); 7] = [
        (
            depth,
            &[
                "--rest",
                "--frame",
                "0",
                "--shadows",
                "0",
                "--size",
                "137x137",
                "--coverage-samples",
                "4",
            ],
        ),
        (
            depth,
            &[
                "--rest",
                "--frame",
                "0",
                "--shadows",
                "0",
                "--size",
                "80x80",
                "--coverage-samples",
                "9",
            ],
        ),
        (
            depth,
            &[
                "--rest",
                "--frame",
                "0",
                "--shadows",
                "0",
                "--size",
                "80x80",
                "--coverage-samples",
                "25",
            ],
        ),
        (
            "scenes/alpha-mask.glb",
            &[
                "--rest",
                "--frame",
                "0",
                "--shadows",
                "0",
                "--size",
                "80x80",
                "--lighting",
                "scenes/key.lights.json",
            ],
        ),
        (
            "scenes/shadow.glb",
            &[
                "--rest",
                "--frame",
                "0",
                "--shadows",
                "4",
                "--size",
                "80x80",
                "--lighting",
                "scenes/key.lights.json",
            ],
        ),
        (
            "scenes/skinning.glb",
            &[
                "--clip",
                "Bend",
                "--frame",
                "2",
                "--shadows",
                "0",
                "--size",
                "80x80",
            ],
        ),
        (
            "scenes/blend-layers.glb",
            &["--frame", "0", "--shadows", "0", "--size", "80x80"],
        ),
    ];
    for (i, (scene, options)) in cases.iter().enumerate() {
        let cpu = work.join(format!("{i}-cpu.png"));
        let gpu = work.join(format!("{i}-gpu.png"));
        success(invoke(scene, &cpu, options, &[]));
        let report = success(invoke(scene, &gpu, options, &software));
        let row = &report["timings"][0];
        assert_eq!(report["gpu_adapter"]["device_type"], "Cpu");
        assert_eq!(report["gpu_adapter"]["software"], true);
        assert_eq!(row["shading_backend"], "scalar");
        if i == 3 {
            assert!(row["mask_cpu_tiles"].as_u64().unwrap() > 0, "{row}");
        } else {
            assert_eq!(row["visibility_backend"], "gpu-vulkan", "{row}");
            assert!(row["gpu_tiles"].as_u64().unwrap() > 0, "{row}");
        }
        if i == 0 {
            // The partial-edge viewport exercises more than one Vulkan dispatch.
            assert!(row["gpu_tiles"].as_u64().unwrap() > 16);
        }
        if i == 6 {
            assert_eq!(row["transparency_backend"], "scalar");
        }
        compare(&cpu, &gpu, &work.join(format!("diff-{i}")))
            .unwrap_or_else(|e| panic!("{scene} ({options:?}): {e}"));
    }
    let out = invoke(
        depth,
        &work.join("no-fallback.png"),
        cases[0].1,
        &["--device", "gpu"],
    );
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("no Vulkan GPU adapter found"));
    let sequence = work.join("sequence");
    let opts = [
        "--rest",
        "--frames",
        "0..=1",
        "--size",
        "80x80",
        "--manifest",
    ];
    let begun = success(invoke(depth, &sequence, &opts, &software));
    assert_eq!(begun["rendered_frames"], 2);
    let resume = ["--rest", "--frames", "0..=1", "--size", "80x80", "--resume"];
    let continued = success(invoke(depth, &sequence, &resume, &software));
    assert_eq!(continued["reused_frames"], 2);
    let mix = invoke(depth, &sequence, &resume, &["--device", "cpu"]);
    assert!(!mix.status.success());
    assert!(String::from_utf8_lossy(&mix.stderr).contains("settings"));
    fs::remove_dir_all(work).unwrap();
}

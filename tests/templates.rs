use serde_json::{json, Value};
use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

const CUSTOM: &str = include_str!("../examples/templates/custom-signal-card.json");
const THUMB: &[u8] = include_bytes!("../examples/templates/assets/choice-a.png");
static NEXT: AtomicUsize = AtomicUsize::new(0);
struct Work(PathBuf);
impl Work {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!(
            "tramavelo-templates-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }
    fn cmd(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_tramavelo"))
            .env_clear()
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
    fn put(&self, name: &str, bytes: impl AsRef<[u8]>) {
        let p = self.0.join(name);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, bytes).unwrap();
    }
    fn read(&self, name: &str) -> Vec<u8> {
        fs::read(self.0.join(name)).unwrap()
    }
    fn exists(&self, name: &str) -> bool {
        self.0.join(name).exists()
    }
    fn image(&self, name: &str, w: u32, h: u32) -> Vec<u8> {
        let p = imgdec::open(self.0.join(name)).unwrap().to_rgb8();
        assert_eq!(p.dimensions(), (w, h));
        p.into_raw()
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn success(o: Output) -> Output {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    o
}
fn data(o: Output) -> Value {
    serde_json::from_slice(&success(o).stdout).unwrap()
}
fn failed(o: Output, reason: &str) {
    let err = String::from_utf8_lossy(&o.stderr);
    assert!(
        !o.status.success() && err.contains(reason),
        "expected {reason:?}, got {err:?}"
    );
}
fn contains(bytes: &[u8], s: &str) -> bool {
    String::from_utf8_lossy(bytes).contains(s)
}

#[test]
fn every_built_in_is_available_in_a_new_directory_and_has_renderable_output() {
    let w = Work::new();
    let catalog = data(w.cmd(&["templates", "list", "--format", "json"]));
    let ids = catalog["templates"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["id"].as_str().unwrap())
        .collect::<Vec<_>>();
    assert_eq!(
        ids,
        [
            "curiosity",
            "story-beats",
            "interactive-series",
            "showcase-3d",
            "title-transition"
        ]
    );
    for &id in &ids {
        let r = data(w.cmd(&[
            "templates",
            "create",
            id,
            "--output",
            id,
            "--format",
            "json",
        ]));
        assert_eq!(r["origin"], "built_in");
        assert_eq!(r["id"], id);
    }
    success(w.cmd(&[
        "motion",
        "curiosity/project.json",
        "--frame",
        "83",
        "--output",
        "curiosity.png",
    ]));
    w.image("curiosity.png", 360, 640);
    success(w.cmd(&[
        "motion",
        "interactive-series/cover.json",
        "--frame",
        "0",
        "--output",
        "cover.png",
    ]));
    w.image("cover.png", 360, 640);
    success(w.cmd(&[
        "timeline",
        "preview",
        "title-transition/project.json",
        "--frame",
        "42",
        "--output",
        "start.png",
    ]));
    success(w.cmd(&[
        "timeline",
        "preview",
        "title-transition/project.json",
        "--frame",
        "60",
        "--output",
        "end.png",
    ]));
    assert_ne!(w.image("start.png", 320, 180), w.image("end.png", 320, 180));
    success(w.cmd(&[
        "scene",
        "build",
        "showcase-3d/scene.json",
        "--output",
        "showcase.glb",
    ]));
    success(w.cmd(&[
        "render",
        "showcase.glb",
        "--camera",
        "camera",
        "--clip",
        "Turn",
        "--frame",
        "24",
        "--fps",
        "24",
        "--quality",
        "preview",
        "--threads",
        "2",
        "--size",
        "160x96",
        "--output",
        "showcase.png",
    ]));
    w.image("showcase.png", 160, 96);
}

#[test]
fn series_outputs_cover_and_three_explicit_episode_states_with_local_assets() {
    let w = Work::new();
    let mut frames = Vec::new();
    for (state, winner, part) in [
        ("premiere", "none", 1),
        ("continuation", "b", 2),
        ("finale", "a", 3),
    ] {
        w.put("values.json",json!({"episode":state,"winner":winner,"part":part,"series":"LAS SEÑALES","accent":[128,225,198,255]}).to_string());
        let r = data(w.cmd(&[
            "templates",
            "create",
            "interactive-series",
            "--values",
            "values.json",
            "--output",
            state,
            "--format",
            "json",
        ]));
        assert_eq!(r["projects"].as_array().unwrap().len(), 2);
        assert!(
            w.exists(&format!("{state}/assets/choice-a.png"))
                && w.exists(&format!("{state}/assets/choice-b.png"))
        );
        let project = format!("{state}/project.json");
        assert!(contains(
            &w.read(&format!("{state}/cover.json")),
            &format!("PARTE {part}")
        ));
        assert!(contains(&w.read(&project), "LAS SEÑALES"));
        assert_eq!(
            contains(&w.read(&project), "GANÓ B"),
            state == "continuation"
        );
        assert_eq!(contains(&w.read(&project), "GANÓ A"), state == "finale");
        assert_eq!(
            contains(&w.read(&project), "¿QUÉ HACES?"),
            state != "finale"
        );
        assert_eq!(
            contains(&w.read(&project), "El silencio vuelve"),
            state == "finale"
        );
        let png = format!("{state}.png");
        success(w.cmd(&[
            "motion",
            &project,
            "--frame",
            if state == "continuation" { "12" } else { "238" },
            "--output",
            &png,
        ]));
        frames.push(w.image(&png, 360, 640));
    }
    assert_ne!(frames[0], frames[1]);
    assert_ne!(frames[0], frames[2]);
}

#[test]
fn custom_template_import_copies_local_assets_and_defaults_without_changing_the_source() {
    let w = Work::new();
    w.put("source/custom.json", CUSTOM);
    w.put("source/assets/choice-a.png", THUMB);
    data(w.cmd(&[
        "templates",
        "check",
        "source/custom.json",
        "--format",
        "json",
    ]));
    success(w.cmd(&[
        "templates",
        "import",
        "source/custom.json",
        "--catalog",
        "catalog",
    ]));
    let list = data(w.cmd(&[
        "templates",
        "list",
        "--catalog",
        "catalog",
        "--format",
        "json",
    ]));
    let custom = list["templates"].as_array().unwrap().last().unwrap();
    assert_eq!(custom["id"], "custom-signal-card");
    assert_eq!(custom["origin"], "imported");
    assert_eq!(custom["fields"]["title"]["default"], "RUIDO BLANCO");
    failed(
        w.cmd(&[
            "templates",
            "import",
            "source/custom.json",
            "--catalog",
            "catalog",
        ]),
        "already exists",
    );
    w.put(
        "values.json",
        json!({"title":"RADIO DE NOCHE","accent":[130,216,218,255]}).to_string(),
    );
    success(w.cmd(&[
        "templates",
        "create",
        "custom-signal-card",
        "--catalog",
        "catalog",
        "--values",
        "values.json",
        "--output",
        "new",
    ]));
    assert_eq!(w.read("source/custom.json"), CUSTOM.as_bytes());
    assert_eq!(w.read("source/assets/choice-a.png"), THUMB);
    assert_eq!(
        w.read("catalog/custom-signal-card/template.json"),
        CUSTOM.as_bytes()
    );
    assert_eq!(w.read("new/assets/choice-a.png"), THUMB);
    let rendered = w.read("new/project.json");
    assert!(contains(&rendered, "RADIO DE NOCHE"));
    assert!(!contains(&rendered, "$field"));
    failed(
        w.cmd(&[
            "templates",
            "create",
            "custom-signal-card",
            "--catalog",
            "catalog",
            "--output",
            "new",
        ]),
        "already exists",
    );
    assert_eq!(w.read("new/project.json"), rendered);
    success(w.cmd(&[
        "motion",
        "new/project.json",
        "--frame",
        "0",
        "--output",
        "new.png",
    ]));
    w.image("new.png", 360, 640);
}

#[test]
fn invalid_fields_assets_and_active_content_fail_before_project_or_import() {
    let w = Work::new();
    w.put("source/custom.json", CUSTOM);
    failed(
        w.cmd(&[
            "templates",
            "import",
            "source/custom.json",
            "--catalog",
            "catalog",
        ]),
        "template asset",
    );
    assert!(!w.exists("catalog"));
    w.put("source/assets/choice-a.png", THUMB);
    let reject = |spec: Value, reason: &str| {
        w.put("source/bad.json", spec.to_string());
        failed(w.cmd(&["templates", "check", "source/bad.json"]), reason);
        failed(
            w.cmd(&[
                "templates",
                "import",
                "source/bad.json",
                "--catalog",
                "catalog",
            ]),
            reason,
        );
        assert!(!w.exists("catalog"));
    };
    let parse = || serde_json::from_str::<Value>(CUSTOM).unwrap();
    let mut bad = parse();
    bad["assets"]["visual"] = json!("assets/../private.png");
    reject(bad, "project-local");
    let mut bad = parse();
    bad["script"] = json!("rejected");
    reject(bad, "unknown field `script`");
    let mut bad = parse();
    bad["projects"]["project.json"]["content"]["width"] = json!({"$unknown":1});
    reject(bad, "unsupported template marker");
    let mut bad = parse();
    bad["projects"]["project.json"]["content"]["width"] = json!({"$field":"missing"});
    reject(bad, "unknown $field");
    let mut bad = parse();
    bad["projects"]["project.json"]["content"]["width"] = json!(1);
    reject(bad, "outside dimension");
    let mut bad = parse();
    bad["projects"]["project.json"] = json!({"kind":"timeline","content":{"schema":1,"width":16,"height":16,"fps":24,"sources":{"x":{"kind":"mp4","path":"not-used.mp4"}},"clips":[{"source":"x","start":0,"count":1}]}});
    reject(bad, "local PNG picture sources only");
    for (data, reason) in [
        (json!({"episode":"unknown"}), "invalid value"),
        (json!({"part":0}), "invalid value"),
        (json!({"unsupported":true}), "unknown template field"),
        (json!({"accent":[256,0,0,255]}), "invalid value"),
    ] {
        w.put("values.json", data.to_string());
        failed(
            w.cmd(&[
                "templates",
                "create",
                "interactive-series",
                "--values",
                "values.json",
                "--output",
                "absent",
            ]),
            reason,
        );
        assert!(!w.exists("absent"));
    }
}

#[cfg(unix)]
#[test]
fn template_local_assets_cannot_follow_symlinks_outside_the_source() {
    let w = Work::new();
    w.put("source/custom.json", CUSTOM);
    w.put("outside/choice-a.png", THUMB);
    fs::create_dir(w.0.join("source/assets")).unwrap();
    std::os::unix::fs::symlink(
        Path::new("../../outside/choice-a.png"),
        w.0.join("source/assets/choice-a.png"),
    )
    .unwrap();
    failed(
        w.cmd(&[
            "templates",
            "import",
            "source/custom.json",
            "--catalog",
            "catalog",
        ]),
        "escapes the template directory",
    );
    assert!(!w.exists("catalog"));
}

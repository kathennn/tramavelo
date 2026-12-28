//! Gallery and project-local, data-only project templates.
mod spec;
use super::{procedural, sequence, timeline, Opt, Scratch, R};
use serde_json::{json, Value};
use spec::{ensure, read_limited, Artifact, Kind, Spec};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

const HELP: &str = "Experimental templates (local or built-in, no scripts or downloads)
  templates list [--catalog DIR] [--format json]
  templates check TEMPLATE.json [--values VALUES.json] [--format json]
  templates import TEMPLATE.json --catalog DIR [--format json]
  templates create ID --output NEW_PROJECT_DIR [--catalog DIR] [--values VALUES.json] [--format json]
See docs/templates.md.
";
const TEMPLATE: &str = "template.json";
const MAX_ASSET: u64 = 4 * 1024 * 1024;
const MAX_ASSETS: usize = 16 * 1024 * 1024;
struct Bundle {
    bytes: Vec<u8>,
    spec: Spec,
    assets: BTreeMap<String, Vec<u8>>,
}
const GALLERY: &[(&str, &[u8])] = &[
    (
        "curiosity",
        include_bytes!("../../examples/templates/curiosity.json"),
    ),
    (
        "story-beats",
        include_bytes!("../../examples/templates/story-beats.json"),
    ),
    (
        "interactive-series",
        include_bytes!("../../examples/templates/interactive-series.json"),
    ),
    (
        "showcase-3d",
        include_bytes!("../../examples/templates/showcase-3d.json"),
    ),
    (
        "title-transition",
        include_bytes!("../../examples/templates/title-transition.json"),
    ),
];
fn embedded(name: &str) -> Option<&'static [u8]> {
    match name {
        "assets/choice-a.png" => Some(include_bytes!(
            "../../examples/templates/assets/choice-a.png"
        )),
        "assets/choice-b.png" => Some(include_bytes!(
            "../../examples/templates/assets/choice-b.png"
        )),
        "assets/title-open.png" => Some(include_bytes!(
            "../../examples/templates/assets/title-open.png"
        )),
        "assets/title-close.png" => Some(include_bytes!(
            "../../examples/templates/assets/title-close.png"
        )),
        _ => None,
    }
}
fn gallery(id: &str) -> Option<&'static [u8]> {
    GALLERY
        .iter()
        .find_map(|&(key, bytes)| (key == id).then_some(bytes))
}
fn asset(source: &Path, relative: &str) -> R<Vec<u8>> {
    let candidate = source.join(relative);
    let disk =
        fs::canonicalize(&candidate).map_err(|e| format!("template asset {relative:?}: {e}"))?;
    ensure(
        disk.starts_with(source),
        format!("template asset {relative:?} escapes the template directory"),
    )?;
    read_limited(&disk, MAX_ASSET).map_err(|e| format!("template asset {relative:?}: {e}").into())
}
impl Bundle {
    fn open(path: &Path) -> R<Self> {
        let root = fs::canonicalize(parent(path))?;
        Self::load(read_limited(path, spec::MAX_INPUT)?, |p| asset(&root, p))
    }
    fn built(id: &str) -> R<Self> {
        let bytes = gallery(id).ok_or("unknown built-in template")?;
        let bundle = Self::load(bytes.to_vec(), |path| {
            embedded(path)
                .map(<[u8]>::to_vec)
                .ok_or_else(|| format!("missing embedded asset {path:?}").into())
        })?;
        ensure(
            bundle.spec.id == id,
            "built-in template ID does not match its gallery key",
        )?;
        Ok(bundle)
    }
    fn load(bytes: Vec<u8>, get: impl Fn(&str) -> R<Vec<u8>>) -> R<Self> {
        let spec = Spec::parse(&bytes)?;
        let mut assets = BTreeMap::new();
        let mut total = 0;
        for path in spec.assets.values() {
            if !assets.contains_key(path) {
                let data = get(path)?;
                total += data.len();
                ensure(total <= MAX_ASSETS, "template assets exceed 16 MiB total")?;
                assets.insert(path.clone(), data);
            }
        }
        Ok(Self {
            bytes,
            spec,
            assets,
        })
    }
    fn fill(&self, values: Option<&Path>, root: &Path) -> R<()> {
        let overrides = values
            .map(|p| {
                read_limited(p, 64 * 1024)
                    .and_then(|b| Ok(serde_json::from_slice::<BTreeMap<String, Value>>(&b)?))
            })
            .transpose()?
            .unwrap_or_default();
        let rendered = self.spec.render(&overrides)?;
        self.write_assets(root)?;
        for Artifact { name, kind, data } in rendered {
            let path = root.join(&name);
            write(&path, &data)?;
            validate_project(kind, &path).map_err(|e| format!("template output {name}: {e}"))?;
        }
        Ok(())
    }
    fn write_assets(&self, root: &Path) -> R<()> {
        for (path, bytes) in &self.assets {
            write(&root.join(path), bytes)?;
        }
        Ok(())
    }
}
fn validate_project(kind: Kind, path: &Path) -> R<()> {
    match kind {
        Kind::Motion => tramavelo::motion::Project::open(path)
            .and_then(|project| project.check_samples())
            .map_err(|e| e.to_string().into()),
        Kind::Scene => procedural::check_project(path),
        Kind::Timeline => timeline::check_template(path),
    }
}
fn parent(path: &Path) -> &Path {
    path.parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
}
fn write(path: &Path, data: &[u8]) -> R<()> {
    fs::create_dir_all(parent(path))?;
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)?
        .write_all(data)?;
    Ok(())
}
fn publish(stage: &Path, dest: &Path) -> R<()> {
    ensure(
        !sequence::exists(dest)?,
        "template destination already exists; choose a new directory",
    )?;
    fs::create_dir(dest)?;
    // Stage and destination live on the same filesystem. A fresh, reserved
    // destination prevents overwriting an existing project or catalog entry.
    let mut moved = Vec::new();
    let result = (|| -> R<()> {
        for entry in fs::read_dir(stage)? {
            let entry = entry?;
            let dst = dest.join(entry.file_name());
            ensure(
                !sequence::exists(&dst)?,
                "destination changed during template publication",
            )?;
            fs::rename(entry.path(), &dst)?;
            moved.push(dst);
        }
        Ok(())
    })();
    if result.is_err() {
        for item in moved {
            let _ = if item.is_dir() {
                fs::remove_dir_all(item)
            } else {
                fs::remove_file(item)
            };
        }
        let _ = fs::remove_dir(dest);
    }
    result
}
fn catalog_spec(root: &Path, id: &str) -> R<Spec> {
    let path = root.join(id);
    let canonical = fs::canonicalize(&path)?;
    ensure(
        canonical == path && canonical.is_dir(),
        "catalog template must be a direct local directory, not a symlink",
    )?;
    let file = path.join(TEMPLATE);
    ensure(
        fs::canonicalize(&file)? == file,
        "catalog JSON must be a direct local file, not a symlink",
    )?;
    let spec = Spec::parse(&read_limited(&file, spec::MAX_INPUT)?)?;
    ensure(spec.id == id, "catalog directory and template ID differ")?;
    Ok(spec)
}
fn inside(root: &Path, id: &str) -> R<PathBuf> {
    let root = fs::canonicalize(root)?;
    ensure(root.is_dir(), "template catalog is not a directory")?;
    catalog_spec(&root, id)?;
    Ok(root.join(id).join(TEMPLATE))
}

pub(super) fn run(args: &[String]) -> R<()> {
    let command = args.first().map(String::as_str).unwrap_or("help");
    if matches!(command, "help" | "--help" | "-h") {
        print!("{HELP}");
        return Ok(());
    }
    if command == "list" {
        let opt = Opt::parse(&args[1..], &["catalog", "format"], &[])?;
        let mut entries = GALLERY
            .iter()
            .map(|&(id, _)| Ok(Bundle::built(id)?.spec.describe("built_in")))
            .collect::<R<Vec<_>>>()?;
        if let Some(root) = opt.get("catalog") {
            let root = fs::canonicalize(root)?;
            let mut imported = BTreeMap::new();
            for entry in fs::read_dir(&root)? {
                let entry = entry?;
                let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
                    continue;
                };
                if !spec::id(&id)
                    || !entry.file_type()?.is_dir()
                    || !entry.path().join(TEMPLATE).exists()
                {
                    continue;
                }
                ensure(
                    imported.len() < 128,
                    "template catalog supports up to 128 imported templates",
                )?;
                ensure(
                    gallery(&id).is_none(),
                    format!("imported template {id:?} shadows a built-in ID"),
                )?;
                imported.insert(id.clone(), catalog_spec(&root, &id)?.describe("imported"));
            }
            entries.extend(imported.into_values());
        }
        if opt.json()? {
            println!("{}", json!({"schema":1,"templates":entries}));
        } else {
            for e in entries {
                println!(
                    "{} ({})  {}",
                    e["id"].as_str().unwrap(),
                    e["origin"].as_str().unwrap(),
                    e["description"].as_str().unwrap()
                );
            }
        }
        return Ok(());
    }
    let arg = args
        .get(1)
        .ok_or("templates expects an input JSON file or catalog ID; see templates help")?;
    let flags: &[&str] = match command {
        "check" => &["values", "format"],
        "import" => &["catalog", "format"],
        "create" => &["catalog", "values", "output", "format"],
        _ => return Err("expected templates list, check, import or create".into()),
    };
    let opt = Opt::parse(&args[2..], flags, &[])?;
    let as_json = opt.json()?;
    let (bundle, source) = if command == "create" {
        ensure(spec::id(arg), "invalid catalog template ID")?;
        if gallery(arg).is_some() {
            (Bundle::built(arg)?, "built_in")
        } else {
            let root = Path::new(
                opt.get("catalog")
                    .ok_or("unknown built-in template; pass --catalog for an imported template")?,
            );
            (Bundle::open(&inside(root, arg)?)?, "imported")
        }
    } else {
        (Bundle::open(Path::new(arg))?, "file")
    };
    let values = opt.get("values").map(Path::new);
    let mut report = bundle.spec.describe(source);
    match command {
        "check" => {
            let scratch = Scratch::new(&std::env::temp_dir(), "template-check")?;
            bundle.fill(values, &scratch.0)?;
        }
        "import" => {
            ensure(
                gallery(&bundle.spec.id).is_none(),
                "template ID is reserved by the built-in gallery",
            )?;
            let root = Path::new(
                opt.get("catalog")
                    .ok_or("templates import requires --catalog DIR")?,
            );
            let dst = root.join(&bundle.spec.id);
            ensure(
                !sequence::exists(&dst)?,
                "template ID already exists in this catalog",
            )?;
            let validation = Scratch::new(&std::env::temp_dir(), "template-check")?;
            bundle.fill(None, &validation.0)?;
            fs::create_dir_all(root)?;
            let staging = Scratch::new(root, "template-import")?;
            write(&staging.0.join(TEMPLATE), &bundle.bytes)?;
            bundle.write_assets(&staging.0)?;
            publish(&staging.0, &dst)?;
            report["catalog_path"] = json!(dst);
        }
        "create" => {
            let dst = Path::new(
                opt.get("output")
                    .ok_or("templates create requires --output NEW_PROJECT_DIR")?,
            );
            ensure(
                !sequence::exists(dst)?,
                "project destination already exists",
            )?;
            let staging = Scratch::new(parent(dst), "template-create")?;
            bundle.fill(values, &staging.0)?;
            publish(&staging.0, dst)?;
            report["output"] = json!(dst);
        }
        _ => unreachable!(),
    }
    if as_json {
        println!("{report}");
    } else {
        println!("Template {}: {command} succeeded", bundle.spec.id);
    }
    Ok(())
}

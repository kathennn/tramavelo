use super::{atomic, Opt, R};
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};
use tramavelo::{motion, presets};

const HELP: &str = "Experimental motion preset catalog
  presets list [--format json]
  presets expand SCENE.json --output NEW_SCENE.json
See docs/motion-presets.md.
";

pub(super) fn run(args: &[String]) -> R<()> {
    match args.first().map(String::as_str).unwrap_or("help") {
        "help" | "--help" | "-h" => print!("{HELP}"),
        "list" => {
            let o = Opt::parse(&args[1..], &["format"], &[])?;
            let doc = presets::catalog();
            if o.json()? {
                println!("{}", serde_json::to_string_pretty(&doc)?);
            } else {
                println!("Experimental preset catalog, schema 1");
                for (category, title) in [
                    ("motion_layers", "Motion layers"),
                    ("timeline_shots", "Timeline shots"),
                    ("transitions", "Timeline transitions"),
                ] {
                    let names: Vec<_> = doc[category]
                        .as_array()
                        .into_iter()
                        .flatten()
                        .filter_map(|v| v["name"].as_str())
                        .collect();
                    println!("{title}: {}", names.join(", "));
                }
            }
        }
        "expand" => {
            let input = PathBuf::from(args.get(1).ok_or("presets expand requires SCENE.json")?);
            let o = Opt::parse(&args[2..], &["output"], &[])?;
            let output = Path::new(
                o.get("output")
                    .ok_or("presets expand requires --output NEW_SCENE.json")?,
            );
            if output.extension().and_then(|s| s.to_str()) != Some("json") {
                return Err("expanded motion scene must use .json".into());
            }
            if super::sequence::exists(output)? {
                return Err("expanded scene output exists; choose a new filename".into());
            }
            fn folder(path: &Path) -> std::io::Result<PathBuf> {
                fs::canonicalize(
                    path.parent()
                        .filter(|p| !p.as_os_str().is_empty())
                        .unwrap_or(Path::new(".")),
                )
            }
            if folder(&input)? != folder(output)? {
                return Err(
                    "expanded scene must stay beside its source to preserve local asset paths"
                        .into(),
                );
            }
            let limit = 16 << 20;
            let file = fs::File::open(&input)?;
            let meta = file.metadata()?;
            if !meta.is_file() || meta.len() > limit {
                return Err("motion scene must be a regular file within 16 MiB".into());
            }
            let mut bytes = Vec::new();
            file.take(limit + 1).read_to_end(&mut bytes)?;
            if bytes.len() as u64 > limit {
                return Err("motion scene exceeds 16 MiB".into());
            }
            motion::Project::open(&input)
                .map_err(|e| e.to_string())?
                .check_samples()
                .map_err(|e| e.to_string())?;
            let mut scene: serde_json::Value = serde_json::from_slice(&bytes)?;
            motion::expand_presets(&mut scene).map_err(|e| e.to_string())?;
            let mut body = serde_json::to_vec_pretty(&scene)?;
            body.push(b'\n');
            atomic(output, false, |staged| {
                fs::write(staged, &body)?;
                motion::Project::open(staged).map_err(|e| e.to_string())?;
                Ok(())
            })?;
            println!(
                "Expanded named presets into editable keys: {}",
                output.display()
            );
        }
        other => return Err(format!("unknown presets action {other}; run presets help").into()),
    }
    Ok(())
}

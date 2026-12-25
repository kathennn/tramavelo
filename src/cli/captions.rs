mod align;

use super::{atomic, sequence, Opt, R};
use std::{fs, path::Path};
use tramavelo::motion::{convert_cues, FONT_LICENSE};

pub(super) fn run(args: &[String]) -> R<()> {
    match args.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => {
            println!("Experimental native captions\n  captions import INPUT.srt|vtt|json --output NEW_CUES.json\n  captions align SCRIPT.txt --audio NARRATION.wav --output NEW_CUES.json [--marks MARKS.json|--model MODEL.bin --language en|es]\n  captions font-license\nEdit cue JSON in your project, or reference the JSON file. See docs/captions.md.");
            return Ok(());
        }
        Some("font-license") if args.len() == 1 => {
            print!("{FONT_LICENSE}");
            return Ok(());
        }
        Some("align") => return align::run(&args[1..]),
        Some("import") => {}
        _ => return Err("unknown captions action or arguments; run captions help".into()),
    }
    let input = Path::new(args.get(1).ok_or("captions import expects an input file")?);
    let opt = Opt::parse(&args[2..], &["output"], &[])?;
    let output = Path::new(
        opt.get("output")
            .ok_or("captions import requires --output NEW_CUES.json")?,
    );
    if output.extension().and_then(|e| e.to_str()) != Some("json") {
        return Err("caption import output must use .json".into());
    }
    if sequence::exists(output)? {
        return Err("caption import output already exists; choose a new path".into());
    }
    let data = convert_cues(input).map_err(|e| format!("{}: {e}", input.display()))?;
    atomic(output, false, |tmp| Ok(fs::write(tmp, data)?))?;
    println!("Saved editable caption cues to {}", output.display());
    Ok(())
}

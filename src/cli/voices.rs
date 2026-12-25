use super::R;

const HELP: &str = "Experimental offline voices (Linux x86-64 and arm64)\n\
  voices list [--language en|en-US|es-ES] [--format json] [--data-dir DIR]\n\
  voices render PROJECT.json --output NEW_NARRATION.wav [--format json] [--data-dir DIR]\n\
  voices pack info|install|remove VOICE_ID [--data-dir DIR] [--format json]\n\
  voices license [VOICE_ID]\n\
See docs/offline-voices.md.\n";

pub(super) fn run(args: &[String]) -> R<()> {
    if matches!(
        args.first().map(String::as_str),
        None | Some("help" | "--help" | "-h")
    ) {
        print!("{HELP}");
        return Ok(());
    }
    #[cfg(tramavelo_pico)]
    return supported::run(args);
    #[cfg(not(tramavelo_pico))]
    Err("offline voices are not available on this platform; use Linux x86-64 or arm64".into())
}

#[cfg(tramavelo_pico)]
mod catalog;
#[cfg(tramavelo_pico)]
mod pico;
#[cfg(tramavelo_pico)]
mod supported {
    use super::{catalog, pico::Pico, R};
    use crate::cli::{atomic, sequence, Opt, Scratch};
    use serde::{Deserialize, Serialize};
    use sha2::{Digest, Sha256};
    use std::{fs::File, io::Read, path::Path};

    const RATE: u32 = 48_000;
    const MAX_OUTPUT: u64 = RATE as u64 * 15 * 60;
    const PROJECT_BYTES: u64 = 128 * 1024;

    pub(super) fn run(args: &[String]) -> R<()> {
        match args[0].as_str() {
            "list" => {
                let opt = Opt::parse(&args[1..], &["language", "format", "data-dir"], &[])?;
                let filter = opt.get("language");
                let root = catalog::data_root(opt.get("data-dir"));
                let rows = catalog::VOICES
                    .iter()
                    .filter(|v| {
                        filter.is_none_or(|f| {
                            v.language.eq_ignore_ascii_case(f)
                                || (f.len() == 2 && v.language[..2].eq_ignore_ascii_case(f))
                        })
                    })
                    .map(|v| v.row(root.as_deref()))
                    .collect::<Vec<_>>();
                if rows.is_empty() {
                    return Err("no voices match that language; run voices list".into());
                }
                if opt.json()? {
                    println!("{}", serde_json::to_string(&rows)?);
                } else {
                    for row in rows {
                        summary(&row);
                    }
                }
                Ok(())
            }
            "license" if args.len() <= 2 => {
                let voice = args.get(1).map(|id| catalog::lookup(id)).transpose()?;
                println!("{}\n{}", catalog::ENGINE_NOTICE, catalog::DATA_NOTICE);
                if let Some(voice) = voice {
                    println!("\n{}\n{}", voice.name, voice.notice);
                }
                Ok(())
            }
            "pack" => {
                let action = args
                    .get(1)
                    .map(String::as_str)
                    .ok_or("voices pack expects info, install or remove")?;
                if !matches!(action, "info" | "install" | "remove") {
                    return Err("unknown voice pack action; run voices help".into());
                }
                let voice = catalog::lookup(args.get(2).ok_or("voices pack expects a voice ID")?)?;
                let opt = Opt::parse(&args[3..], &["format", "data-dir"], &[])?;
                let json = opt.json()?;
                let root = catalog::data_root(opt.get("data-dir"));
                if action != "info" {
                    let path = root
                        .as_deref()
                        .ok_or("no voice data directory; provide --data-dir")?;
                    if action == "install" {
                        if !json {
                            summary(&voice.row(root.as_deref()));
                        }
                        voice.install(path)?;
                    } else {
                        voice.remove(path)?;
                    }
                }
                let row = voice.row(root.as_deref());
                if json {
                    println!("{}", serde_json::to_string(&row)?);
                } else {
                    summary(&row);
                }
                Ok(())
            }
            "render" => render(&args[1..]),
            _ => Err("unknown voices action; run voices help".into()),
        }
    }

    fn summary(row: &catalog::Row) {
        println!(
            "{} | {} | {} | {} | {} | {} data bytes | {} download bytes | {}",
            row.id,
            row.name,
            row.language,
            row.status,
            row.version,
            row.installed_bytes,
            row.download_bytes,
            row.license
        );
    }

    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Spec {
        schema: u32,
        voice: String,
        language: String,
        #[serde(default = "default_pace")]
        pace_percent: u16,
        segments: Vec<Segment>,
    }
    fn default_pace() -> u16 {
        100
    }
    #[derive(Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Segment {
        text: String,
        #[serde(default)]
        pause_after_ms: u32,
        #[serde(default)]
        pace_percent: Option<u16>,
        #[serde(default)]
        intensity_percent: Option<u16>,
    }
    #[derive(Serialize)]
    struct SegmentMark {
        index: usize,
        text_sha256: String,
        start_sample: u64,
        end_sample: u64,
        pause_after_samples: u64,
        pace_percent: u16,
        intensity_percent: u16,
    }
    #[derive(Serialize)]
    struct Report {
        voice: &'static str,
        language: &'static str,
        pack_version: &'static str,
        direction_schema: u32,
        pace_percent: u16,
        samples: u64,
        sample_rate: u32,
        audio_sha256: String,
        word_marks_available: bool,
        segments: Vec<SegmentMark>,
    }
    fn ensure(test: bool, message: impl Into<String>) -> R<()> {
        if test {
            Ok(())
        } else {
            Err(message.into().into())
        }
    }

    fn render(args: &[String]) -> R<()> {
        let project = Path::new(args.first().ok_or("voices render expects PROJECT.json")?);
        let opt = Opt::parse(&args[1..], &["output", "format", "data-dir"], &[])?;
        let json = opt.json()?;
        let root = catalog::data_root(opt.get("data-dir"));
        let output = Path::new(
            opt.get("output")
                .ok_or("voices render requires --output NEW_NARRATION.wav")?,
        );
        ensure(
            output.extension().is_some_and(|v| v == "wav"),
            "voice output must use .wav",
        )?;
        ensure(
            !sequence::exists(output)?,
            "voice output already exists; choose a new path",
        )?;
        let meta = project.metadata()?;
        ensure(
            meta.is_file() && meta.len() <= PROJECT_BYTES,
            "voice project must be a regular JSON file at most 128 KiB",
        )?;
        let mut bytes = Vec::new();
        File::open(project)?
            .take(PROJECT_BYTES + 1)
            .read_to_end(&mut bytes)?;
        ensure(
            bytes.len() as u64 <= PROJECT_BYTES,
            "voice project exceeds its byte budget",
        )?;
        let spec: Spec = serde_json::from_slice(&bytes)?;
        ensure(
            matches!(spec.schema, 1 | 2),
            "voice project schema must be 1 or 2",
        )?;
        ensure(
            (60..=160).contains(&spec.pace_percent),
            "voice pace_percent must be 60..=160",
        )?;
        ensure(
            (1..=64).contains(&spec.segments.len()),
            "voice project must have 1..=64 segments",
        )?;
        for (i, segment) in spec.segments.iter().enumerate() {
            ensure(
                segment.text.len() <= 1000 && segment.text.chars().any(char::is_alphanumeric),
                format!("segment {i} must have non-blank plain text of at most 1000 UTF-8 bytes"),
            )?;
            ensure(
                !segment.text.contains(['<', '>', '&'])
                    && !segment
                        .text
                        .chars()
                        .any(|c| c.is_control() && !matches!(c, '\t' | '\n' | '\r')),
                format!("segment {i} contains markup characters or unsupported control characters"),
            )?;
            ensure(
                segment.pause_after_ms <= 10_000,
                format!("segment {i} pause_after_ms must be 0..=10000"),
            )?;
            ensure(
                spec.schema == 2
                    || (segment.pace_percent.is_none() && segment.intensity_percent.is_none()),
                format!("segment {i} pace and intensity overrides require voice project schema 2"),
            )?;
            ensure(
                segment.pace_percent.is_none_or(|p| (60..=160).contains(&p)),
                format!("segment {i} pace_percent must be 60..=160"),
            )?;
            ensure(
                segment
                    .intensity_percent
                    .is_none_or(|p| (25..=100).contains(&p)),
                format!("segment {i} intensity_percent must be 25..=100"),
            )?;
        }
        let voice = catalog::lookup(&spec.voice)?;
        ensure(
            voice.language == spec.language,
            format!(
                "voice {} requires language {}; got {}",
                voice.id, voice.language, spec.language
            ),
        )?;
        let parent = output
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let scratch = Scratch::new(parent, "voice")?;
        let [ta, sg] = voice.materialize(root.as_deref(), &scratch.0)?;
        let mut engine = Pico::open(&ta, &sg)?;
        let wav_spec = hound::WavSpec {
            channels: 1,
            sample_rate: RATE,
            bits_per_sample: 16,
            sample_format: hound::SampleFormat::Int,
        };
        let mut marks = Vec::with_capacity(spec.segments.len());
        let mut position = 0u64;
        let mut audio_sha256 = String::new();
        atomic(output, false, |stage| {
            let mut wav = hound::WavWriter::create(stage, wav_spec)?;
            for (index, segment) in spec.segments.iter().enumerate() {
                let start = position;
                let mut prev = None;
                let mut audible = false;
                // Pico returns mono 16 kHz PCM. Linear interpolation per segment yields
                // three samples per input sample at 48 kHz, the mixer project rate.
                let pace = segment.pace_percent.unwrap_or(spec.pace_percent);
                let intensity = segment.intensity_percent.unwrap_or(100);
                engine.speak(segment.text.trim(), pace, intensity, |input| {
                    ensure(
                        position + input.len() as u64 * 3 <= MAX_OUTPUT,
                        "voice project exceeds 15 minutes of output",
                    )?;
                    for &next in input {
                        audible |= next != 0;
                        if let Some(a) = prev {
                            let (a, b) = (i32::from(a), i32::from(next));
                            for s in [a, (2 * a + b) / 3, (a + 2 * b) / 3] {
                                wav.write_sample(s as i16)?;
                            }
                            position += 3;
                        }
                        prev = Some(next);
                    }
                    Ok(())
                })?;
                ensure(
                    audible,
                    format!("voice generated no speech for segment {index}"),
                )?;
                if let Some(last) = prev {
                    ensure(
                        position + 3 <= MAX_OUTPUT,
                        "voice project exceeds 15 minutes of output",
                    )?;
                    for _ in 0..3 {
                        wav.write_sample(last)?;
                    }
                    position += 3;
                }
                let pause = u64::from(segment.pause_after_ms) * u64::from(RATE / 1000);
                ensure(
                    position + pause <= MAX_OUTPUT,
                    "voice project exceeds 15 minutes of output",
                )?;
                marks.push(SegmentMark {
                    index,
                    text_sha256: format!("{:x}", Sha256::digest(segment.text.trim().as_bytes())),
                    start_sample: start,
                    end_sample: position,
                    pause_after_samples: pause,
                    pace_percent: pace,
                    intensity_percent: intensity,
                });
                for _ in 0..pause {
                    wav.write_sample(0i16)?;
                }
                position += pause;
            }
            wav.finalize()?;
            let reader = hound::WavReader::open(stage)?;
            ensure(
                reader.spec() == wav_spec && u64::from(reader.duration()) == position,
                "staged narration has an incorrect WAV header or duration",
            )?;
            if json {
                let mut hash = Sha256::new();
                std::io::copy(&mut File::open(stage)?, &mut hash)?;
                audio_sha256 = format!("{:x}", hash.finalize());
            }
            Ok(())
        })?;
        let report = Report {
            voice: voice.id,
            language: voice.language,
            pack_version: catalog::VERSION,
            direction_schema: spec.schema,
            pace_percent: spec.pace_percent,
            samples: position,
            sample_rate: RATE,
            audio_sha256,
            word_marks_available: false,
            segments: marks,
        };
        if json {
            println!("{}", serde_json::to_string(&report)?);
        } else {
            println!(
                "{}: {} samples of {} ({}) at {RATE} Hz, mono 16-bit PCM",
                output.display(),
                position,
                voice.name,
                voice.language
            );
        }
        Ok(())
    }
}

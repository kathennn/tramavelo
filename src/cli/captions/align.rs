//! Known-script alignment. Output comes from the supplied script, never ASR text.
mod matching;
#[cfg(feature = "speech-alignment")]
mod speech;

use crate::cli::{atomic, sequence, Opt, R};
use matching::{key, match_words, Heard};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::Read,
    path::{Path, PathBuf},
};

const SCRIPT_LIMIT: u64 = 64 * 1024;
const MARKS_LIMIT: u64 = 2 * 1024 * 1024;
const WORD_LIMIT: usize = 1200;
const RATE_LIMIT_S: u64 = 180;
const WAV_LIMIT: u64 = 60 * 1024 * 1024;
const CLOCK_LIMIT_MS: u32 = 10_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Span {
    start: u32,
    end: u32,
}
struct Audio {
    path: PathBuf,
    rate: u32,
    samples: u64,
}
struct Phrase {
    line: usize,
    text: String,
    words: Vec<String>,
}

#[derive(Deserialize)]
struct Marks {
    audio_sha256: String,
    sample_rate: u32,
    samples: u64,
    #[serde(default)]
    words: Vec<WordMark>,
    #[serde(default)]
    segments: Vec<SegmentMark>,
}
#[derive(Deserialize)]
struct WordMark {
    text: String,
    start_sample: u64,
    end_sample: u64,
}
#[derive(Deserialize)]
struct SegmentMark {
    text_sha256: String,
    start_sample: u64,
    end_sample: u64,
}

#[derive(Serialize)]
struct Cue {
    start_ms: u32,
    end_ms: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    text: Option<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    words: Vec<Word>,
}
#[derive(Serialize)]
struct Word {
    text: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    start_ms: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    end_ms: Option<u32>,
}
#[derive(Serialize)]
struct Review {
    line: usize,
    status: &'static str,
    untimed_words: Vec<usize>,
}
#[derive(Serialize)]
struct Report {
    method: &'static str,
    cues: usize,
    timed_words: usize,
    warnings: Vec<String>,
    review: Vec<Review>,
}

pub(super) fn run(args: &[String]) -> R<()> {
    let script = Path::new(args.first().ok_or("captions align expects SCRIPT.txt")?);
    let opt = Opt::parse(
        &args[1..],
        &[
            "audio",
            "output",
            "model",
            "marks",
            "language",
            "offset-ms",
            "threads",
            "format",
        ],
        &["phrase-only"],
    )?;
    let as_json = opt.json()?;
    let output = Path::new(
        opt.get("output")
            .ok_or("captions align requires --output NEW_CUES.json")?,
    );
    ensure(
        output.extension().is_some_and(|e| e == "json"),
        "alignment output must use .json",
    )?;
    ensure(
        !sequence::exists(output)?,
        "alignment output already exists; choose a new path",
    )?;
    let audio = Audio::open(Path::new(
        opt.get("audio")
            .ok_or("captions align requires --audio NARRATION.wav")?,
    ))?;
    let offset: u32 = opt.get("offset-ms").unwrap_or("0").parse()?;
    ensure(
        offset.saturating_add(audio.max_ms()) <= CLOCK_LIMIT_MS,
        "audio and offset exceed the project clock",
    )?;
    let phrases = parse_script(&limited(script, SCRIPT_LIMIT)?)?;
    let phrase_only = opt.has("phrase-only");
    ensure(
        !phrase_only || opt.get("marks").is_some(),
        "--phrase-only requires --marks bound to this script and audio",
    )?;
    ensure(
        !phrase_only || opt.get("model").is_none(),
        "--phrase-only and --model choose different alignment modes",
    )?;
    let mut warnings = Vec::new();
    let marks = if let Some(path) = opt.get("marks") {
        match read_marks(Path::new(path), &audio, &phrases, phrase_only) {
            Ok(value) => Some(value),
            Err(e) if !phrase_only && opt.get("model").is_some() => {
                warnings.push(format!("TTS marks were not used: {e}"));
                None
            }
            Err(e) => return Err(format!("TTS marks were not used: {e}; use --model for local word alignment or valid --marks").into()),
        }
    } else {
        None
    };
    let (method, cues, review, timed_words) = match marks {
        Some(Match::Phrases(timing)) => {
            let cues = phrases
                .iter()
                .zip(timing)
                .map(|(phrase, span)| Cue {
                    start_ms: span.start + offset,
                    end_ms: span.end + offset,
                    text: Some(phrase.text.replace('\t', " ")),
                    words: vec![],
                })
                .collect();
            warnings
                .push("Only phrase timestamps are available; no word timing was inferred.".into());
            ("tts-phrase-marks", cues, Vec::new(), 0)
        }
        Some(Match::Words(timing)) => {
            let (cues, review, count) = output_words(
                &phrases,
                &timing.into_iter().map(Some).collect::<Vec<_>>(),
                offset,
            )?;
            ("tts-word-marks", cues, review, count)
        }
        None => {
            let model = opt.get("model").ok_or(
                "supply --model for local word alignment or --marks for trusted TTS marks",
            )?;
            let lang = opt
                .get("language")
                .ok_or("model alignment requires --language en or es")?;
            ensure(
                matches!(lang, "en" | "es"),
                "model alignment supports --language en or es",
            )?;
            let threads: usize = opt.get("threads").unwrap_or("2").parse()?;
            ensure(
                (1..=8).contains(&threads),
                "alignment threads must be 1..=8",
            )?;
            let heard = recognize(&audio, Path::new(model), lang, threads)?;
            let expected = phrases
                .iter()
                .flat_map(|p| p.words.iter().map(|w| key(w)))
                .collect::<Vec<_>>();
            let aligned = match_words(&expected, &heard);
            ensure(aligned.iter().flatten().count() * 2 >= expected.iter().filter(|w| !w.is_empty()).count(),
                   "script and narration did not agree on enough words; recheck the script or split the recording; no cues written")?;
            let (cues, review, count) = output_words(&phrases, &aligned, offset)?;
            warnings.push(
                "Acoustic boundaries are estimates; review timing before publication.".into(),
            );
            ("local-word-alignment", cues, review, count)
        }
    };
    if !review.is_empty() {
        warnings.push("Uncertain or mismatched script words have no timings. Unanchored phrases were omitted.".into());
    }
    let mut bytes = serde_json::to_vec_pretty(&cues)?;
    bytes.push(b'\n');
    tramavelo::motion::validate_cue_json(&bytes).map_err(|e| e.to_string())?;
    atomic(output, false, |stage| Ok(fs::write(stage, bytes)?))?;
    let report = Report {
        method,
        cues: cues.len(),
        timed_words,
        warnings,
        review,
    };
    if as_json {
        println!("{}", serde_json::to_string(&report)?);
    } else {
        println!(
            "{}: {} editable cues, {} timed words ({method})",
            output.display(),
            report.cues,
            report.timed_words
        );
        for row in &report.review {
            eprintln!(
                "review script line {}: {} (untimed word numbers {:?})",
                row.line, row.status, row.untimed_words
            );
        }
        for msg in &report.warnings {
            eprintln!("warning: {msg}");
        }
    }
    Ok(())
}

fn ensure(ok: bool, message: impl Into<String>) -> R<()> {
    if ok {
        Ok(())
    } else {
        Err(message.into().into())
    }
}
fn limited(path: &Path, limit: u64) -> R<Vec<u8>> {
    let meta = path.metadata()?;
    ensure(
        meta.is_file() && meta.len() <= limit,
        "alignment input exceeds its file budget or is not a regular file",
    )?;
    let mut data = Vec::new();
    File::open(path)?.take(limit + 1).read_to_end(&mut data)?;
    ensure(
        data.len() as u64 <= limit,
        "alignment input exceeds its file budget",
    )?;
    Ok(data)
}
impl Audio {
    fn open(path: &Path) -> R<Self> {
        let meta = path.metadata()?;
        ensure(
            meta.is_file() && meta.len() <= WAV_LIMIT,
            "alignment expects a regular PCM WAV within 60 MiB",
        )?;
        let wav = hound::WavReader::open(path)?;
        let s = wav.spec();
        let count = u64::from(wav.duration());
        ensure(
            s.sample_format == hound::SampleFormat::Int
                && matches!(s.bits_per_sample, 16 | 24)
                && matches!(s.channels, 1 | 2)
                && matches!(s.sample_rate, 16000 | 44100 | 48000),
            "alignment expects mono/stereo 16/24-bit PCM at 16, 44.1 or 48 kHz",
        )?;
        ensure(
            count >= u64::from(s.sample_rate) / 8
                && count <= u64::from(s.sample_rate) * RATE_LIMIT_S,
            "alignment expects 0.125 to 180 seconds of audio; split longer recordings",
        )?;
        Ok(Self {
            path: path.to_path_buf(),
            rate: s.sample_rate,
            samples: count,
        })
    }
    fn max_ms(&self) -> u32 {
        (self.samples * 1000 / u64::from(self.rate)) as u32
    }
    fn hash(&self) -> R<String> {
        let mut state = Sha256::new();
        let mut file = File::open(&self.path)?.take(WAV_LIMIT + 1);
        let len = std::io::copy(&mut file, &mut state)?;
        ensure(
            len <= WAV_LIMIT,
            "alignment WAV exceeded its byte budget while hashing",
        )?;
        Ok(format!("{:x}", state.finalize()))
    }
    fn span(&self, start: u64, end: u64) -> R<Span> {
        ensure(
            start < end && end <= self.samples,
            "mark lies outside the WAV or has no duration",
        )?;
        let cvt = |v: u64| (v * 1000 / u64::from(self.rate)) as u32;
        let span = Span {
            start: cvt(start),
            end: cvt(end),
        };
        ensure(
            span.start < span.end,
            "mark would be empty on the millisecond clock",
        )?;
        Ok(span)
    }
}
fn parse_script(data: &[u8]) -> R<Vec<Phrase>> {
    let text = std::str::from_utf8(data)?.trim_start_matches('\u{feff}');
    let mut phrases = Vec::new();
    let mut count = 0;
    for (i, trim) in text
        .lines()
        .map(str::trim)
        .enumerate()
        .filter(|(_, line)| !line.is_empty())
    {
        let words = trim
            .split_whitespace()
            .map(str::to_owned)
            .collect::<Vec<_>>();
        ensure(
            !trim.chars().any(|c| c.is_control() && c != '\t')
                && words.len() <= 32
                && trim.len() <= 4096
                && words.iter().all(|w| w.len() <= 128)
                && words.iter().any(|w| !key(w).is_empty()),
            format!(
                "script line {} needs 1..=32 short words, at least one spoken word, and plain text",
                i + 1
            ),
        )?;
        count += words.len();
        phrases.push(Phrase {
            line: i + 1,
            text: trim.to_owned(),
            words,
        });
    }
    ensure(
        (1..=WORD_LIMIT).contains(&count),
        "alignment script must have 1..=1200 words (one caption phrase per nonempty line)",
    )?;
    Ok(phrases)
}

enum Match {
    Words(Vec<Span>),
    Phrases(Vec<Span>),
}
fn read_marks(path: &Path, wav: &Audio, phrases: &[Phrase], phrase_only: bool) -> R<Match> {
    let marks: Marks = serde_json::from_slice(&limited(path, MARKS_LIMIT)?)?;
    ensure(
        marks.sample_rate == wav.rate
            && marks.samples == wav.samples
            && marks.audio_sha256 == wav.hash()?,
        "marks do not match this WAV identity or sample clock",
    )?;
    let mut last = 0;
    let mut convert = |start: u64, end: u64| -> R<Span> {
        ensure(start >= last, "marks are out of order or overlap")?;
        let span = wav.span(start, end)?;
        last = end;
        Ok(span)
    };
    if phrase_only {
        ensure(
            marks.segments.len() == phrases.len(),
            "phrase marks require one matching mark per script line",
        )?;
        let mut spans = Vec::new();
        for (mark, phrase) in marks.segments.iter().zip(phrases) {
            ensure(
                mark.text_sha256 == format!("{:x}", Sha256::digest(phrase.text.as_bytes())),
                format!("phrase mark text differs on script line {}", phrase.line),
            )?;
            spans.push(convert(mark.start_sample, mark.end_sample)?);
        }
        Ok(Match::Phrases(spans))
    } else {
        let mut words = phrases.iter().flat_map(|p| p.words.iter());
        ensure(
            !marks.words.is_empty(),
            "no word marks; for Pico segment marks use --phrase-only or supply a model",
        )?;
        let mut spans = Vec::new();
        for mark in marks.words {
            ensure(
                words.next().is_some_and(|w| w == &mark.text),
                "TTS word marks do not match the script tokens in order",
            )?;
            spans.push(convert(mark.start_sample, mark.end_sample)?);
        }
        ensure(
            words.next().is_none(),
            "TTS word marks do not cover the whole script",
        )?;
        Ok(Match::Words(spans))
    }
}

fn output_words(
    phrases: &[Phrase],
    aligned: &[Option<Span>],
    offset: u32,
) -> R<(Vec<Cue>, Vec<Review>, usize)> {
    let mut last = 0;
    let mut first = 0;
    let mut cues = Vec::new();
    let mut review = Vec::new();
    let mut total = 0;
    for phrase in phrases {
        let mut untimed = Vec::new();
        let mut range: Option<Span> = None;
        let mut n = 0;
        let mut word_last = last;
        let words = phrase
            .words
            .iter()
            .zip(&aligned[first..first + phrase.words.len()])
            .enumerate()
            .map(|(i, (word, span))| {
                if let Some(s) = span.filter(|s| s.start >= word_last && s.end > s.start) {
                    word_last = s.end;
                    range = Some(Span {
                        start: range.map_or(s.start, |p| p.start),
                        end: s.end,
                    });
                    n += 1;
                    Word {
                        text: word.clone(),
                        start_ms: Some(offset + s.start),
                        end_ms: Some(offset + s.end),
                    }
                } else {
                    if !key(word).is_empty() {
                        untimed.push(i + 1);
                    }
                    Word {
                        text: word.clone(),
                        start_ms: None,
                        end_ms: None,
                    }
                }
            })
            .collect::<Vec<_>>();
        first += words.len();
        if let Some(s) = range.filter(|_| untimed.is_empty() || (n >= 2 && n >= untimed.len())) {
            last = s.end;
            total += n;
            cues.push(Cue {
                start_ms: offset + s.start,
                end_ms: offset + s.end,
                text: None,
                words,
            });
            if !untimed.is_empty() {
                review.push(Review {
                    line: phrase.line,
                    status: "partial",
                    untimed_words: untimed,
                });
            }
        } else {
            review.push(Review {
                line: phrase.line,
                status: "omitted",
                untimed_words: (1..=words.len()).collect(),
            });
        }
    }
    ensure(
        !cues.is_empty(),
        "no script phrase had enough reliable audio matches; no cues written",
    )?;
    Ok((cues, review, total))
}

#[cfg(feature = "speech-alignment")]
fn recognize(audio: &Audio, model: &Path, lang: &str, threads: usize) -> R<Vec<Heard>> {
    speech::recognize(audio, model, lang, threads)
}
#[cfg(not(feature = "speech-alignment"))]
fn recognize(_audio: &Audio, _model: &Path, _lang: &str, _threads: usize) -> R<Vec<Heard>> {
    Err("local model alignment needs a build with --features speech-alignment; verified TTS marks work without it".into())
}

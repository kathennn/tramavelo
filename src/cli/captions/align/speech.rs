//! Offline acoustic evidence for the supplied script. Does not expose a transcript.
use super::{ensure, limited, matching::key, Audio, Heard, Span, WORD_LIMIT};
use crate::cli::R;
use sha2::{Digest, Sha256};
use std::{f64::consts::PI, path::Path};
use whisper_rs::{FullParams, SamplingStrategy, WhisperContext, WhisperContextParameters};

const MODEL_BYTES: u64 = 59_707_625;
const MODEL_SHA256: &str = "422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898";
const RATE: u32 = 16_000;
const MIN_TOKEN_PROBABILITY: f32 = 0.43;
const MAX_SPOKEN_WORD_MS: u32 = 1800;
const TAPS: i64 = 32;

pub(super) fn recognize(audio: &Audio, model: &Path, lang: &str, threads: usize) -> R<Vec<Heard>> {
    let pcm = read_audio(audio)?;
    let peak = pcm.iter().map(|x| x.abs()).fold(0f32, f32::max);
    ensure(
        peak >= 0.005,
        "audio is silent or too quiet for reliable alignment",
    )?;
    let model = limited(model, MODEL_BYTES)?;
    ensure(
        model.len() as u64 == MODEL_BYTES
            && format!("{:x}", Sha256::digest(&model)) == MODEL_SHA256,
        "alignment requires the pinned multilingual ggml-base-q5_1.bin; model checksum differs",
    )?;
    whisper_rs::install_logging_hooks();
    let mut params = WhisperContextParameters::default();
    params.dtw_parameters.mode = whisper_rs::DtwMode::ModelPreset {
        model_preset: whisper_rs::DtwModelPreset::Base,
    };
    let ctx = WhisperContext::new_from_buffer_with_params(&model, params)?;
    drop(model);
    let mut state = ctx.create_state()?;
    let mut p = FullParams::new(SamplingStrategy::Greedy { best_of: 1 });
    p.set_language(Some(lang));
    p.set_n_threads(threads as i32);
    p.set_no_context(true);
    p.set_translate(false);
    p.set_temperature_inc(0.);
    p.set_token_timestamps(true);
    p.set_print_progress(false);
    p.set_print_realtime(false);
    p.set_print_timestamps(false);
    p.set_print_special(false);
    // Do not feed the script to the recognizer. Agreement is checked independently below.
    state.full(p, &pcm)?;
    let mut heard = Vec::new();
    let mut anchors = Vec::new();
    for seg in state.as_iter() {
        if seg.no_speech_probability() >= 0.60 {
            continue;
        }
        let mut combined = Vec::new();
        let mut tokens = Vec::new();
        for i in 0..seg.n_tokens() {
            let token = seg.get_token(i).ok_or("invalid acoustic token index")?;
            if token.token_id() >= ctx.token_eot() {
                continue;
            }
            let t = token.token_data();
            let index = combined.len();
            combined.extend(token.to_bytes()?);
            tokens.push(Token {
                lo: index,
                hi: combined.len(),
                t0: t.t0,
                t1: t.t1,
                anchor: t.t_dtw,
                prob: t.p,
            });
        }
        let utf8 = std::str::from_utf8(&combined)?;
        let mut search = 0;
        let mut j = 0;
        for word in utf8.split_whitespace() {
            let rel = utf8[search..]
                .find(word)
                .ok_or("acoustic token text is discontinuous")?;
            let start = search + rel;
            search = start + word.len();
            let normalized = key(word);
            if normalized.is_empty() {
                continue;
            }
            let trim = word.trim_matches(|c: char| !c.is_alphanumeric());
            let a = start + word.find(trim).ok_or("acoustic text failed to tokenize")?;
            let b = a + trim.len();
            while j < tokens.len() && tokens[j].hi <= a {
                j += 1;
            }
            let pieces = tokens[j..].iter().take_while(|t| t.lo < b);
            let span =
                boundaries(pieces.clone(), audio.max_ms()).filter(|s| has_energy(&pcm, *s, peak));
            let mut points = pieces
                .filter_map(|t| t.anchor.checked_mul(10)?.try_into().ok())
                .collect::<Vec<u32>>();
            points.sort_unstable();
            anchors.push(points.get(points.len() / 2).copied());
            heard.push(Heard {
                key: normalized,
                span,
            });
            ensure(
                heard.len() <= WORD_LIMIT * 2,
                "model produced too many possible words; split the recording",
            )?;
        }
    }
    refine_isolated(&mut heard, &anchors, &pcm, peak, audio.max_ms());
    Ok(heard)
}

struct Token {
    lo: usize,
    hi: usize,
    t0: i64,
    t1: i64,
    anchor: i64,
    prob: f32,
}
fn boundaries<'a>(mut pieces: impl Iterator<Item = &'a Token>, max_ms: u32) -> Option<Span> {
    let first = pieces.next()?;
    let usable = |t: &Token| {
        t.t0 >= 0 && t.t1 >= t.t0 && t.prob.is_finite() && t.prob >= MIN_TOKEN_PROBABILITY
    };
    if !usable(first) {
        return None;
    }
    let mut end = first.t1;
    for token in pieces {
        if !usable(token) || token.t1 < end {
            return None;
        }
        end = token.t1;
    }
    let start: u32 = first.t0.checked_mul(10)?.try_into().ok()?;
    let end: u32 = end.checked_mul(10)?.try_into().ok()?;
    let end = end.min(max_ms);
    (end > start && end - start <= MAX_SPOKEN_WORD_MS).then_some(Span { start, end })
}

// A clear >=80 ms silence splits energy islands. Snap a word to one such
// island only when its DTW anchor identifies it and no other word claims it.
// Leave the model boundaries unchanged for continuous or ambiguous speech.
fn refine_isolated(heard: &mut [Heard], anchors: &[Option<u32>], pcm: &[f32], peak: f32, max: u32) {
    let threshold = (peak * 0.015).max(0.0015).powi(2);
    let mut islands: Vec<Span> = Vec::new();
    for (i, block) in pcm.chunks(160).enumerate() {
        if block.iter().map(|x| x * x).sum::<f32>() / (block.len() as f32) < threshold {
            continue;
        }
        let start = i as u32 * 10;
        let end = (start + 10).min(max);
        match islands
            .last_mut()
            .filter(|s| start.saturating_sub(s.end) < 80)
        {
            Some(s) => s.end = end,
            None => islands.push(Span { start, end }),
        }
    }
    let owner = |t| {
        islands
            .binary_search_by(|s| {
                if s.end <= t {
                    std::cmp::Ordering::Less
                } else if s.start > t {
                    std::cmp::Ordering::Greater
                } else {
                    std::cmp::Ordering::Equal
                }
            })
            .ok()
    };
    let mut counts = vec![0; islands.len()];
    for (h, a) in heard.iter().zip(anchors) {
        if let Some(i) = a
            .or_else(|| h.span.map(|s| (s.start + s.end) / 2))
            .and_then(owner)
        {
            counts[i] += 1;
        }
    }
    let mut estimates = heard.iter().map(|h| h.span).collect::<Vec<_>>();
    for ((h, a), estimate) in heard.iter().zip(anchors).zip(&mut estimates) {
        if let (Some(old), Some(i)) = (h.span, a.and_then(owner)) {
            let s = islands[i];
            if counts[i] == 1
                && (60..=MAX_SPOKEN_WORD_MS).contains(&(s.end - s.start))
                && old.start.abs_diff(s.start) <= 450
                && old.end.abs_diff(s.end) <= 450
                && old.end.min(s.end).saturating_sub(old.start.max(s.start)) >= 30
            {
                *estimate = Some(s);
            }
        }
    }
    // Never let snapping introduce overlap with a nearby model estimate.
    let timed = estimates
        .iter()
        .enumerate()
        .filter_map(|(i, span)| span.map(|_| i))
        .collect::<Vec<_>>();
    loop {
        let mut reverted = false;
        for pair in timed.windows(2) {
            let (i, j) = (pair[0], pair[1]);
            if estimates[i].unwrap().end > estimates[j].unwrap().start {
                for k in [i, j] {
                    if estimates[k] != heard[k].span {
                        estimates[k] = heard[k].span;
                        reverted = true;
                    }
                }
            }
        }
        if !reverted {
            break;
        }
    }
    for (h, span) in heard.iter_mut().zip(estimates) {
        h.span = span;
    }
}

fn has_energy(pcm: &[f32], s: Span, peak: f32) -> bool {
    let start = s.start as usize * 16;
    let end = (s.end as usize * 16).min(pcm.len());
    let threshold = (peak * 0.012).max(0.0015).powi(2);
    start < end
        && pcm[start..end]
            .chunks(160)
            .any(|c| c.iter().map(|x| x * x).sum::<f32>() / c.len() as f32 >= threshold)
}

fn read_audio(audio: &Audio) -> R<Vec<f32>> {
    let mut r = hound::WavReader::open(&audio.path)?;
    let spec = r.spec();
    ensure(
        spec.sample_rate == audio.rate
            && u64::from(r.duration()) == audio.samples
            && matches!(spec.channels, 1 | 2)
            && matches!(spec.bits_per_sample, 16 | 24),
        "WAV changed while starting alignment",
    )?;
    let scale = 2f32.powi(i32::from(spec.bits_per_sample) - 1);
    let mut samples = Vec::with_capacity(audio.samples as usize);
    let mut input = r.samples::<i32>();
    for _ in 0..audio.samples {
        let l = input.next().ok_or("truncated narration WAV")?? as f32 / scale;
        let s = if spec.channels == 2 {
            let r = input.next().ok_or("truncated stereo narration WAV")?? as f32 / scale;
            (l + r) * 0.5
        } else {
            l
        };
        samples.push(s);
    }
    Ok(if audio.rate == RATE {
        samples
    } else {
        resample(&samples, audio.rate)
    })
}

fn resample(samples: &[f32], source: u32) -> Vec<f32> {
    let gcd = if source == 48_000 { 16_000 } else { 100 };
    let phases = u64::from(RATE / gcd);
    let advance = u64::from(source / gcd);
    let cutoff = RATE as f64 / source as f64 * 0.90;
    let filters = (0..phases)
        .map(|p| {
            let delta = p as f64 / phases as f64;
            let coefficients = (0..TAPS)
                .map(|j| {
                    let x = (j - (TAPS / 2 - 1)) as f64 - delta;
                    let sincx = PI * cutoff * x;
                    let sinc = if sincx.abs() < 1e-12 {
                        1.
                    } else {
                        sincx.sin() / sincx
                    };
                    sinc * cutoff * (0.5 + 0.5 * (PI * x / (TAPS as f64 / 2.)).cos())
                })
                .collect::<Vec<_>>();
            let sum = coefficients.iter().sum::<f64>();
            coefficients
                .into_iter()
                .map(|v| (v / sum) as f32)
                .collect::<Vec<_>>()
        })
        .collect::<Vec<_>>();
    let count = samples.len() as u64 * phases / advance;
    (0..count)
        .map(|i| {
            let t = i * advance;
            let base = (t / phases) as i64 - (TAPS / 2 - 1);
            let filter = &filters[(t % phases) as usize];
            filter
                .iter()
                .enumerate()
                .map(|(j, &h)| {
                    let src = (base + j as i64).clamp(0, samples.len() as i64 - 1) as usize;
                    samples[src] * h
                })
                .sum::<f32>()
                .clamp(-1., 1.)
        })
        .collect()
}

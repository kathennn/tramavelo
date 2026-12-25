//! Sample-accurate WAV mixing and procedural music. Media export and speech generation are separate.
mod cues;
mod meter;
mod music;
mod source;

use super::{atomic, sequence, Opt, Scratch, R};
use meter::{amplitude, Measurement, Meter, Target};
use serde::{Deserialize, Serialize};
use source::Wav;
use std::{
    fs::{self, File},
    io::{BufReader, BufWriter, Read, Write},
    path::{Component, Path, PathBuf},
};

const RATE: u32 = 48_000;
const MAX_SAMPLES: u64 = RATE as u64 * 60 * 15;
const MAX_TRACK_SAMPLES: u64 = RATE as u64 * 60 * 60;
const BLOCK: usize = 4096;
type Stereo = [f32; 2];
const HELP: &str = "Experimental audio tools\n  audio music PROJECT.json --output NEW_BED.wav [--format json]\n  audio mix PROJECT.json --output NEW_MIX.wav [--stem speech|music|effects] [--format json]\nStereo 24-bit PCM at 48 kHz. See docs/music-bed.md and docs/audio-mix.md.\n";

pub(super) fn run(args: &[String]) -> R<()> {
    match args.first().map(String::as_str) {
        None | Some("help" | "--help" | "-h") => {
            print!("{HELP}");
            return Ok(());
        }
        Some("music") => return music::run(&args[1..]),
        Some("mix") => {}
        _ => return Err("unknown audio action; run audio help".into()),
    }
    let path = fs::canonicalize(args.get(1).ok_or("audio mix expects PROJECT.json")?)?;
    let opt = Opt::parse(&args[2..], &["format", "output", "stem"], &[])?;
    let json = opt.json()?;
    let output = Path::new(
        opt.get("output")
            .ok_or("audio mix requires --output NEW_MIX.wav")?,
    );
    ensure(
        output.extension().and_then(|v| v.to_str()) == Some("wav"),
        "audio output must use .wav",
    )?;
    ensure(
        !sequence::exists(output)?,
        "audio output already exists; choose a new path",
    )?;
    let max_json = 1 << 20;
    let meta = path.metadata()?;
    ensure(
        meta.is_file() && meta.len() <= max_json,
        "audio project must be a regular JSON file at most 1 MiB",
    )?;
    let mut bytes = Vec::new();
    File::open(&path)?
        .take(max_json + 1)
        .read_to_end(&mut bytes)?;
    ensure(
        bytes.len() as u64 <= max_json,
        "audio project exceeds its byte budget",
    )?;
    let spec = serde_json::from_slice::<Spec>(&bytes)?;
    let mut project = Project::compile(spec, path.parent().ok_or("audio project has no parent")?)?;
    let stem = match opt.get("stem") {
        None => None,
        Some("speech") => Some(Role::Speech),
        Some("music") => Some(Role::Music),
        Some("effects") => Some(Role::Effects),
        Some(_) => return Err("audio mix --stem must be speech, music or effects".into()),
    };
    let report = project.export(output, stem)?;
    if json {
        println!("{}", serde_json::to_string(&report)?);
    } else {
        println!(
            "{}: {} stereo samples per channel at {RATE} Hz, signed 24-bit PCM",
            output.display(),
            report.samples
        );
        println!(
            "Integrated loudness: {}; true peak: {}; gain: {:+.2} dB",
            format_db(report.output_measurement.integrated_lufs, "LUFS"),
            format_db(report.output_measurement.true_peak_dbtp, "dBTP"),
            report.gain_db
        );
        for warning in report.warnings {
            eprintln!("warning: {warning}");
        }
    }
    Ok(())
}

fn format_db(v: Option<f64>, unit: &str) -> String {
    v.map_or_else(|| "unavailable".to_owned(), |v| format!("{v:.2} {unit}"))
}
fn ensure(ok: bool, msg: &str) -> R<()> {
    if ok {
        Ok(())
    } else {
        Err(msg.to_owned().into())
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    schema: u32,
    length_samples: u64,
    tracks: Vec<Track>,
    #[serde(default)]
    duck: Option<Duck>,
    #[serde(default)]
    effects_duck: Option<Duck>,
    #[serde(default)]
    sound_cues: Option<cues::CueSpec>,
    #[serde(default)]
    target: Target,
}
#[derive(Clone, Copy, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
enum Role {
    Speech,
    Music,
    Effects,
}
impl Role {
    fn bus(self) -> usize {
        match self {
            Self::Speech => 0,
            Self::Music => 1,
            Self::Effects => 2,
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Track {
    path: PathBuf,
    role: Role,
    #[serde(default)]
    at: u64,
    #[serde(default)]
    source_start: u32,
    #[serde(default)]
    source_count: Option<u32>,
    #[serde(default)]
    gain_db: f64,
    #[serde(default)]
    fade_in_samples: u64,
    #[serde(default)]
    fade_out_samples: u64,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(deny_unknown_fields, default)]
struct Duck {
    threshold_dbfs: f64,
    amount_db: f64,
    attack_ms: f64,
    release_ms: f64,
}
impl Default for Duck {
    fn default() -> Self {
        Self {
            threshold_dbfs: -32.,
            amount_db: 9.,
            attack_ms: 15.,
            release_ms: 150.,
        }
    }
}
struct Sidechain {
    threshold_sq: f32,
    level: f32,
    attack: f32,
    release: f32,
    detect: f32,
    squared: f32,
    gain: f32,
}
impl Sidechain {
    fn new(d: Duck) -> R<Self> {
        ensure(
            (-80. ..=-1.).contains(&d.threshold_dbfs) && (0. ..=36.).contains(&d.amount_db),
            "duck threshold_dbfs must be -80..=-1 and amount_db 0..=36",
        )?;
        ensure(
            (1. ..=5000.).contains(&d.attack_ms) && (1. ..=5000.).contains(&d.release_ms),
            "duck attack_ms and release_ms must be 1..=5000",
        )?;
        let coefficient = |ms: f64| -(-1000. / (ms * f64::from(RATE))).exp_m1() as f32;
        Ok(Self {
            threshold_sq: amplitude(2. * d.threshold_dbfs) as f32,
            level: amplitude(-d.amount_db) as f32,
            attack: coefficient(d.attack_ms),
            release: coefficient(d.release_ms),
            detect: coefficient(8.),
            squared: 0.,
            gain: 1.,
        })
    }
    fn tick(&mut self, speech: Stereo) -> f32 {
        let power = (speech[0] * speech[0] + speech[1] * speech[1]) / 2.;
        self.squared += self.detect * (power - self.squared);
        let (target, speed) = if self.squared >= self.threshold_sq {
            (self.level, self.attack)
        } else {
            (1., self.release)
        };
        self.gain += speed * (target - self.gain);
        self.gain
    }
}

struct Clip {
    spec: Track,
    source: Wav,
    end: u64,
    gain: f32,
}
impl Clip {
    fn open(spec: Track, root: &Path, samples: u64) -> R<Self> {
        let path = local_input(root, &spec.path, "wav")?;
        ensure(
            (-60. ..=24.).contains(&spec.gain_db),
            "track gain_db must be -60..=24",
        )?;
        let source = Wav::open(&path, spec.source_start, spec.source_count)?;
        let n = source.frames();
        let end = spec.at.checked_add(n).ok_or("track placement overflows")?;
        ensure(
            end <= samples,
            "track extends past length_samples; trim it or increase the mix length",
        )?;
        ensure(
            spec.fade_in_samples <= n && spec.fade_out_samples <= n - spec.fade_in_samples,
            "track fades cannot overlap or extend past the clip",
        )?;
        let gain = amplitude(spec.gain_db) as f32;
        Ok(Self {
            spec,
            source,
            end,
            gain,
        })
    }
    fn fill(&mut self, offset: u64, bus: &mut [Stereo]) -> R<()> {
        let from = offset.max(self.spec.at);
        let end = (offset + bus.len() as u64).min(self.end);
        if from >= end {
            return Ok(());
        }
        for i in from..end {
            let k = i - self.spec.at;
            let left = self.end - i - 1;
            let fade = |at: u64, n: u64| {
                if at >= n {
                    1.
                } else if n == 1 {
                    0.
                } else {
                    at as f32 / (n - 1) as f32
                }
            };
            let gain = self.gain
                * fade(k, self.spec.fade_in_samples)
                * fade(left, self.spec.fade_out_samples);
            let sample = self
                .source
                .next_at(k)
                .map_err(|e| format!("{}: {e}", self.spec.path.display()))?;
            let slot = &mut bus[(i - offset) as usize];
            slot[0] += sample[0] * gain;
            slot[1] += sample[1] * gain;
        }
        Ok(())
    }
}

fn local_input(root: &Path, path: &Path, extension: &str) -> R<PathBuf> {
    let kind = if extension == "wav" {
        "WAV"
    } else {
        "cue library JSON"
    };
    ensure(
        path.extension().and_then(|s| s.to_str()) == Some(extension)
            && path
                .components()
                .all(|c| matches!(c, Component::Normal(_) | Component::CurDir)),
        &format!("{kind} paths must be relative to the project without '..'"),
    )?;
    let full = root.join(path).canonicalize()?;
    ensure(
        full.starts_with(root),
        &format!("{kind} inputs must stay inside the project directory"),
    )?;
    Ok(full)
}

struct Project {
    samples: u64,
    clips: Vec<Clip>,
    sidechain: Option<Sidechain>,
    effects_sidechain: Option<Sidechain>,
    cue_marks: Vec<cues::Mark>,
    target: Target,
}
impl Project {
    fn compile(mut s: Spec, root: &Path) -> R<Self> {
        ensure(s.schema == 1, "unsupported audio mix schema; expected 1")?;
        ensure(
            (1..=MAX_SAMPLES).contains(&s.length_samples),
            "length_samples must be positive and at most 15 minutes at 48 kHz",
        )?;
        let (cue_tracks, cue_marks) = s
            .sound_cues
            .take()
            .map(|c| cues::compile(c, root, s.length_samples))
            .transpose()?
            .unwrap_or_default();
        s.tracks.extend(cue_tracks);
        ensure(
            (1..=128).contains(&s.tracks.len()),
            "audio mix needs 1..=128 tracks",
        )?;
        s.target.check()?;
        let sidechain = s.duck.map(Sidechain::new).transpose()?;
        let effects_sidechain = s.effects_duck.map(Sidechain::new).transpose()?;
        let mut combined = 0;
        let clips = s
            .tracks
            .into_iter()
            .enumerate()
            .map(|(i, t)| {
                let clip = Clip::open(t, root, s.length_samples)
                    .map_err(|e| format!("audio track {i}: {e}"))?;
                combined += clip.source.frames();
                ensure(
                    combined <= MAX_TRACK_SAMPLES,
                    "sum of placed track durations exceeds one hour",
                )?;
                Ok(clip)
            })
            .collect::<R<_>>()?;
        Ok(Self {
            samples: s.length_samples,
            clips,
            sidechain,
            effects_sidechain,
            cue_marks,
            target: s.target,
        })
    }
    fn export(&mut self, path: &Path, stem: Option<Role>) -> R<Report> {
        let mut target = self.target;
        if stem.is_some() {
            target.integrated_lufs = None;
        }
        let scratch = Scratch::new(&std::env::temp_dir(), "audio")?;
        let raw = scratch.0.join("mix.f32");
        let input = self.mix(&raw, stem)?;
        let mut warnings = Vec::new();
        let gain_db = target.gain(input, &mut warnings);
        let mut result = None;
        atomic(path, false, |stage| {
            self.write(&raw, stage, gain_db)?;
            let measured = verify(stage, self.samples, target.true_peak_dbtp)?;
            result = Some(measured);
            Ok(())
        })?;
        let output_measurement = result.ok_or("staged audio verification is missing")?;
        if let Some(target) = target.integrated_lufs {
            if output_measurement
                .integrated_lufs
                .is_none_or(|m| (m - target).abs() > 0.2)
                && warnings.is_empty()
            {
                warnings.push("Measured output did not reach the integrated loudness target within 0.2 LU; the original dynamic range was preserved.");
            }
        }
        Ok(Report {
            command: "audio mix",
            experimental: true,
            output: path.to_owned(),
            rate: RATE,
            channels: 2,
            bits_per_sample: 24,
            samples: self.samples,
            duration_seconds: self.samples as f64 / f64::from(RATE),
            tracks: self.clips.len(),
            target,
            stem,
            sound_cues: std::mem::take(&mut self.cue_marks),
            gain_db,
            input_measurement: input,
            output_measurement,
            warnings,
        })
    }
    fn mix(&mut self, path: &Path, stem: Option<Role>) -> R<Measurement> {
        let mut writer = BufWriter::new(File::create(path)?);
        let mut m = Meter::new()?;
        let mut buses = vec![vec![[0.; 2]; BLOCK]; 3];
        let mut mixed = vec![[0.; 2]; BLOCK];
        let mut bytes = vec![0; BLOCK * 8];
        for offset in (0..self.samples).step_by(BLOCK) {
            let n = ((self.samples - offset) as usize).min(BLOCK);
            for bus in &mut buses {
                bus[..n].fill([0.; 2]);
            }
            for clip in &mut self.clips {
                clip.fill(offset, &mut buses[clip.spec.role.bus()][..n])?;
            }
            for (i, out) in mixed[..n].iter_mut().enumerate() {
                let voice = buses[0][i];
                let duck = self.sidechain.as_mut().map_or(1., |d| d.tick(voice));
                let effects_duck = self
                    .effects_sidechain
                    .as_mut()
                    .map_or(1., |d| d.tick(voice));
                for c in 0..2 {
                    let music = duck * buses[1][i][c];
                    let effects = effects_duck * buses[2][i][c];
                    out[c] = match stem {
                        Some(Role::Speech) => voice[c],
                        Some(Role::Music) => music,
                        Some(Role::Effects) => effects,
                        None => voice[c] + music + effects,
                    };
                }
            }
            for (out, &sample) in bytes.chunks_exact_mut(4).zip(mixed[..n].as_flattened()) {
                out.copy_from_slice(&sample.to_le_bytes());
            }
            m.add(&mixed[..n])?;
            writer.write_all(&bytes[..n * 8])?;
        }
        writer.flush()?;
        m.finish()
    }
    fn write(&self, input: &Path, output: &Path, gain_db: f64) -> R<()> {
        let mut read = BufReader::new(File::open(input)?);
        let mut writer = hound::WavWriter::create(output, wav_spec())?;
        let mut bytes = vec![0; BLOCK * 8];
        let mut mixed = vec![[0.; 2]; BLOCK];
        for offset in (0..self.samples).step_by(BLOCK) {
            let n = ((self.samples - offset) as usize).min(BLOCK);
            read.read_exact(&mut bytes[..n * 8])?;
            for (sample, b) in mixed[..n]
                .as_flattened_mut()
                .iter_mut()
                .zip(bytes.chunks_exact(4))
            {
                *sample = f32::from_le_bytes(b.try_into()?);
            }
            meter::quantize(&mut writer, &mixed[..n], gain_db)?;
        }
        Ok(writer.finalize()?)
    }
}

fn wav_spec() -> hound::WavSpec {
    hound::WavSpec {
        channels: 2,
        sample_rate: RATE,
        bits_per_sample: 24,
        sample_format: hound::SampleFormat::Int,
    }
}

fn verify(path: &Path, length: u64, ceiling: f64) -> R<Measurement> {
    let mut reader = hound::WavReader::open(path)?;
    ensure(
        reader.spec() == wav_spec()
            && u64::from(reader.duration()) == length
            && reader.len() == length as u32 * 2,
        "staged WAV format or duration is wrong",
    )?;
    let mut input = reader.samples::<i32>();
    let mut block = vec![[0.; 2]; BLOCK];
    let mut meter = Meter::new()?;
    for offset in (0..length).step_by(BLOCK) {
        let n = ((length - offset) as usize).min(BLOCK);
        for s in block[..n].as_flattened_mut() {
            let value = input
                .next()
                .ok_or("staged WAV ended before its declared length")??;
            *s = value as f32 / 8_388_608.;
        }
        meter.add(&block[..n])?;
    }
    let measured = meter.finish()?;
    ensure(
        measured.true_peak_dbtp.is_none_or(|p| p <= ceiling + 1e-5),
        "staged WAV exceeds its measured true-peak ceiling",
    )?;
    Ok(measured)
}

#[derive(Serialize)]
struct Report {
    command: &'static str,
    experimental: bool,
    output: PathBuf,
    rate: u32,
    channels: u16,
    bits_per_sample: u16,
    samples: u64,
    duration_seconds: f64,
    tracks: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    stem: Option<Role>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    sound_cues: Vec<cues::Mark>,
    target: Target,
    gain_db: f64,
    input_measurement: Measurement,
    output_measurement: Measurement,
    warnings: Vec<&'static str>,
}

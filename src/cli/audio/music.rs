//! Offline, deterministic synthesis for simple instrumental beds.
use super::{ensure, wav_spec, MAX_SAMPLES, RATE};
use crate::cli::{atomic, sequence, Opt, R};
use serde::{Deserialize, Serialize};
use std::{fs::File, io::Read, path::Path};

const VOICES: usize = 7; // three pad tones, bass, pluck, pulse and percussive tick
const LEVEL: i64 = 32768;
const PCM_MAX: i64 = 8_388_607;
const FREQ_MHZ: [u64; 12] = [
    65406, 69296, 73416, 77782, 82407, 87307, 92500, 97999, 103826, 110000, 116541, 123471,
];
const PROGRESSIONS: [[usize; 4]; 4] = [[0, 5, 3, 4], [0, 3, 5, 4], [5, 3, 0, 4], [0, 4, 5, 3]];
const SCALE: [u8; 7] = [0, 2, 4, 5, 7, 9, 11];
const NOTE_STEPS: [usize; 8] = [0, 2, 1, 2, 0, 1, 2, 1];
const SETUP_LIMIT: u64 = 64 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Spec {
    schema: u32,
    seed: u64,
    length_samples: u64,
    tempo_bpm: u32,
    intensity: u32,
    fade_in_samples: Option<u64>,
    fade_out_samples: Option<u64>,
}

#[derive(Serialize)]
struct Report {
    samples: u64,
    sample_rate: u32,
    channels: u8,
    bits_per_sample: u8,
    peak_sample: i64,
    peak_dbfs: Option<f64>,
    seed: u64,
    tempo_bpm: u32,
    intensity: u32,
    fade_in_samples: u64,
    fade_out_samples: u64,
}

pub(super) fn run(args: &[String]) -> R<()> {
    let settings = Path::new(args.first().ok_or("audio music expects PROJECT.json")?);
    let opt = Opt::parse(&args[1..], &["output", "format"], &[])?;
    let json = opt.json()?;
    let output = Path::new(
        opt.get("output")
            .ok_or("audio music requires --output NEW_BED.wav")?,
    );
    ensure(
        output.extension().and_then(|v| v.to_str()) == Some("wav"),
        "music output must use .wav",
    )?;
    ensure(
        !sequence::exists(output)?,
        "music output already exists; choose a new path",
    )?;
    let meta = settings.metadata()?;
    ensure(
        meta.is_file() && meta.len() <= SETUP_LIMIT,
        "music project must be a regular JSON file at most 64 KiB",
    )?;
    let mut bytes = Vec::new();
    File::open(settings)?
        .take(SETUP_LIMIT + 1)
        .read_to_end(&mut bytes)?;
    ensure(
        bytes.len() as u64 <= SETUP_LIMIT,
        "music project exceeds its byte budget",
    )?;
    let spec: Spec = serde_json::from_slice(&bytes)?;
    let mut synth = Synth::new(spec)?;
    let mut peak = 0i64;
    atomic(output, false, |stage| {
        let mut wav = hound::WavWriter::create(stage, wav_spec())?;
        for i in 0..synth.spec.length_samples {
            for v in synth.sample(i) {
                peak = peak.max(v.abs());
                wav.write_sample(v as i32)?;
            }
        }
        wav.finalize()?;
        let check = hound::WavReader::open(stage)?;
        ensure(
            check.spec() == wav_spec() && u64::from(check.duration()) == synth.spec.length_samples,
            "staged music WAV has the wrong format or length",
        )?;
        ensure(
            peak * 5 <= PCM_MAX,
            "music exceeded its sample headroom budget",
        )?;
        Ok(())
    })?;
    let report = Report {
        samples: synth.spec.length_samples,
        sample_rate: RATE,
        channels: 2,
        bits_per_sample: 24,
        peak_sample: peak,
        peak_dbfs: (peak > 0).then(|| 20. * (peak as f64 / PCM_MAX as f64).log10()),
        seed: synth.spec.seed,
        tempo_bpm: synth.spec.tempo_bpm,
        intensity: synth.spec.intensity,
        fade_in_samples: synth.fade_in,
        fade_out_samples: synth.fade_out,
    };
    if json {
        println!("{}", serde_json::to_string(&report)?);
    } else {
        println!(
            "{}: {} stereo samples per channel at {RATE} Hz, signed 24-bit PCM",
            output.display(),
            report.samples
        );
        match report.peak_dbfs {
            Some(peak) => println!("Sample peak {peak:.2} dBFS; seed {}", report.seed),
            None => println!("Silent output; seed {}", report.seed),
        }
    }
    Ok(())
}

// Integer-only render path: no recordings, external synth, platform sin(), or rand dependency.
// This generator is for musical variation, not for security.
struct Random(u64);
impl Random {
    fn next(&mut self, count: u32) -> u32 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        ((self.0 >> 32) as u32) % count
    }
}

#[derive(Clone, Copy, Default)]
struct Note {
    start: u64,
    end: u64,
    phase: u32,
    step: u32,
    gain: i64,
    pan: i64,
    color: u8,
}

fn sine(phase: u32) -> i64 {
    let x = i64::from((phase >> 15) & 0xffff);
    let mag = (x * (65536 - x)) >> 15;
    if phase >> 31 == 0 {
        mag
    } else {
        -mag
    }
}

fn step(note: u8) -> u32 {
    let freq = FREQ_MHZ[usize::from(note % 12)] << (note / 12);
    ((freq << 32) / (u64::from(RATE) * 1000)) as u32
}

impl Note {
    fn render(&mut self, i: u64, mix: &mut [i64; 2]) {
        if i >= self.end || self.gain == 0 {
            return;
        }
        let p = self.phase;
        self.phase = p.wrapping_add(self.step);
        let base = sine(p);
        let tone = match self.color {
            1 => (3 * base + sine(p.wrapping_mul(2))) / 4,
            2 => (5 * base + sine(p.wrapping_mul(3))) / 6,
            3 => (base + sine(p.wrapping_mul(7)) + sine(p.wrapping_mul(11))) / 3,
            _ => base,
        };
        let age = i - self.start;
        let tail = self.end - 1 - i;
        let (attack, release) = match self.color {
            0 => (900, 4500),
            1 => (270, 5100),
            _ => (200, 1700),
        };
        let env = (age * LEVEL as u64 / attack)
            .min(tail * LEVEL as u64 / release)
            .min(LEVEL as u64) as i64;
        let v = (tone * env / LEVEL) * self.gain / LEVEL;
        mix[0] += v * (100 - self.pan) / 100;
        mix[1] += v * (100 + self.pan) / 100;
    }
}

struct Synth {
    spec: Spec,
    rng: Random,
    progression: [usize; 4],
    key: u8,
    notes: [Note; VOICES],
    next_eighth: u64,
    eighth: u64,
    chord: [u8; 3],
    fade_in: u64,
    fade_out: u64,
}

impl Synth {
    fn new(spec: Spec) -> R<Self> {
        ensure(spec.schema == 1, "music project schema must be 1")?;
        ensure(
            (4800..=MAX_SAMPLES).contains(&spec.length_samples),
            "music length_samples must be 4800..=43200000 (15 minutes)",
        )?;
        ensure(
            (45..=200).contains(&spec.tempo_bpm),
            "music tempo_bpm must be 45..=200",
        )?;
        ensure(spec.intensity <= 100, "music intensity must be 0..=100")?;
        let default_in = (spec.length_samples / 8).clamp(1, 960);
        let default_out = (spec.length_samples / 4).clamp(1, 9600);
        let fade_in = spec.fade_in_samples.unwrap_or(default_in);
        let fade_out = spec.fade_out_samples.unwrap_or(default_out);
        ensure(
            fade_in < spec.length_samples
                && fade_out < spec.length_samples
                && fade_in + fade_out < spec.length_samples,
            "music fades must leave at least one un-faded sample",
        )?;
        let mut rng = Random(spec.seed);
        let key = rng.next(7) as u8;
        let progression = PROGRESSIONS[rng.next(PROGRESSIONS.len() as u32) as usize];
        Ok(Self {
            spec,
            rng,
            progression,
            key,
            notes: [Note::default(); VOICES],
            next_eighth: 0,
            eighth: 0,
            chord: [0; 3],
            fade_in,
            fade_out,
        })
    }

    fn grid(&self, eighth: u64) -> u64 {
        eighth * u64::from(RATE) * 30 / u64::from(self.spec.tempo_bpm)
    }

    fn pitch(&self, degree: usize) -> u8 {
        self.key + SCALE[degree % 7] + 12 * (degree / 7) as u8
    }

    fn slot(&mut self, now: u64) {
        let e = self.eighth;
        let next = self.grid(e + 1);
        self.next_eighth = next;
        self.eighth += 1;
        let energy = i64::from(self.spec.intensity);
        let note = |pitch, end, gain, pan, color| Note {
            start: now,
            end,
            phase: 0,
            step: step(pitch),
            gain,
            pan,
            color,
        };
        if e % 8 == 0 {
            let root = self.progression[(e as usize / 8) % self.progression.len()];
            self.chord = [self.pitch(root), self.pitch(root + 2), self.pitch(root + 4)];
            for (index, (pitch, pan)) in self.chord.into_iter().zip([-24, 0, 24]).enumerate() {
                self.notes[index] = note(pitch + 12, self.grid(e + 8), 480 + 2 * energy, pan, 0);
            }
        }
        if e % 2 == 0 {
            let tone = if e % 8 == 6 {
                self.chord[2]
            } else {
                self.chord[0]
            };
            self.notes[3] = note(
                tone,
                now + (self.grid(e + 2) - now) * 4 / 5,
                1150 + 5 * energy,
                0,
                1,
            );
            self.notes[5] = note(
                0,
                now + 4600,
                if e % 4 == 0 { 12 * energy } else { 7 * energy },
                0,
                0,
            );
        }
        let variation = self.rng.next(12) as usize;
        let pick = (NOTE_STEPS[e as usize % 8] + usize::from(variation == 0)) % 3;
        self.notes[4] = note(
            self.chord[pick] + 24,
            now + (next - now) * 3 / 4,
            690 + 7 * energy,
            if e % 2 == 0 { -14 } else { 16 },
            2,
        );
        if e % 2 == 1 {
            self.notes[6] = note(
                32 + variation as u8 % 5,
                now + 2300,
                4 * energy,
                if e % 4 == 1 { 30 } else { -28 },
                3,
            );
        }
    }

    fn sample(&mut self, i: u64) -> [i64; 2] {
        if i == self.next_eighth {
            self.slot(i);
        }
        let mut mix = [0; 2];
        for note in &mut self.notes {
            note.render(i, &mut mix);
        }
        let tail = self.spec.length_samples - 1 - i;
        let fade = |pos: u64, len: u64| -> i64 {
            if len == 0 || pos >= len {
                LEVEL
            } else {
                (pos * LEVEL as u64 / len) as i64
            }
        };
        let master = fade(i, self.fade_in).min(fade(tail, self.fade_out));
        mix.map(|v| v * master * PCM_MAX / (LEVEL * LEVEL))
    }
}

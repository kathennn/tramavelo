use super::{ensure, Stereo, R, RATE};
use std::{collections::VecDeque, fs::File, io::BufReader, path::Path, sync::OnceLock};

const TAPS: usize = 32;
const FIRST: i64 = -(TAPS as i64 / 2 - 1);
const LAST: i64 = TAPS as i64 / 2;
const PHASES: usize = 160; // 48,000 / 44,100 = 160 / 147.
const STEP: u64 = 147;

pub(super) struct Wav {
    reader: hound::WavReader<BufReader<File>>,
    count: u64,
    stereo: bool,
    scale: f32,
    index: u64,
    from: u64,
    buf: VecDeque<Stereo>,
}

impl Wav {
    pub(super) fn open(path: &Path, start: u32, count: Option<u32>) -> R<Self> {
        let meta = path.metadata()?;
        ensure(
            meta.is_file() && meta.len() <= 512 << 20,
            "PCM input must be a regular WAV file at most 512 MiB",
        )?;
        let mut reader = hound::WavReader::open(path)?;
        let f = reader.spec();
        ensure(
            f.sample_format == hound::SampleFormat::Int
                && matches!(f.bits_per_sample, 16 | 24 | 32)
                && matches!(f.channels, 1 | 2)
                && matches!(f.sample_rate, 44_100 | RATE),
            "expected mono/stereo integer PCM WAV (16/24/32-bit, 44.1/48 kHz)",
        )?;
        let available = reader
            .duration()
            .checked_sub(start)
            .ok_or("trim starts after the input")?;
        let count = count.unwrap_or(available);
        ensure(
            count > 0 && count <= available,
            "trim must select samples within the input WAV",
        )?;
        reader.seek(start)?;
        Ok(Self {
            reader,
            count: u64::from(count),
            stereo: f.channels == 2,
            scale: (1u64 << (f.bits_per_sample - 1)) as f32,
            index: 0,
            from: 0,
            buf: VecDeque::with_capacity(TAPS),
        })
    }

    pub(super) fn frames(&self) -> u64 {
        if self.reader.spec().sample_rate == RATE {
            self.count
        } else {
            (self.count * PHASES as u64 + STEP / 2) / STEP
        }
    }

    fn read_one(&mut self) -> R<Stereo> {
        let mut samples = self.reader.samples::<i32>();
        let left = samples
            .next()
            .ok_or("WAV data ended before the requested trim")?? as f32
            / self.scale;
        let right = if self.stereo {
            samples
                .next()
                .ok_or("WAV data ended before the requested trim")?? as f32
                / self.scale
        } else {
            left
        };
        self.index += 1;
        Ok([left, right])
    }

    pub(super) fn next_at(&mut self, k: u64) -> R<Stereo> {
        if self.reader.spec().sample_rate == RATE {
            debug_assert_eq!(k, self.index);
            return self.read_one();
        }
        let t = k * STEP;
        let center = (t / PHASES as u64) as i64;
        let from = (center + FIRST).max(0) as u64;
        let to = ((center + LAST) as u64 + 1).min(self.count);
        while self.from < from {
            self.buf.pop_front();
            self.from += 1;
        }
        while self.index < to {
            let sample = self.read_one()?;
            self.buf.push_back(sample);
        }
        let weights = &filters()[(t % PHASES as u64) as usize];
        let mut sample = [0.; 2];
        for (i, &coef) in weights.iter().enumerate() {
            let source = center + FIRST + i as i64;
            if source >= from as i64 {
                if let Some(x) = self.buf.get((source as u64 - from) as usize) {
                    sample[0] += coef * x[0];
                    sample[1] += coef * x[1];
                }
            }
        }
        Ok(sample)
    }
}

// Zero-phase Blackman-windowed sinc; 160 fractional phases preserve the exact
// 147/160 clock. The cropped clip is zero outside its trim. Do not feed earlier
// or later WAV samples to the filter or they would bleed through an edit.
fn filters() -> &'static [[f32; TAPS]; PHASES] {
    static TABLE: OnceLock<[[f32; TAPS]; PHASES]> = OnceLock::new();
    TABLE.get_or_init(|| {
        std::array::from_fn(|phase| {
            use std::f64::consts::PI;
            let fraction = phase as f64 / PHASES as f64;
            let weights: [f64; TAPS] = std::array::from_fn(|i| {
                let x = FIRST as f64 + i as f64 - fraction;
                let a = PI * x;
                let window = 0.42 + 0.5 * (a / 16.).cos() + 0.08 * (a / 8.).cos();
                if x.abs() >= 16. {
                    0.
                } else if x == 0. {
                    1.
                } else {
                    window * a.sin() / a
                }
            });
            let sum: f64 = weights.iter().sum();
            weights.map(|w| (w / sum) as f32)
        })
    })
}

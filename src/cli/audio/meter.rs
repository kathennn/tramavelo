use super::{ensure, Stereo, R, RATE};
use ebur128::{EbuR128, Mode};
use serde::Serialize;
use std::io::Write;

const PCM_SCALE: f64 = 8_388_608.0;
const PEAK_MARGIN_DB: f64 = 0.02;

pub(super) fn amplitude(db: f64) -> f64 {
    10_f64.powf(db / 20.)
}
fn db(a: f64) -> Option<f64> {
    (a > 0.).then(|| 20. * a.log10())
}

#[derive(Clone, Copy, Debug, Serialize)]
pub(super) struct Measurement {
    pub(super) integrated_lufs: Option<f64>,
    pub(super) sample_peak_dbfs: Option<f64>,
    pub(super) true_peak_dbtp: Option<f64>,
}

pub(super) struct Meter(EbuR128);
impl Meter {
    pub(super) fn new() -> R<Self> {
        Ok(Self(EbuR128::new(2, RATE, Mode::I | Mode::TRUE_PEAK)?))
    }
    pub(super) fn add(&mut self, samples: &[Stereo]) -> R<()> {
        Ok(self.0.add_frames_f32(samples.as_flattened())?)
    }
    pub(super) fn finish(mut self) -> R<Measurement> {
        let integrated = self.0.loudness_global()?;
        // Empty frames after the physical end flush the true-peak interpolator,
        // but do not participate in the integrated loudness gate.
        self.add(&[[0.; 2]; 64])?;
        Ok(Measurement {
            integrated_lufs: integrated.is_finite().then_some(integrated),
            sample_peak_dbfs: db(self.0.sample_peak(0)?.max(self.0.sample_peak(1)?)),
            true_peak_dbtp: db(self.0.true_peak(0)?.max(self.0.true_peak(1)?)),
        })
    }
}

#[derive(serde::Deserialize, Serialize, Clone, Copy)]
#[serde(deny_unknown_fields, default)]
pub(super) struct Target {
    pub(super) integrated_lufs: Option<f64>,
    pub(super) true_peak_dbtp: f64,
}
impl Default for Target {
    fn default() -> Self {
        Self {
            integrated_lufs: None,
            true_peak_dbtp: -1.,
        }
    }
}
impl Target {
    pub(super) fn check(self) -> R<()> {
        ensure(
            self.integrated_lufs
                .is_none_or(|l| (-50. ..=-5.).contains(&l)),
            "integrated_lufs target must be between -50 and -5",
        )?;
        ensure(
            (-20. ..=0.).contains(&self.true_peak_dbtp),
            "true_peak_dbtp ceiling must be between -20 and 0",
        )
    }
    pub(super) fn gain(self, m: Measurement, warnings: &mut Vec<&'static str>) -> f64 {
        let requested = match (self.integrated_lufs, m.integrated_lufs) {
            (Some(wanted), Some(current)) => wanted - current,
            (Some(_), None) => {
                warnings.push("Integrated loudness is unavailable for silence, audio below the gate or audio under 400 ms; no loudness gain applied.");
                0.
            }
            (None, _) => 0.,
        };
        let allowed = m
            .true_peak_dbtp
            .map_or(f64::INFINITY, |p| self.true_peak_dbtp - p - PEAK_MARGIN_DB);
        if requested > allowed {
            warnings.push(if self.integrated_lufs.is_some() && m.integrated_lufs.is_some() {
                "Loudness target cannot be reached without exceeding the true-peak ceiling; peak-safe gain applied."
            } else { "Gain reduced to respect the true-peak ceiling." });
        }
        requested.min(allowed)
    }
}

pub(super) fn quantize<W: Write + std::io::Seek>(
    output: &mut hound::WavWriter<W>,
    samples: &[Stereo],
    gain_db: f64,
) -> R<()> {
    let gain = amplitude(gain_db);
    for &s in samples.as_flattened() {
        let code = (s as f64 * gain * PCM_SCALE).round();
        ensure(
            (-PCM_SCALE..PCM_SCALE).contains(&code),
            "internal error: gain would clip a PCM sample",
        )?;
        output.write_sample(code as i32)?;
    }
    Ok(())
}

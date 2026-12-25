use serde_json::{json, Value};
use std::{
    f64::consts::TAU,
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

static NEXT: AtomicUsize = AtomicUsize::new(0);
const RATE: u32 = 48_000;
struct TestDir(PathBuf);
impl TestDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "tramavelo-audio-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::create_dir(path.join("empty-path")).unwrap();
        Self(path)
    }
    fn wav(
        &self,
        file: &str,
        rate: u32,
        count: u32,
        channels: u16,
        sample: impl Fn(u32, u16) -> f64,
    ) {
        let mut w = hound::WavWriter::create(
            self.0.join(file),
            hound::WavSpec {
                channels,
                sample_rate: rate,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for i in 0..count {
            for c in 0..channels {
                w.write_sample((32768. * sample(i, c)).round() as i16)
                    .unwrap();
            }
        }
        w.finalize().unwrap();
    }
    fn store(&self, file: &str, config: &Value) {
        fs::write(self.0.join(file), serde_json::to_vec(config).unwrap()).unwrap();
    }
    fn cmd(&self, args: &[&str], no_tools: bool) -> Output {
        let mut c = Command::new(env!("CARGO_BIN_EXE_tramavelo"));
        if no_tools {
            c.env("PATH", self.0.join("empty-path"));
        }
        c.current_dir(&self.0).args(args).output().unwrap()
    }
    fn mix(&self, config: &Value, output: &str) -> Value {
        self.store("mix.json", config);
        serde_json::from_slice(&ok(self.cmd(
            &[
                "audio", "mix", "mix.json", "--output", output, "--format", "json",
            ],
            true,
        )))
        .unwrap()
    }
    fn music(&self, config: &Value, output: &str) -> Value {
        self.store("bed.json", config);
        serde_json::from_slice(&ok(self.cmd(
            &[
                "audio", "music", "bed.json", "--output", output, "--format", "json",
            ],
            true,
        )))
        .unwrap()
    }
    fn pcm(&self, basename: &str) -> Vec<[f64; 2]> {
        let mut reader = hound::WavReader::open(self.0.join(basename)).unwrap();
        let spec = reader.spec();
        assert_eq!(
            (spec.sample_rate, spec.channels, spec.bits_per_sample),
            (RATE, 2, 24)
        );
        let mut s = reader.samples::<i32>();
        std::iter::from_fn(|| {
            let a = s.next()?.unwrap();
            let b = s.next().unwrap().unwrap();
            Some([a as f64 / 8_388_608., b as f64 / 8_388_608.])
        })
        .collect()
    }
}
impl Drop for TestDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn ok(o: Output) -> Vec<u8> {
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    o.stdout
}
fn fails(o: Output, message: &str) {
    assert!(
        !o.status.success() && String::from_utf8_lossy(&o.stderr).contains(message),
        "{}",
        String::from_utf8_lossy(&o.stderr)
    );
}
fn rms(pcm: &[[f64; 2]], a: usize, b: usize, channel: usize) -> f64 {
    (pcm[a..b]
        .iter()
        .map(|v| v[channel] * v[channel])
        .sum::<f64>()
        / (b - a) as f64)
        .sqrt()
}

#[test]
fn premixes_trim_offsets_fades_and_linked_ducking() {
    let dir = TestDir::new();
    dir.wav("voice.wav", RATE, 26_000, 2, |i, c| {
        if i < 2000 {
            -0.65
        } else if c == 0 {
            0.35 * (TAU * i as f64 / 48.).sin()
        } else {
            0.
        }
    });
    dir.wav("music.wav", 44_100, 132_300, 1, |j, _| {
        0.12 * (TAU * 250. * j as f64 / 44_100.).sin()
    });
    dir.wav("effects.wav", RATE, 1000, 2, |i, c| {
        if i == 234 && c == 1 {
            0.5
        } else {
            0.
        }
    });
    let config = json!({"schema":1,"length_samples":144000,"tracks":[
        {"path":"voice.wav","role":"speech","at":24000,"source_start":2000,"source_count":24000,"fade_in_samples":480,"fade_out_samples":480},
        {"path":"music.wav","role":"music","fade_in_samples":4800,"fade_out_samples":4800},
        {"path":"effects.wav","role":"effects","at":34000,"source_start":210,"source_count":64,"gain_db":-6.020599913279624}
    ],"duck":{"threshold_dbfs":-30,"amount_db":12,"attack_ms":10,"release_ms":55}});
    let report = dir.mix(&config, "ducked.wav");
    let mut without = config.clone();
    without["tracks"].as_array_mut().unwrap().pop();
    dir.mix(&without, "no-fx.wav");
    let mut dry = without;
    dry.as_object_mut().unwrap().remove("duck");
    dir.mix(&dry, "dry.wav");
    let ducked = dir.pcm("ducked.wav");
    let baseline = dir.pcm("no-fx.wav");
    let dry_samples = dir.pcm("dry.wav");
    assert_eq!(report["samples"], 144000);
    assert_eq!(report["gain_db"], 0.);
    assert_eq!(ducked.len(), 144000);
    let different = ducked
        .iter()
        .zip(&baseline)
        .enumerate()
        .filter_map(|(i, (a, b))| (a != b).then_some(i))
        .collect::<Vec<_>>();
    assert_eq!(different, [34024]);
    assert_eq!(ducked[34024][0], baseline[34024][0]);
    assert!((ducked[34024][1] - baseline[34024][1] - 0.25).abs() < 2e-7);
    assert_eq!(ducked[0], [0., 0.]);
    assert_eq!(ducked[143999], [0., 0.]);
    assert_eq!(ducked[23999][0], ducked[23999][1]);
    assert_eq!(ducked[24000][0], ducked[24000][1]); // first fade-in sample
    assert_eq!(ducked[47999][0], ducked[47999][1]); // last fade-out sample
    assert!(rms(&ducked, 0, 480, 1) < 0.1 * rms(&ducked, 9600, 12000, 1));
    let ratio = rms(&ducked, 35000, 44000, 1) / rms(&dry_samples, 35000, 44000, 1);
    assert!((20. * ratio.log10() + 12.).abs() < 0.4);
    let recovered = rms(&ducked, 78000, 84000, 1) / rms(&dry_samples, 78000, 84000, 1);
    assert!((recovered - 1.).abs() < 0.01);
    assert!(
        report["output_measurement"]["true_peak_dbtp"]
            .as_f64()
            .unwrap()
            < -1.
    );
}

#[test]
fn resampled_trim_keeps_the_sample_anchor() {
    let dir = TestDir::new();
    dir.wav("source.wav", 44100, 3000, 1, |i, _| {
        if [4, 1475, 2200].contains(&i) {
            0.5
        } else {
            0.
        }
    });
    dir.mix(
        &json!({"schema":1,"length_samples":5000,"tracks":[
            {"path":"source.wav","role":"effects","at":113,"source_start":5,"source_count":2000}
        ]}),
        "mix.wav",
    );
    let out = dir.pcm("mix.wav");
    assert!(out[..113].iter().all(|s| *s == [0., 0.]));
    let peaks = out
        .iter()
        .enumerate()
        .filter(|(_, s)| s[0] > 0.49)
        .map(|(i, _)| i)
        .collect::<Vec<_>>();
    assert_eq!(peaks, [1713]); // 113 + (1475-5)*160/147
    assert!(out[113 + (2000 * 160 + 73) / 147..]
        .iter()
        .all(|s| *s == [0., 0.]));
    assert!(out.iter().all(|s| s[0] == s[1]));
}

#[test]
fn measures_loudness_and_keeps_peaks_safe_without_clipping() {
    let dir = TestDir::new();
    dir.wav("steady.wav", RATE, RATE * 2, 1, |i, _| {
        0.10 * (TAU * i as f64 / 48.).sin()
    });
    dir.wav("peak.wav", RATE, RATE * 2, 1, |i, _| {
        if i == 34500 {
            0.90
        } else {
            0.
        }
    });
    let mut config = json!({"schema":1,"length_samples":96000,"tracks":[{"path":"steady.wav","role":"speech"}],
        "target":{"integrated_lufs":-18,"true_peak_dbtp":-1}});
    let target = dir.mix(&config, "target.wav");
    assert!(
        (target["output_measurement"]["integrated_lufs"]
            .as_f64()
            .unwrap()
            + 18.)
            .abs()
            < 0.15
    );
    assert_eq!(target["warnings"], json!([]));
    let peak = json!({"path":"peak.wav","role":"effects","gain_db":6.});
    config["tracks"].as_array_mut().unwrap().push(peak);
    let limited = dir.mix(&config, "limited.wav");
    assert!(
        limited["input_measurement"]["true_peak_dbtp"]
            .as_f64()
            .unwrap()
            > 0.
    );
    assert!(
        limited["output_measurement"]["true_peak_dbtp"]
            .as_f64()
            .unwrap()
            <= -1.
    );
    assert!(
        limited["output_measurement"]["integrated_lufs"]
            .as_f64()
            .unwrap()
            < -18.5
    );
    assert!(limited["warnings"][0]
        .as_str()
        .unwrap()
        .contains("Loudness target cannot be reached"));
    assert!(dir
        .pcm("limited.wav")
        .iter()
        .flatten()
        .all(|s| s.abs() < 1.));

    // Independent implementation of BS.1770 as a test oracle, not a mixer dependency.
    let oracle = Command::new("ffmpeg")
        .current_dir(&dir.0)
        .args([
            "-nostdin",
            "-v",
            "info",
            "-i",
            "target.wav",
            "-af",
            "ebur128=peak=true",
            "-f",
            "null",
            "-",
        ])
        .output();
    if let Ok(o) = oracle {
        assert!(o.status.success());
        let stderr = String::from_utf8_lossy(&o.stderr);
        let summary = stderr.rsplit_once("Summary:").unwrap().1;
        let lufs: f64 = summary
            .lines()
            .find_map(|x| x.trim().strip_prefix("I:"))
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            (lufs
                - target["output_measurement"]["integrated_lufs"]
                    .as_f64()
                    .unwrap())
            .abs()
                <= 0.15
        );
    } else {
        assert!(
            std::env::var_os("TRAMAVELO_REQUIRE_FFMPEG").is_none(),
            "FFmpeg required in this test run"
        );
    }
}

#[test]
fn silent_short_mix_is_finite_and_failures_do_not_publish() {
    let dir = TestDir::new();
    dir.wav("silence.wav", RATE, 1000, 1, |_, _| 0.);
    let mut config = json!({"schema":1,"length_samples":1000,"tracks":[{"path":"silence.wav","role":"speech"}],"target":{"integrated_lufs":-18}});
    let report = dir.mix(&config, "silence-out.wav");
    assert!(report["output_measurement"]["integrated_lufs"].is_null());
    assert!(report["output_measurement"]["true_peak_dbtp"].is_null());
    assert_eq!(report["gain_db"], 0.);
    assert!(report["warnings"][0]
        .as_str()
        .unwrap()
        .contains("unavailable"));
    let original = fs::read(dir.0.join("silence-out.wav")).unwrap();
    let run = |target: &str| dir.cmd(&["audio", "mix", "mix.json", "--output", target], true);
    fails(run("silence-out.wav"), "already exists");
    assert_eq!(original, fs::read(dir.0.join("silence-out.wav")).unwrap());
    config["tracks"][0]["fade_in_samples"] = json!(1000);
    config["tracks"][0]["fade_out_samples"] = json!(1);
    dir.store("mix.json", &config);
    fails(run("failed.wav"), "fades cannot overlap");
    config["tracks"][0]
        .as_object_mut()
        .unwrap()
        .remove("fade_out_samples");
    config["tracks"][0]["path"] = json!("../silence.wav");
    dir.store("mix.json", &config);
    fails(run("failed.wav"), "WAV paths must be relative");
    config["tracks"][0]["path"] = json!("broken.wav");
    let mut bad = fs::read(dir.0.join("silence.wav")).unwrap();
    bad.truncate(bad.len() - 5);
    fs::write(dir.0.join("broken.wav"), bad).unwrap();
    dir.store("mix.json", &config);
    fails(run("failed.wav"), "read enough bytes");
    assert!(!dir.0.join("failed.wav").exists());
    assert!(!fs::read_dir(&dir.0).unwrap().any(|d| d
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with(".render-temp")));
}

#[test]
fn music_wav_is_exact_repeatable_and_keeps_headroom() {
    let dir = TestDir::new();
    let mut config = json!({"schema":1,"seed":7361,"tempo_bpm":113,"length_samples":432017,
        "intensity":100,"fade_in_samples":14000,"fade_out_samples":25000});
    let report = dir.music(&config, "bed.wav");
    let repeated = dir.music(&config, "repeat.wav");
    let bytes = fs::read(dir.0.join("bed.wav")).unwrap();
    assert_eq!(bytes, fs::read(dir.0.join("repeat.wav")).unwrap());
    assert_eq!(report, repeated);
    let track = dir.pcm("bed.wav");
    assert_eq!(track.len(), 432017);
    assert_eq!(report["samples"], track.len());
    assert_eq!(track[0], [0.; 2]);
    assert_eq!(track[track.len() - 1], [0.; 2]);
    assert!(track.iter().any(|p| p[0] != p[1]));
    let peak = track.iter().flatten().map(|x| x.abs()).fold(0., f64::max);
    assert!(peak > 0.05 && peak <= 0.2);
    assert!((20. * peak.log10() - report["peak_dbfs"].as_f64().unwrap()).abs() < 0.00001);
    assert!(rms(&track, 100, 1500, 0) < rms(&track, 14000, 15400, 0) / 3.);
    assert!(
        rms(&track, track.len() - 1500, track.len(), 0)
            < rms(&track, track.len() - 30000, track.len() - 28500, 0) / 3.
    );
    config["seed"] = json!(7362);
    dir.music(&config, "another.wav");
    assert_ne!(bytes, fs::read(dir.0.join("another.wav")).unwrap());
    let run = |target| dir.cmd(&["audio", "music", "bed.json", "--output", target], true);
    fails(run("bed.wav"), "already exists");
    assert_eq!(bytes, fs::read(dir.0.join("bed.wav")).unwrap());
    config["fade_out_samples"] = json!(432017);
    dir.store("bed.json", &config);
    fails(run("bad.wav"), "leave at least one un-faded sample");
    assert!(!dir.0.join("bad.wav").exists());
}

#[test]
fn one_mix_is_usable_by_the_timeline() {
    let dir = TestDir::new();
    dir.wav("note.wav", 44100, 44100, 1, |i, _| {
        0.15 * (TAU * 1000. * i as f64 / 44_100.).sin()
    });
    dir.music(
        &json!({"schema":1,"seed":27,"tempo_bpm":98,"length_samples":48000,"intensity":45}),
        "bed.wav",
    );
    dir.mix(
        &json!({"schema":1,"length_samples":48000,"tracks":[
            {"path":"note.wav","role":"speech"},
            {"path":"bed.wav","role":"music","gain_db":-3.}
        ], "duck":{"amount_db":6.}}),
        "mix.wav",
    );
    tramavelo::render::save(
        &dir.0.join("still.png"),
        32,
        32,
        &[35, 120, 190].repeat(32 * 32),
    )
    .unwrap();
    dir.store("cut.json",&json!({"schema":1,"width":32,"height":32,"fps":30,"audio":"mix.wav",
        "sources":{"still":{"kind":"still","path":"still.png"}},"clips":[{"source":"still","count":30}]}));
    let exists = |name: &str| {
        Path::new(&dir.0)
            .join(name)
            .metadata()
            .is_ok_and(|m| m.len() > 0)
    };
    if Command::new("ffmpeg")
        .arg("-version")
        .output()
        .is_ok_and(|o| o.status.success())
        && Command::new("ffprobe")
            .arg("-version")
            .output()
            .is_ok_and(|o| o.status.success())
    {
        ok(dir.cmd(
            &["timeline", "export", "cut.json", "--output", "ffmpeg.mp4"],
            false,
        ));
        assert!(exists("ffmpeg.mp4"));
    } else {
        assert!(
            std::env::var_os("TRAMAVELO_REQUIRE_FFMPEG").is_none(),
            "FFmpeg and ffprobe required in this test run"
        );
    }
    #[cfg(feature = "native-media")]
    {
        ok(dir.cmd(
            &[
                "timeline",
                "export",
                "cut.json",
                "--media",
                "native",
                "--output",
                "native.mp4",
            ],
            true,
        ));
        assert!(exists("native.mp4"));
    }
}

#[test]
fn intersample_peaks_matter_even_when_pcm_samples_are_below_the_ceiling() {
    let dir = TestDir::new();
    let path = dir.0.join("peaks.wav");
    let mut wav = hound::WavWriter::create(
        &path,
        hound::WavSpec {
            channels: 1,
            sample_rate: RATE,
            bits_per_sample: 32,
            sample_format: hound::SampleFormat::Int,
        },
    )
    .unwrap();
    for i in 0..RATE {
        // A 12 kHz tone at 45 degrees: no PCM sample hits the real crest.
        let sample = 0.98 * (TAU * (i as f64 / 4. + 1. / 8.)).sin();
        wav.write_sample((sample * (1u64 << 31) as f64).round() as i32)
            .unwrap();
    }
    wav.finalize().unwrap();
    let report = dir.mix(&json!({"schema":1,"length_samples":48000,"tracks":[{"path":"peaks.wav","role":"effects"}]}),"out.wav");
    let m = &report["input_measurement"];
    assert!(m["sample_peak_dbfs"].as_f64().unwrap() < -2.);
    assert!(m["true_peak_dbtp"].as_f64().unwrap() > -1.);
    assert!(report["gain_db"].as_f64().unwrap() < 0.);
    assert!(
        report["output_measurement"]["true_peak_dbtp"]
            .as_f64()
            .unwrap()
            <= -1.
    );
}

#[test]
fn local_sound_cues_follow_edit_events_and_keep_three_peak_safe_stems() {
    let d = TestDir::new();
    d.wav("speech.wav", RATE, 96_000, 1, |i, _| {
        if (8000..55_000).contains(&i) {
            0.25 * (TAU * 210. * i as f64 / 48_000.).sin()
        } else {
            0.
        }
    });
    d.wav("music.wav", RATE, 96_000, 1, |i, _| {
        0.035 * (TAU * 90. * i as f64 / 48_000.).sin()
    });
    d.wav("hit.wav", RATE, 4800, 1, |i, _| {
        0.6 * (TAU * 750. * (i + 1) as f64 / 48_000.).sin()
    });
    d.store(
        "library.json",
        &json!({"schema":1,"sounds":[{"id":"radio","path":"hit.wav"}]}),
    );
    let project = json!({"schema":1,"length_samples":96_000,"tracks":[{"path":"speech.wav","role":"speech"},{"path":"music.wav","role":"music"}],
            "effects_duck":{"threshold_dbfs":-35,"amount_db":18,"attack_ms":3,"release_ms":55},
            "sound_cues":{"library":"library.json","events":[{"id":"reveal","frame":20,"fps":25}],
            "placements":[{"cue":"radio","event":"reveal","offset_samples":-11,"gain_db":-6},{"cue":"radio","at":75_001,"gain_db":-6}]}});
    let r = d.mix(&project, "master.wav");
    assert_eq!(
        r["sound_cues"],
        json!([
             {"cue":"radio","event":"reveal","start_sample":38_389,"end_sample":43_189},
             {"cue":"radio","event":null,"start_sample":75_001,"end_sample":79_801}
        ])
    );
    assert_eq!(r["duration_seconds"], 2.);
    let stem = |name: &str, out: &str| {
        let v: Value = serde_json::from_slice(&ok(d.cmd(
            &[
                "audio", "mix", "mix.json", "--stem", name, "--output", out, "--format", "json",
            ],
            true,
        )))
        .unwrap();
        assert_eq!(v["stem"], name);
        assert_eq!(v["samples"], 96_000);
        assert!(v["output_measurement"]["true_peak_dbtp"].as_f64().unwrap() <= -1.);
        d.pcm(out)
    };
    let voice = stem("speech", "voice-track.wav");
    let music = stem("music", "music-track.wav");
    let effects = stem("effects", "fx-track.wav");
    let master = d.pcm("master.wav");
    assert!(r["output_measurement"]["true_peak_dbtp"].as_f64().unwrap() <= -1.);
    assert!(effects
        .iter()
        .enumerate()
        .all(
            |(i, v)| ((38_389..43_189).contains(&i) || (75_001..79_801).contains(&i))
                || *v == [0.; 2]
        ));
    assert_ne!(effects[38_389], [0.; 2]);
    assert_ne!(effects[75_001], [0.; 2]);
    let energy =
        |range: std::ops::Range<usize>| effects[range].iter().map(|s| s[0] * s[0]).sum::<f64>();
    assert!(
        energy(38_389..43_189) * 40. < energy(75_001..79_801),
        "the same cue stays below speech but remains audible in the clear"
    );
    assert!(master.iter().enumerate().all(|(i, v)| (v[0]
        - voice[i][0]
        - music[i][0]
        - effects[i][0])
        .abs()
        < 4. / 8388608.));
    assert!(voice[55_000..].iter().all(|v| *v == [0.; 2]));
    assert!(music[55_000..].iter().any(|v| *v != [0.; 2]));
    let mut bad = project.clone();
    bad["sound_cues"]["placements"][0]["event"] = json!("absent");
    d.store("bad.json", &bad);
    fails(
        d.cmd(&["audio", "mix", "bad.json", "--output", "bad.wav"], true),
        "unknown edit event absent",
    );
    bad = project.clone();
    bad["sound_cues"]["placements"][1]["at"] = json!(95_000);
    d.store("bad.json", &bad);
    fails(
        d.cmd(&["audio", "mix", "bad.json", "--output", "bad.wav"], true),
        "extends past the mix length",
    );
    d.store(
        "library.json",
        &json!({"schema":1,"sounds":[{"id":"radio","path":"../hit.wav"}]}),
    );
    fails(
        d.cmd(&["audio", "mix", "mix.json", "--output", "bad.wav"], true),
        "paths must be relative",
    );
    assert!(!d.0.join("bad.wav").exists());
}

#[cfg(tramavelo_pico)]
#[test]
fn spanish_portrait_fixture_locks_sound_events_to_actual_cuts() {
    let d = TestDir::new();
    let sample = d.0.join("portrait");
    let make = Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/directed-narration/make.py");
    ok(Command::new("python3")
        .arg(make)
        .arg(&sample)
        .arg("--tramavelo")
        .arg(env!("CARGO_BIN_EXE_tramavelo"))
        .output()
        .unwrap());
    let read = |file: &str| {
        serde_json::from_slice::<Value>(&fs::read(sample.join(file)).unwrap()).unwrap()
    };
    let timeline = read("timeline-report.json");
    let mix = read("mix-report.json");
    assert_eq!(timeline["width"], 360);
    assert_eq!(timeline["height"], 640);
    assert_eq!(timeline["fps"], 25);
    assert_eq!(timeline["audio"], true);
    assert_eq!(timeline["captions"], true);
    let n = mix["samples"].as_u64().unwrap();
    assert_eq!(n, timeline["frames"].as_u64().unwrap() * 1920);
    let cues = mix["sound_cues"].as_array().unwrap();
    assert_eq!(cues[0]["start_sample"], 15360);
    for i in [1, 2] {
        assert_eq!(
            cues[i]["start_sample"].as_u64().unwrap(),
            timeline["clips"][i]["timeline_start"].as_u64().unwrap() * 1920
        );
        assert!(
            cues[i]["start_sample"].as_u64().unwrap() < cues[i]["end_sample"].as_u64().unwrap()
        );
    }
    let decode = |name: &str| {
        let mut w = hound::WavReader::open(sample.join(name)).unwrap();
        assert_eq!(u64::from(w.duration()), n);
        w.samples::<i32>()
            .step_by(2)
            .map(Result::unwrap)
            .collect::<Vec<_>>()
    };
    let v = decode("speech.wav");
    let e = decode("effects.wav");
    let lo = cues[1]["start_sample"].as_u64().unwrap() as usize;
    let hi = cues[1]["end_sample"].as_u64().unwrap() as usize;
    let energy = |p: &[i32]| p.iter().map(|&x| (x as f64).powi(2)).sum::<f64>();
    assert!(energy(&e[lo..hi]) > 0.);
    assert!(
        energy(&v[lo..hi]) > 100. * energy(&e[lo..hi]),
        "speech stays at least 20 dB above the coincident effect in this fixture"
    );
    let radio = cues[2]["start_sample"].as_u64().unwrap() as usize;
    assert!(v[radio..].iter().all(|&x| x == 0));
    assert!(e[radio..].iter().any(|&x| x != 0));
    assert!(
        mix["output_measurement"]["true_peak_dbtp"]
            .as_f64()
            .unwrap()
            <= -1.
    );
    assert!(
        (mix["output_measurement"]["integrated_lufs"]
            .as_f64()
            .unwrap()
            .abs()
            - 18.)
            .abs()
            < 0.2
    );
}

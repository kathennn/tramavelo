#![cfg(tramavelo_pico)]
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

static UNIQUE: AtomicUsize = AtomicUsize::new(0);
struct Dir(PathBuf);
impl Dir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "tramavelo-voices-{}-{}",
            std::process::id(),
            UNIQUE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        fs::create_dir(path.join("empty-path")).unwrap();
        Self(path)
    }
    fn cmd(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_tramavelo"))
            .current_dir(&self.0)
            .env_clear()
            .env("HOME", &self.0)
            .env("XDG_DATA_HOME", self.0.join("data"))
            .env("PATH", self.0.join("empty-path"))
            .env("HTTPS_PROXY", "http://127.0.0.1:1")
            .args(args)
            .output()
            .unwrap()
    }
    fn json(&self, args: &[&str]) -> Value {
        let out = self.cmd(args);
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
        serde_json::from_slice(&out.stdout).unwrap()
    }
    fn write(&self, name: &str, v: &Value) {
        fs::write(self.0.join(name), serde_json::to_vec(v).unwrap()).unwrap();
    }
    fn render(&self, config: &Value, output: &str) -> Value {
        self.write("voice.json", config);
        self.json(&[
            "voices",
            "render",
            "voice.json",
            "--output",
            output,
            "--format",
            "json",
        ])
    }
    fn pcm(&self, name: &str) -> Vec<i16> {
        let mut read = hound::WavReader::open(self.0.join(name)).unwrap();
        assert_eq!(
            read.spec(),
            hound::WavSpec {
                channels: 1,
                sample_rate: 48000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int
            }
        );
        read.samples::<i16>().map(Result::unwrap).collect()
    }
}
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn config(voice: &str, language: &str, text: &str) -> Value {
    json!({"schema":1,"voice":voice,"language":language,
        "segments":[{"text":text,"pause_after_ms":137},{"text":text}]})
}

#[test]
fn starter_catalog_renders_all_included_voices_without_other_programs_or_cache() {
    let dir = Dir::new();
    let rows = dir.json(&["voices", "list", "--format", "json"]);
    assert_eq!(
        rows.as_array()
            .unwrap()
            .iter()
            .filter(|r| r["status"] == "included")
            .count(),
        3
    );
    let english = dir.json(&["voices", "list", "--language", "en", "--format", "json"]);
    assert_eq!(english.as_array().unwrap().len(), 2);
    let mut first = None;
    for (voice, language, text) in [
        (
            "pico-en-us",
            "en-US",
            "The colour of the garden changes at night.",
        ),
        (
            "pico-en-gb",
            "en-GB",
            "The colour of the garden changes at night.",
        ),
        (
            "pico-es-es",
            "es-ES",
            "¿Dónde está la música? En el jardín, por la mañana.",
        ),
    ] {
        let output = format!("{voice}.wav");
        let report = dir.render(&config(voice, language, text), &output);
        let pcm = dir.pcm(&output);
        assert_eq!(report["samples"], pcm.len());
        assert_eq!(report["language"], language);
        assert_eq!(report["word_marks_available"], false);
        let end = report["segments"][0]["end_sample"].as_u64().unwrap() as usize;
        let next = report["segments"][1]["start_sample"].as_u64().unwrap() as usize;
        assert_eq!(next - end, 137 * 48);
        assert!(pcm[end..next].iter().all(|&s| s == 0));
        assert!(pcm[..end].iter().any(|s| s.unsigned_abs() > 1000));
        assert!(pcm[next..].iter().any(|s| s.unsigned_abs() > 1000));
        if language == "en-US" {
            first = Some(pcm);
        } else if language == "en-GB" {
            assert_ne!(first.as_ref().unwrap(), &pcm);
        }
    }
    assert!(!dir.0.join("data").exists());
    let count = first.unwrap().len();
    dir.write(
        "mix.json",
        &json!({"schema":1,"length_samples":count,
        "tracks":[{"path":"pico-en-us.wav","role":"speech"}]}),
    );
    let mixed = dir.json(&[
        "audio", "mix", "mix.json", "--output", "mix.wav", "--format", "json",
    ]);
    assert_eq!(mixed["samples"], count);
}

#[test]
fn true_pace_adjustment_and_pack_validation() {
    let dir = Dir::new();
    let mut project = config(
        "pico-es-es",
        "es-ES",
        "Esta escena tiene música y una narración muy clara.",
    );
    project["pace_percent"] = json!(65);
    let slow = dir.render(&project, "slow.wav");
    project["pace_percent"] = json!(155);
    let fast = dir.render(&project, "fast.wav");
    assert!(fast["samples"].as_u64().unwrap() < slow["samples"].as_u64().unwrap() * 7 / 10);
    let optional = dir.json(&["voices", "pack", "info", "pico-fr-fr", "--format", "json"]);
    assert_eq!(optional["status"], "optional");
    assert!(
        optional["download_bytes"].as_u64().unwrap()
            > optional["installed_bytes"].as_u64().unwrap()
    );
    assert!(optional["license"].as_str().unwrap().contains("non-free"));

    let root = dir.0.join("data/tramavelo/voices");
    fs::create_dir_all(&root).unwrap();
    let fake = root.join(format!(
        "pico-fr-fr-{}.pack",
        optional["version"].as_str().unwrap()
    ));
    fs::write(
        &fake,
        vec![0u8; optional["installed_bytes"].as_u64().unwrap() as usize],
    )
    .unwrap();
    let rejected = dir.json(&["voices", "pack", "info", "pico-fr-fr", "--format", "json"]);
    assert_eq!(rejected["status"], "invalid_pack");
    dir.write(
        "voice.json",
        &config("pico-fr-fr", "fr-FR", "Un test de la voix française."),
    );
    let fail = |expected: &str| {
        let out = dir.cmd(&["voices", "render", "voice.json", "--output", "rejected.wav"]);
        let err = String::from_utf8_lossy(&out.stderr);
        assert!(!out.status.success() && err.contains(expected), "{err}");
        assert!(!dir.0.join("rejected.wav").exists());
    };
    fail("checksum verification");
    let removed = dir.json(&["voices", "pack", "remove", "pico-fr-fr", "--format", "json"]);
    assert_eq!(removed["status"], "optional");
    fail("optional voice");
    project["language"] = json!("en-US");
    dir.write("voice.json", &project);
    fail("requires language es-ES");
    project["language"] = json!("es-ES");
    project["segments"][0]["text"] = json!("<speed>Texto no admitido.</speed>");
    dir.write("voice.json", &project);
    fail("markup characters");
    let original = fs::read(dir.0.join("slow.wav")).unwrap();
    let no_overwrite = dir.cmd(&["voices", "render", "voice.json", "--output", "slow.wav"]);
    assert!(!no_overwrite.status.success());
    assert_eq!(fs::read(dir.0.join("slow.wav")).unwrap(), original);
}

#[test]
fn direction_controls_each_line_and_rejects_marks_from_an_earlier_take() {
    let d = Dir::new();
    let text = "¿Dónde está la señal? Ahora se oye mejor.";
    let spec = json!({"schema":2,"voice":"pico-es-es","language":"es-ES","pace_percent":130,
        "segments":[{"text":text,"pace_percent":75,"pause_after_ms":203},
                    {"text":text,"pace_percent":75,"intensity_percent":55,"pause_after_ms":61},
                    {"text":text}]});
    let mark = d.render(&spec, "take.wav");
    assert_eq!(mark["direction_schema"], 2);
    let pcm = d.pcm("take.wav");
    let blocks = mark["segments"].as_array().unwrap();
    let samples = |i: usize| {
        (
            blocks[i]["start_sample"].as_u64().unwrap() as usize,
            blocks[i]["end_sample"].as_u64().unwrap() as usize,
        )
    };
    let power = |(lo, hi): (usize, usize)| {
        pcm[lo..hi]
            .iter()
            .map(|&x| (f64::from(x) / 32768.).powi(2))
            .sum::<f64>()
            / (hi - lo) as f64
    };
    let (a, b, c) = (samples(0), samples(1), samples(2));
    assert_eq!(blocks[0]["pace_percent"], 75);
    assert_eq!(blocks[1]["intensity_percent"], 55);
    assert_eq!(blocks[2]["pace_percent"], 130);
    assert_eq!(b.0 - a.1, 203 * 48);
    assert_eq!(c.0 - b.1, 61 * 48);
    assert!(pcm[a.1..b.0].iter().chain(&pcm[b.1..c.0]).all(|x| *x == 0));
    assert!(a.1 - a.0 > c.1 - c.0);
    assert_eq!(a.1 - a.0, b.1 - b.0);
    assert!(
        power(b) < 0.7 * power(a),
        "engine intensity must decrease the line RMS independently of speed"
    );
    fs::write(d.0.join("script.txt"), format!("{text}\n{text}\n{text}\n")).unwrap();
    d.write("marks.json", &mark);
    assert!(d
        .cmd(&[
            "captions",
            "align",
            "script.txt",
            "--audio",
            "take.wav",
            "--marks",
            "marks.json",
            "--phrase-only",
            "--output",
            "cue.json"
        ])
        .status
        .success());
    let mut revised = spec.clone();
    revised["segments"][1]["intensity_percent"] = json!(75);
    let new = d.render(&revised, "take-two.wav");
    assert_eq!(
        new["samples"], mark["samples"],
        "a new take may have the same clock"
    );
    assert_ne!(new["audio_sha256"], mark["audio_sha256"]);
    let bad = d.cmd(&[
        "captions",
        "align",
        "script.txt",
        "--audio",
        "take-two.wav",
        "--marks",
        "marks.json",
        "--phrase-only",
        "--output",
        "stale.json",
    ]);
    assert!(
        !bad.status.success()
            && String::from_utf8_lossy(&bad.stderr).contains("do not match this WAV")
    );
    assert!(!d.0.join("stale.json").exists());
    for (bad, message) in [
        (json!(1), "require voice project schema 2"),
        (json!(3), "schema must be 1 or 2"),
    ] {
        revised["schema"] = bad;
        d.write("voice.json", &revised);
        let r = d.cmd(&["voices", "render", "voice.json", "--output", "broken.wav"]);
        assert!(!r.status.success() && String::from_utf8_lossy(&r.stderr).contains(message));
        assert!(!d.0.join("broken.wav").exists());
    }
}

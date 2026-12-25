use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Work(PathBuf);
static NEXT: AtomicUsize = AtomicUsize::new(0);
impl Work {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "tramavelo-align-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn put(&self, name: &str, bytes: impl AsRef<[u8]>) {
        fs::write(self.0.join(name), bytes).unwrap();
    }
    fn json(&self, name: &str) -> Value {
        serde_json::from_slice(&fs::read(self.0.join(name)).unwrap()).unwrap()
    }
    fn cmd(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_tramavelo"))
            .current_dir(&self.0)
            .env_clear()
            .args(args)
            .output()
            .unwrap()
    }
    fn align(&self, extra: &[&str], dest: &str) -> Output {
        let mut args = vec![
            "captions",
            "align",
            "script.txt",
            "--audio",
            "narration.wav",
            "--output",
            dest,
            "--format",
            "json",
        ];
        args.extend_from_slice(extra);
        self.cmd(&args)
    }
    fn ok(output: Output) -> Value {
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
        serde_json::from_slice(&output.stdout).unwrap()
    }
    fn fails(&self, extra: &[&str], message: &str) {
        let dest = "must-not-write.json";
        let out = self.align(extra, dest);
        assert!(!out.status.success());
        let error = String::from_utf8_lossy(&out.stderr);
        assert!(
            error.contains(message),
            "expected {message:?}, got {error:?}"
        );
        assert!(!self.0.join(dest).exists());
    }
    fn wav(&self, sample: i16) {
        let mut writer = hound::WavWriter::create(
            self.0.join("narration.wav"),
            hound::WavSpec {
                channels: 1,
                sample_rate: 16_000,
                bits_per_sample: 16,
                sample_format: hound::SampleFormat::Int,
            },
        )
        .unwrap();
        for _ in 0..16_000 {
            writer.write_sample(sample).unwrap();
        }
        writer.finalize().unwrap();
    }
}
impl Drop for Work {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn complete_word_marks_preserve_script_punctuation_apply_offset_and_fail_closed() {
    let d = Work::new();
    d.put("script.txt", "¡Hola, mundo!\n");
    d.wav(50);
    let hash = format!(
        "{:x}",
        Sha256::digest(fs::read(d.0.join("narration.wav")).unwrap())
    );
    let marks = json!({"audio_sha256":hash,"sample_rate":16000,"samples":16000,"words":[
        {"text":"¡Hola,","start_sample":1600,"end_sample":4800},
        {"text":"mundo!","start_sample":6400,"end_sample":12800}]});
    d.put("marks.json", marks.to_string());
    let args = ["--marks", "marks.json", "--offset-ms", "2000"];
    let result = Work::ok(d.align(&args, "aligned.json"));
    assert_eq!(result["method"], "tts-word-marks");
    assert_eq!(result["timed_words"], 2);
    let cues = d.json("aligned.json");
    assert_eq!(
        cues,
        json!([{"start_ms":2100,"end_ms":2800,"words":[{"text":"¡Hola,","start_ms":2100,"end_ms":2300},{"text":"mundo!","start_ms":2400,"end_ms":2800}]}])
    );
    tramavelo::motion::validate_cue_json(&fs::read(d.0.join("aligned.json")).unwrap()).unwrap();
    assert!(!d.align(&args, "aligned.json").status.success());
    assert_eq!(d.json("aligned.json"), cues);
    d.fails(
        &["--marks", "marks.json", "--offset-ms", "9999999"],
        "exceed the project clock",
    );
    let mut bad = marks.clone();
    bad["words"][1]["start_sample"] = json!(4000);
    d.put("marks.json", bad.to_string());
    d.fails(&args, "out of order");
    bad = marks.clone();
    bad["words"][1]["end_sample"] = json!(16001);
    d.put("marks.json", bad.to_string());
    d.fails(&args, "outside the WAV");
    bad = marks.clone();
    bad["words"][0]["text"] = json!("Hola");
    d.put("marks.json", bad.to_string());
    d.fails(&args, "do not match the script tokens");
    d.put("marks.json", marks.to_string());
    d.wav(51);
    d.fails(&args, "do not match this WAV");
}

#[cfg(tramavelo_pico)]
#[test]
fn pico_phrase_marks_require_the_exact_script_and_do_not_invent_words() {
    let d = Work::new();
    d.put("script.txt", "¿Dónde está?\n\nEn el jardín.\n");
    d.put("voice.json", json!({"schema":1,"voice":"pico-es-es","language":"es-ES","segments":[{"text":"¿Dónde está?","pause_after_ms":137},{"text":"En el jardín."}]}).to_string());
    let marks = Work::ok(d.cmd(&[
        "voices",
        "render",
        "voice.json",
        "--output",
        "narration.wav",
        "--format",
        "json",
    ]));
    d.put("marks.json", marks.to_string());
    d.fails(&["--marks", "marks.json"], "no word marks");
    let args = [
        "--marks",
        "marks.json",
        "--phrase-only",
        "--offset-ms",
        "400",
    ];
    let report = Work::ok(d.align(&args, "phrase.json"));
    assert_eq!(report["method"], "tts-phrase-marks");
    assert_eq!(report["timed_words"], 0);
    let cues = d.json("phrase.json");
    assert_eq!(cues[0]["text"], "¿Dónde está?");
    assert_eq!(cues[0]["start_ms"], 400);
    assert!(cues[0].get("words").is_none());
    assert_eq!(
        cues[1]["start_ms"].as_u64().unwrap() - cues[0]["end_ms"].as_u64().unwrap(),
        137
    );
    d.put("script.txt", "¡Dónde está!\nEn el jardín.\n");
    d.fails(&args, "text differs on script line 1");
}

#[cfg(feature = "speech-alignment")]
#[test]
#[ignore = "requires the pinned local Whisper model set in TRAMAVELO_TEST_ALIGNMENT_MODEL"]
fn local_model_aligns_manually_timed_spanish_and_rejects_wrong_script() {
    let model = std::env::var("TRAMAVELO_TEST_ALIGNMENT_MODEL").unwrap();
    let d = Work::new();
    d.put("narration.wav", include_bytes!("fixtures/alignment-es.wav"));
    d.put("script.txt", "¡Hola, mundo!\n");
    let args = ["--model", &model, "--language", "es", "--offset-ms", "850"];
    let report = Work::ok(d.align(&args, "local.json"));
    assert_eq!(report["method"], "local-word-alignment");
    assert_eq!(report["timed_words"], 2);
    assert_eq!(report["review"], json!([]));
    let result = d.json("local.json");
    let words = result[0]["words"].as_array().unwrap();
    assert_eq!(words.len(), 2);
    // Reference on the narration clock, determined by waveform cuts before running the model.
    for (word, (text, start, end)) in words
        .iter()
        .zip([("¡Hola,", 160_u64, 470_u64), ("mundo!", 570, 1085)])
    {
        assert_eq!(word["text"], text);
        for (key, expected) in [("start_ms", start), ("end_ms", end)] {
            let actual = word[key].as_u64().unwrap() - 850;
            assert!(
                actual.abs_diff(expected) <= 45,
                "{text} {key}: {actual} vs {expected}"
            );
        }
    }
    d.put("script.txt", "El tren viaja lento.\n");
    d.fails(&args, "did not agree on enough words");
    d.put("script.txt", "¡Hola, mundo!\n");
    d.put("marks.json", b"{}");
    let fallback = Work::ok(d.align(
        &[
            "--marks",
            "marks.json",
            "--model",
            &model,
            "--language",
            "es",
        ],
        "fallback.json",
    ));
    assert_eq!(fallback["method"], "local-word-alignment");
    assert!(fallback["warnings"][0]
        .as_str()
        .unwrap()
        .contains("marks were not used"));
}

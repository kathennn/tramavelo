# Experimental narration alignment

Start with a local narration WAV and a known UTF-8 script. Put one caption phrase per nonblank line (up to 32 whitespace-delimited words). Keep the punctuation you want to display. The command produces editable cue JSON for the [native captions compositor](captions.md). It does not return an automatic transcript, translate, or identify speakers.

## Use marks when you have them

[Pico](offline-voices.md) returns phrase marks, not word marks. To reuse them without a model or a separate speech tool, make the nonblank script lines match the voice manifest's segment text (outer whitespace is ignored in the script):

```sh
tramavelo voices render voice.json --output narration.wav --format json > narration-marks.json
tramavelo captions align script.txt --audio narration.wav --marks narration-marks.json \
  --phrase-only --offset-ms 1200 --output caption-cues.json
```

The WAV hash, sample rate and length must match the marks, and the phrase marks require one matching text hash per line. The intervals come from the rendered chunks and may include Pico's internal padding. Phrase-only alignment never fabricates word highlights. `--offset-ms` adds time on the project clock; align the unmixed and untrimmed narration, then place it at the same project offset. Milliseconds are rounded down from samples. The destination must not already exist.

If another TTS engine provides actual word marks, use `--marks` without `--phrase-only`. Its JSON must contain `audio_sha256` (hex SHA-256 of the complete WAV), `sample_rate`, `samples` (number of sample frames per channel), and a `words` array of objects with `text`, `start_sample`, and `end_sample`. Every script token, including its punctuation, must match in order. Mark ranges must be nonempty, ordered, nonoverlapping, and within the WAV. This checks that the marks fit the inputs and clock; it does not certify that their source timed the recording correctly. Bad or incomplete marks fail unless you explicitly supply a local model for fallback. With `--format json`, inspect `method`, `warnings` and `review` on stdout; cue JSON goes to the requested file.

## Estimate words from the WAV

Build with Rust 1.89+, a C/C++ toolchain, and CMake. This experimental model path is tested on Linux x86-64. It runs in process and locally after setup, with no Python, cloud service, FFmpeg, or separate recognizer executable at runtime.

```sh
WHISPER_DONT_GENERATE_BINDINGS=1 GGML_NATIVE=OFF \
  cargo build --release --locked --features speech-alignment
curl -fL -o ggml-base-q5_1.bin \
  https://huggingface.co/ggerganov/whisper.cpp/resolve/main/ggml-base-q5_1.bin
echo '422f1ae452ade6f30a004d7e5c6a43195e4433bc370bf23fac9cc591f01a8898  ggml-base-q5_1.bin' | sha256sum -c -
target/release/tramavelo captions align script.txt --audio narration.wav \
  --model ggml-base-q5_1.bin --language es --output caption-cues.json --format json
```

The build does not bundle the model. The [multilingual base Q5_1 model](https://huggingface.co/ggerganov/whisper.cpp/blob/main/ggml-base-q5_1.bin) is 59,707,625 bytes and its SHA-256 is checked before load. OpenAI publishes the [Whisper code and weights under MIT](https://github.com/openai/whisper/blob/main/LICENSE). Tramavelo uses [whisper-rs](https://crates.io/crates/whisper-rs/0.16.0) and [whisper.cpp](https://github.com/ggml-org/whisper.cpp).

Use `--language en` or `es`. Input must be mono or stereo integer 16/24-bit PCM at 16, 44.1 or 48 kHz, 0.125 to 180 seconds, with up to 1,200 script tokens. Prefer the clean narration stem, one speaker, and no music. The local model estimates word evidence independently of the script. Tramavelo matches that evidence to the supplied words in order; it ignores outer punctuation and letter case for acoustic matching. It discards ambiguous repeated-word matches and weak evidence. A word isolated by clear silence can use the edges of its own audio region when the model timing identifies that region. Continuous speech uses estimates from the model. The output text always comes from the script.

A phrase with enough evidence can retain words without timing, displayed without highlights. The report lists the original one-based script lines and word positions to review, including omitted phrases. If there is too little agreement, the command exits without writing cues. Noise, overlapping voices, short clips, accents, numbers written differently from speech, and revisions to the spoken script may lower coverage or shift times. Review the result against the audio before using it in a final render.

## Measured fixture

`tests/fixtures/alignment-es.wav` is an original synthetic test, not a recording of a person. The Spanish Pico voice rendered `Hola` and `mundo` separately. The fixture keeps source ranges `[35,345)` and `[35,550)` ms, selected visually from their waveforms before alignment. They were placed at 160 and 570 ms, with 100 ms of silence between the cuts and 350 ms after the last cut, as mono PCM16 at 48 kHz. Those clip placements are the independent references. The pinned model, using two CPU threads in the local Linux x86-64 test, returned:

| Script word | Reference start/end | Estimated start/end | Absolute start/end error |
| --- | ---: | ---: | ---: |
| `¡Hola,` | 160 / 470 ms | 160 / 470 ms | 0 / 0 ms |
| `mundo!` | 570 / 1085 ms | 570 / 1090 ms | 0 / 5 ms |

Two of two words timed; mean absolute error across the four boundaries was 1.25 ms, maximum 5 ms. This deliberately spaced fixture is a regression check, not a claim about accuracy on ordinary speech. Very short isolated English phrases can also fail the confidence checks. To repeat the fixture and negative controls, set `TRAMAVELO_TEST_ALIGNMENT_MODEL` to the absolute path of the verified model, then run `cargo test --locked --features speech-alignment --test alignment -- --ignored` with the same build variables.

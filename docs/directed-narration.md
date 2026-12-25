# Directed Spanish narration and sound cues (experimental)

Direct each line of the built-in Spanish voice, keep the speech, effects and music editable, and put sounds on the same clock as the picture. The render and mix work offline without extra programs, models or downloads. Prerecorded speech is still a regular mixer input. No voice is cloned.

[Signal lock and the spoken line](media/directed-narration/signal-lock.png) · [Radio cue in the pause](media/directed-narration/radio-clear.png) · [Blind audition](#blind-audition-optional-external-voice)

## Direction and fresh marks

Use `schema: 2` in the [editable direction example](../examples/directed-narration/direction.json). Each segment has plain `text`, optional `pace_percent` (60–160), optional `intensity_percent` (25–100), and `pause_after_ms` (0–10,000). A segment without pace uses the project pace (default 100). Intensity defaults to 100. It is Pico's volume control and can make a line quieter relative to the others; it is not stress, pitch, emotion, or a calibrated decibel scale. Pace affects realized duration without promising an exact rhythm or rate ratio. The explicit pause is exactly inserted silence in addition to any padding made by the engine.

```sh
tramavelo voices render direction.json --output take.wav --format json > take-marks.json
tramavelo captions align script.txt --audio take.wav --marks take-marks.json \
  --phrase-only --offset-ms 800 --output cues.json
```

The renderer reports the effective controls and actual segment ranges at 48 kHz. The marks identify the WAV bytes and exact script text. After a new take, regenerate the WAV and its marks together, then rebuild the cues; even an intensity-only change with the same frame count rejects the previous marks. The separate caption JSON is an editable output and is not automatically refreshed by a timeline render. No word timestamps are made up. Older schema 1 projects still use the project-wide pace with no per-line override.

## A project-local sound library

The mix project can include this section with regular `speech` and `music` tracks. All values named `at` are zero-based 48 kHz sample frames on the final mix clock.

```json
{
  "sound_cues": {
    "library": "library.json",
    "events": [{"id": "signal-lock", "frame": 119, "fps": 25}],
    "placements": [
      {"cue": "click", "at": 15360, "gain_db": -10},
      {"cue": "alert", "event": "signal-lock", "gain_db": -16}
    ]
  },
  "effects_duck": {"threshold_dbfs": -38, "amount_db": 14, "attack_ms": 5, "release_ms": 100}
}
```

The `schema: 1` library has `sounds`, an array of `{ "id": "alert", "path": "sounds/alert.wav" }` entries. It accepts 1–32 unique IDs and local mono/stereo PCM WAVs up to two seconds per sound. WAV rules are those of the [mixer](audio-mix.md). Paths are relative to the project root, including paths named inside the library. Absolute paths, parent traversal, and pointers outside the project root are not accepted. Use only original or cleared sounds and keep notices for any asset you add.

One mix can place up to 64 sounds and define up to 64 explicit edit events. An event has `id` and either `at` or `frame` plus integer `fps` from 1–240. Frame conversion rounds down to the sample at `frame * 48000 / fps`; at 25 fps every frame is exactly 1,920 samples. For a fractional rate, author the exact `at` sample instead. Placements use `at` or a named `event`, with a signed optional `offset_samples` up to five seconds on event placements. Gain is -60 to 0 dB, default -18. Cues go to the effects bus, never the speech bus. The output report gives each source ID, event ID if any, and exact half-open mix range. Overruns, bad or duplicate event IDs and effects outside the project are rejected. These events are authored clock references, not automatic extraction of cuts from a different file. When an edit changes, update the event (the example generates both from the same frame number).

Use `effects_duck` to attenuate the effects bus when speech is present, separately from `duck` on the music bus. It is off unless requested. Export `--stem speech`, `--stem effects` or `--stem music` for full-length isolated WAVs. Stems include their bus processing, skip master loudness normalization and keep the true-peak guard. They need not sum sample-for-sample to a normalized master. The sources and cue definitions remain unmodified.

## Reproduce the portrait check

```sh
python3 examples/directed-narration/make.py /tmp/spanish-edit
tramavelo timeline export /tmp/spanish-edit/portrait.json --output /tmp/spanish-edit/check.mp4
```

The script makes the three original one-shot sounds with simple synthesized tones and envelopes. No samples are borrowed. The example uses the bundled Spanish voice, the procedural music bed and two edit-event cuts. It makes separate speech/effects/music WAVs, a measured master, captions, and two portrait frames. The optional MP4 export uses the configured media backend; the fixture's WAV and frame preview do not require it.

In the 360×640 check, both the exported video and audio ran 10.32 s: 258 frames at 25 fps and 495,360 samples at 48 kHz before AAC encoding. The click starts at 0.320 s, the alert at the first frame of the second shot (4.760 s), and the radio cue at the third shot (9.640 s), after narration. The master measured -18.00 LUFS and -9.03 dBTP against a -1 dBTP ceiling. In the alert's exact window, isolated speech measured -13.08 dBFS RMS, 28.18 dB above the isolated effect. That comparison checks masking risk for this example, not intelligibility for all mixes. The regression tests check the cut/sample anchors, stem duration, effect levels and stale take rejection.

## Blind audition: optional external voice

Try the paired lines in order before looking at the [answer key and measurements](media/directed-narration/audition/answer-key.json). Rate how well you can understand the words, Castilian pronunciation, and whether the cadence fits your edit. Do not use the package name as a hint. These are mono 48 kHz PCM audition copies, matched by active RMS as closely as the sample peak limit allowed. The underlying native rates differ. The audition does not change the shipping voice.

| Original line | Anonymous samples |
| --- | --- |
| 1: question and a short answer | [A](media/directed-narration/audition/01-A.wav) · [B](media/directed-narration/audition/01-B.wav) |
| 2: an accented sentence followed by a phrase with ñ | [A](media/directed-narration/audition/02-A.wav) · [B](media/directed-narration/audition/02-B.wav) |
| 3: an instruction with a deliberate break | [A](media/directed-narration/audition/03-A.wav) · [B](media/directed-narration/audition/03-B.wav) |

The optional candidate is the `es` (Spain) formant voice in [eSpeak NG](https://github.com/espeak-ng/espeak-ng/tree/master?tab=readme-ov-file). The [language list](https://github.com/espeak-ng/espeak-ng/blob/master/docs/languages.md) distinguishes it from `es-419`. The [CLI manual](https://manpages.debian.org/trixie/espeak-ng/espeak-ng.1.en.html) documents speed, pitch, amplitude and WAV output. eSpeak NG is distributed separately under GPL v3 or later; see its [license](https://github.com/espeak-ng/espeak-ng/blob/master/COPYING) and your distributor's notices. Tramavelo doesn't ship, download, link to, or automatically invoke that engine or its data. Its generated WAV can be imported like any prerecorded narration. This test used the [Ubuntu 22.04 package](https://launchpad.net/ubuntu/jammy/+source/espeak-ng), eSpeak NG 1.50 (`1.50+dfsg-10ubuntu0.1`).

On two visible x86-64 logical CPUs, with process startup and WAV writing included, the three short Pico runs took 67–71 ms each, and the eSpeak NG runs took 7–8 ms each. Default voice pace and resulting clip length differed (Pico 5.42–5.84 s, eSpeak NG 3.43–4.16 s), so this is a practical wall-time comparison, not a throughput claim at matched speaking rates or equal quality. The evaluated eSpeak NG installation added about 11.1 MiB of unpacked logical bytes including language data and the tested runtime dependencies; that is not a Spanish-only model size. Pico's bundled Spanish pair is 862,024 bytes, apart from its already included engine. In an anonymous automatic transcription pass, both engines kept all words on lines two and three; on the first line, the optional candidate lost the opening question and joined it to the answer. That is a three-line automated intelligibility check, not a human listening panel or a naturalness score. Use the paired samples to judge the trade-off yourself. No preference or voice replacement was inferred from it.

To make a new blind ordering after installing eSpeak NG yourself:

```sh
python3 examples/directed-narration/listen.py /tmp/voice-audition --seed 601
```

# Mix narration, music and effects (experimental)

For project-local sound libraries, edit-event placement and separate stem exports, see [Directed narration and sound cues](directed-narration.md).

`tramavelo audio mix` places, trims and mixes prepared WAV files without FFmpeg, ffprobe, an audio editor or the `native-media` feature. It produces a new stereo, 24-bit integer PCM WAV at **48,000 Hz**. Use the same file as the `audio` field in a [timeline project](timeline.md) with 2D or 3D shots, or pass it to `video --audio`. The mixer does not generate speech or music, and does not change your input assets. Supply prerecorded narration or make a WAV with the separate [offline voice catalog](offline-voices.md). Pick either media backend separately when making the MP4.

## Mix a project

Put `mix.json` in the same project directory as the three WAV files. This example makes a three-second mix. It takes a 44.1 kHz mono voice clip, skips its first 4,410 samples (0.1 s) and places the next 44,100 samples starting at output sample 24,000 (0.5 s). The music example assumes a WAV at 48 kHz with at least three seconds of music. You can make one with the separate [offline music generator](music-bed.md). The effect example uses the first 4,800 samples of a 48 kHz sound at two seconds.

```json
{
  "schema": 1,
  "length_samples": 144000,
  "tracks": [
    {"path":"voice.wav", "role":"speech", "at":24000, "source_start":4410, "source_count":44100, "fade_in_samples":480, "fade_out_samples":960},
    {"path":"music.wav", "role":"music", "source_count":144000, "gain_db":-6, "fade_in_samples":4800, "fade_out_samples":9600},
    {"path":"effect.wav", "role":"effects", "at":96000, "source_count":4800, "gain_db":-4}
  ],
  "duck":{"threshold_dbfs":-32, "amount_db":9, "attack_ms":15, "release_ms":150},
  "target":{"integrated_lufs":-18, "true_peak_dbtp":-1}
}
```

```sh
tramavelo audio mix mix.json --output mix.wav --format json
```

`--format json` gives the applied gain, exact sample count, before/after loudness and peak measurements, and warnings. The text report shows the final loudness and true peak. The CLI refuses to overwrite an existing file. It reopens the staged WAV and checks its length, format and measured true peak before publishing it. Use a local filesystem that supports hard links for that final step.

For an integer-FPS timeline, set `length_samples` to the nearest integer to `timeline_frames × 48000 / fps`. For example, 90 frames at 30 fps need 144,000 samples per channel. Put `"audio":"mix.wav"` in the timeline JSON when the mixed WAV is next to it. The timeline checks its duration when it opens the project. Rebuild the mix if the cut length changes.

| Field | Meaning |
| --- | --- |
| `schema`, `length_samples`, `tracks` | Schema `1`, 1 to 43,200,000 output sample frames (15 minutes), and 1–128 placed tracks. A sample frame is one sample from each channel. Gaps are silent. Tracks may overlap. Their combined placed duration is capped at one hour. |
| `path`, `role` | Relative `.wav` path inside the project directory, including after following symlinks; `speech`, `music` or `effects`. Inputs may be mono/stereo 16/24/32-bit integer PCM at 44.1 or 48 kHz, up to 512 MiB per source file. Mono is copied to both channels; stereo channels keep their positions. |
| `at`, `source_start`, `source_count` | `at` is the zero-based output position at 48 kHz; `source_start` and `source_count` are the trim in the input WAV's own clock. Positions default to zero. Omit `source_count` to take the rest of the file. This command rejects a clip extending past the output length instead of truncating it. |
| `gain_db`, `fade_in_samples`, `fade_out_samples` | Trimmed track gain in dB (−60 to +24, default 0) and linear gain fades in 48 kHz sample frames, default 0. A fade of length at least two includes both endpoints. A length of one silences its endpoint sample. Fades may not overlap. |
| `duck` | Omit it to disable ducking. When present, the post-gain/fade speech bus drives both music channels equally. `threshold_dbfs` is −80 to −1, `amount_db` is 0 to 36, and `attack_ms`/`release_ms` are 1 to 5000. Omitted fields use the defaults shown above. Speech and effects stay at their own gains. |
| `target` | Optional `integrated_lufs` goal (−50 to −5), and a `true_peak_dbtp` ceiling (−20 to 0, default −1). Without a loudness goal, the mixer lowers gain only if needed for the ceiling. The target is for the WAV; a lossy MP4 encode can change its peaks. |

## What the mixer measures

44.1 kHz inputs are converted on an exact 147:160 sample clock with a 32-tap windowed-sinc interpolator. The placed length is rounded to the nearest output sample. Processing starts at the stated output offset, without reading samples outside the source trim. The speech detector uses an 8 ms RMS envelope; the attack and release set the time constants for changes to music gain. Ducking reacts to audio level, not speech recognition. No lookahead compressor, limiter or automatic crossfade is applied.

Integrated loudness and 4× oversampled true peak use the Rust [`ebur128` library](https://docs.rs/ebur128/0.1.11/ebur128/) and [EBU R 128](https://tech.ebu.ch/publications/r128/) terminology. The CLI measures the mix, applies one gain (with 0.02 dB of margin at the ceiling for PCM rounding), then measures the written PCM. If hitting a loudness target would exceed the true-peak ceiling, it keeps the peak safe and warns rather than clipping. Silence, measurements below the loudness gate, and material shorter than 400 ms may not have an integrated reading. JSON uses `null` for those readings and for silence peaks. The example target is a choice for this project, not a platform requirement or a claim of broadcast compliance.

Mixing uses blocks and one float scratch file instead of holding the whole mix in memory. At the 15-minute cap, allow about 577 MiB beyond the inputs if the temporary and output directories share a disk. This is not a measured speed claim. Rust tests create synthetic speech, music and effects and check trimming and offsets, fades, ducking and recovery, stereo and resampling, exact output length, clipping prevention, true peak, failure cleanup and compatibility of the WAV with timeline export. They run the mixer with an empty PATH; FFmpeg is used only as an independent loudness and timeline test oracle when installed.

```sh
cargo test --locked --test audio
cargo test --locked --features native-media --test audio
```

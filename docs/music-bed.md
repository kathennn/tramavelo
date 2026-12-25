# Offline music beds (experimental)

`tramavelo audio music` makes a simple stereo instrumental bed. It synthesizes a chord pad, bass, plucked notes and light percussion from code. No recordings, samples, downloaded patches, accounts, external synth or FFmpeg are used. Change the seed to vary the key, chord order and note pattern; change intensity to bring the pluck and percussion forward or back. It is one small synth, not a music editor, style model or imitation tool.

From the repository root, generate a 12-second bed from the [example project](../examples/audio/bed.json):

```sh
tramavelo audio music examples/audio/bed.json --output bed.wav --format json
```

The project is one JSON object; unknown keys fail. The output must be a new `.wav` path on storage that supports hard links. The WAV is stereo, signed 24-bit PCM at 48 kHz. It has exactly `length_samples` stereo sample frames, including fades. The same settings on the same implementation render byte-identical audio. Keep the generator version and settings with the project if you want to reproduce it later.

| Field | Meaning |
| --- | --- |
| `schema` | `1`. |
| `seed` | Unsigned 64-bit integer. Use a value below `2^53` if you also edit the project with tools that store JSON numbers as JavaScript numbers. |
| `length_samples` | Required, 4,800 to 43,200,000 (0.1 seconds to 15 minutes). Seconds × 48,000 gives the sample count. |
| `tempo_bpm` | Required integer, 45 to 200. A four-bar pattern in 4/4 repeats, on a grid computed from the original sample clock rather than accumulated rounded intervals. |
| `intensity` | Required integer, 0 to 100. A low value still generates music. |
| `fade_in_samples`, `fade_out_samples` | Optional. Default to 20 ms and 200 ms, or shorter for short beds. Zero disables that fade. Together the fades must leave at least one un-faded sample. The last sample is zero when the fade-out is enabled. The WAV is not guaranteed to loop seamlessly. |

The generator keeps the PCM sample peak at or below 20% of full scale (about -14 dBFS) and reports the actual `peak_dbfs`. This leaves room for other tracks; it is not a true-peak or loudness master. Very short beds may mostly consist of attack and fade. A 15-minute output needs about 247 MiB of space. Synthesis writes samples without holding the whole track in memory.

## Put it under narration

Put `bed.wav`, your own `narration.wav` and this `mix.json` next to `cut.json`. This example uses 360 output frames at 30 fps, or 576,000 PCM sample frames. For other cuts, use the output frame count after overlaps and round `frames × 48000 / fps` to the nearest whole sample frame.

```json
{
  "schema":1,
  "length_samples":576000,
  "tracks":[
    {"path":"narration.wav","role":"speech"},
    {"path":"bed.wav","role":"music","gain_db":-5}
  ],
  "duck":{"amount_db":7},
  "target":{"integrated_lufs":-18,"true_peak_dbtp":-1}
}
```

Use the [audio mixer](audio-mix.md) to duck the music under narration and measure the final mix. Set `"audio":"mix.wav"` on the [timeline project](timeline.md), leaving all your existing picture fields in place:

```sh
tramavelo audio mix mix.json --output mix.wav --format json
tramavelo timeline export cut.json --output short.mp4
```

If the bed is the only audio and exactly matches the cut, the timeline can use it directly as `"audio":"bed.wav"`. Either media backend can use the prepared PCM WAV. Preview the mix before delivery and adjust `gain_db` and ducking to taste.

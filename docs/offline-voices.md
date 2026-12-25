# Offline narration and voice catalog (experimental)

For schema 2 line-level direction and a separately installed voice audition, see [Directed Spanish narration](directed-narration.md).

Tramavelo can read a script without a service, API key, network connection or separately installed speech program. The default source installation on **Linux x86-64 or Linux arm64** builds a small SVOX Pico engine into the binary and includes three selectable starter voices. Build from source with a C toolchain and the Rust version named in `Cargo.toml`. A built CLI needs no additional TTS executable, model paths or audio device. Linux little-endian x86-64 and arm64 are the supported voice targets; on other targets the rest of Tramavelo can still build, but `voices` returns an unsupported-platform error. The bundled voice data add 3,286,772 bytes before package compression. Synthesis uses one CPU thread, with a 4 MiB Pico arena and short PCM buffers. Budget up to about 83 MiB for 15 minutes of narration WAV plus about 1.4 MiB for temporary voice files.

| Voice ID | Display name | Language | Availability |
| --- | --- | --- | --- |
| `pico-en-us` | Pico English (US) | `en-US` | Included |
| `pico-en-gb` | Pico English (UK) | `en-GB` | Included |
| `pico-es-es` | Pico español (España) | `es-ES` | Included |
| `pico-fr-fr` | Pico français (France) | `fr-FR` | Optional data pack |
| `pico-de-de` | Pico Deutsch (Deutschland) | `de-DE` | Optional data pack |
| `pico-it-it` | Pico italiano (Italia) | `it-IT` | Optional data pack |

```sh
tramavelo voices list
tramavelo voices list --language en --format json
tramavelo voices list --language es-ES --format json
```

Language filters accept a base language or the full tag. The JSON catalog is stable enough for the experimental CLI project workflow: each row has an `id`, readable `name`, `language`, `status` (`included`, `optional`, `installed` or `invalid_pack`), `version`, `installed_bytes`, `download_bytes` and `license`. The voice ID and full language tag both go into the project. A mismatched language fails rather than silently selecting a different voice. Pico is a compact, older synthetic voice engine; it does not imitate your voice, clone anyone or aim for natural studio delivery. Use the correct language, accents and normal punctuation.

## Render a script

Use one of the included [English](../examples/voices/english.json) and [Spanish](../examples/voices/espanol.json) projects, or create `narration.json` with the following shape:

```json
{
  "schema": 1,
  "voice": "pico-es-es",
  "language": "es-ES",
  "pace_percent": 100,
  "segments": [
    {"text": "Hola. Esta escena explica cómo preparar los subtítulos.", "pause_after_ms": 350},
    {"text": "La música queda por debajo de la voz."}
  ]
}
```

```sh
tramavelo voices render narration.json --output narration.wav --format json
```

`pace_percent` accepts 60 to 160 and defaults to 100. It controls synthesis duration through the engine and does not promise an exact duration ratio. Use 1 to 64 segments, each with up to 1,000 UTF-8 bytes of plain text. The input does not accept SSML, `&`, `<`, `>` or control characters other than normal whitespace. `pause_after_ms` inserts exactly that many milliseconds of digital silence after the segment, from 0 to 10,000 (default 0). The engine can add its own punctuation pauses or end padding. The job is bounded to 15 minutes of output. It writes a new mono, signed 16-bit PCM WAV at 48 kHz and never replaces an existing output. The engine's native 16 kHz signal is linearly upsampled to match Tramavelo's mix clock; this does not increase the voice bandwidth.

With `--format json`, the CLI emits the actual sample count and each zero-based segment's half-open `[start_sample, end_sample)` interval plus `pause_after_samples`. These are rendered chunk boundaries, including the engine's internal padding. The Pico PCM interface does not return word timestamps here (`word_marks_available: false`); Tramavelo does not invent them. These are renderer marks, not acoustic estimates. [Narration alignment](narration-alignment.md) can reuse them as phrase cues or estimate word timing separately. The engine runs offline even when no timing output is requested.

Use the WAV as the `speech` track in [`tramavelo audio mix`](audio-mix.md) to fit it to the cut, add music, duck the bed or position prerecorded narration. The mixer still accepts user-provided narration directly. Put the prepared mix beside your timeline and set its `audio` field. Neither speech generation nor mixing requires the MP4 backend.

## Optional voice packs

```sh
tramavelo voices pack info pico-fr-fr
tramavelo voices license pico-fr-fr
tramavelo voices pack install pico-fr-fr
tramavelo voices list --language fr-FR
tramavelo voices pack remove pico-fr-fr
```

`info` and `license` need no network; review the version, raw data size, base64 download payload size and terms before installing. Only `install` downloads. It retrieves the two pinned resources from AOSP over HTTPS and checks their decoded sizes and SHA-256 digests before publishing the pack. On a valid installed pack, calling `install` again is a local no-op. There is no automatic update, fetch-on-render or provider fallback. A modified pack is reported as `invalid_pack`; remove it explicitly before reinstalling. Pass the same `--data-dir DIR` to `pack`, `list` or `render` if you choose an alternate pack directory. The default is `$XDG_DATA_HOME/tramavelo/voices` if `XDG_DATA_HOME` is absolute, otherwise `~/.local/share/tramavelo/voices`. Removing a pack leaves the built-in voices intact.

## Licenses and data provenance

The C engine is SVOX Pico from Android Open Source Project, under [Apache License 2.0](../vendor/pico/notices/ENGINE.txt). The [pinned source and data notes](../vendor/pico/PROVENANCE.md) identify the exact upstream revision and preserve the original upstream notices. Upstream carries Apache 2.0 notices for the voice resources/installers, but the training/source form of the voice binaries is not supplied. Debian records the data as redistributable in its `non-free` section for that reason; do not describe the data as open-source model training material. Use `voices license VOICE_ID` to print the notices for your selected voice. The engine and voices are third-party components, not replacements for the Tramavelo Creator License.

# Experimental native media

`--media native` lets `video` and `timeline` work with a narrow MP4 profile with neither FFmpeg nor ffprobe on PATH. This is an opt-in experiment for source builds. FFmpeg remains the default even in a feature-enabled build; `--media ffmpeg` selects it explicitly. There is no automatic backend switch.

## Approach and alternatives

| Route | Distribution and platform tradeoff | Size and maintenance tradeoff |
| --- | --- | --- |
| Opt-in Rust codecs and seekable MP4 (selected) | No separate codec executable, installer, or system-library lookup in the tested path. Validated on Linux with Rust 1.89. CI runs x86-64 and AArch64. Windows and macOS are unverified. The pinned codec/container packages have separate licenses. | Adds dependencies to the enabled binary; see the measurements below. External fallback remains unchanged. Maintain codec versions, decoder safety checks, interop fixtures, and compatibility at the MSRV. |
| User-supplied FFmpeg and ffprobe (existing default) | No change to distribution burden; user has to supply working executables. Required encoders depend on the user's FFmpeg build. | No additional binary size for Tramavelo. Existing process and format support; continue testing the fallback. |
| Ship an FFmpeg executable or link FFmpeg libraries | Asset/build per target, separate security updates, license review against the exact configuration. The [FFmpeg legal page](https://ffmpeg.org/legal.html) notes that enabling GPL components such as libx264 changes FFmpeg's licensing terms; linked and shipped configurations need separate review. | No package size measured. Requires tracking binary updates, target availability, redistribution notices and build configuration. |
| OS media APIs or OpenH264 plus separate AAC and MP4 components | OS APIs have different availability and format behavior by OS; need platform-specific backends and real machines. OpenH264's [FAQ](https://www.openh264.org/faq) and [Cisco binary license](https://www.openh264.org/BINARY_LICENSE.txt) distinguish particular Cisco distribution terms from source builds. OpenH264 alone does not provide AAC or an MP4 muxer. | No size measured. Additional platform adapters, installers/runtime checks, codecs, or FFI. |

Pinned versions: [`rff-codec-h264` 0.3.39](https://docs.rs/rff-codec-h264/0.3.39) and `rff-codec` 0.9.15 (Apache-2.0), with [`rusty_h264` 1.0.0](https://crates.io/crates/rusty_h264) (BSD-2-Clause) and its `asm` feature; [`rusty_aac` 2.3.1](https://crates.io/crates/rusty_aac) and `hound` 3.5.1 (Apache-2.0) for AAC-LC and integer PCM WAV; [`rff-format-mp4` 0.9.15](https://docs.rs/rff-format-mp4/0.9.15) plus `rff-format` and `rff-core` 0.9.15 (Apache-2.0). `Cargo.lock` records all indirect versions. This identifies package copyright licenses, not patent clearance. Before distributing a binary with the feature or changing defaults, audit the full transitive notice set and review H.264/AAC patent and distribution obligations for the intended build, territories and channels. Tramavelo's own `LICENSE` distinguishes third-party components. A successful local build does not settle any of this. For alternatives, [`mp4`](https://crates.io/crates/mp4) is only a container library and its edit-list integration was not tested here; [`oxideav-aac`](https://crates.io/crates/oxideav-aac) 0.2.0 lists a higher Rust requirement than the project's 1.89.

## Build and use

```sh
cargo build --release --locked --features native-media
BIN="$(pwd)/target/release/tramavelo"
EMPTY_PATH="$(mktemp -d)"
PATH="$EMPTY_PATH" "$BIN" video frames --fps 30 --output silent.mp4 --media native
PATH="$EMPTY_PATH" "$BIN" video frames --fps 30 --audio mix.wav --output with-audio.mp4 --media native
PATH="$EMPTY_PATH" "$BIN" timeline inspect project.json --media native
PATH="$EMPTY_PATH" "$BIN" timeline preview project.json --frame 15 --output still.png --media native
PATH="$EMPTY_PATH" "$BIN" timeline export project.json --output cut.mp4 --media native
```

- **Export:** 8-bit H.264 Constrained Baseline, progressive, limited-range 4:2:0, BT.709 matrix and primaries with sRGB transfer. Even dimensions, maximum 4096 per side and 8,294,400 pixels (the `video` command retains its existing PNG dimension limits), 1–120 integer FPS, within the coded H.264 level's frame and scan-rate limits, 1–10,000 frames, and 1 GiB per MP4. Audio can be omitted or supplied as mono/stereo 16/24/32-bit integer PCM WAV, 44.1 or 48 kHz, at most 256 MiB. It must start at zero and match the video to within one PCM sample. No resampling, audio trim, mixing, separate track delays, or `video --subtitles` filter in this backend. Titles drawn by `timeline` or captions drawn by `motion` are already pixels and do work.
- **Timeline MP4 import:** Nonfragmented local `avc1` MP4 with one `mdat`, one H.264 picture track, and optionally one `mp4a` AAC track (ignored, never mixed into the project). Picture dimensions and integer FPS must match the canvas. Use progressive 8-bit Constrained Baseline, one stable SPS/PPS, the same limited-range BT.709/sRGB colour tags as native export, square pixels, an identity display transform and a CFR grid starting on an IDR at zero with no video edits or reordered pictures. Native seek starts at the nearest indexed IDR, then decodes forward. There is no scaling, frame-rate conversion, colour space conversion between profiles, HDR, rotation, field pictures or arbitrary codec support. If the file does not fit this profile, try the default FFmpeg backend; that backend also has its own timeline input limits.
- The MP4 profile is intentionally small. The reader limits metadata to 8 MiB, enforces sample and index budgets before codec decoding, and rejects samples outside the file's media region. The timeline's existing 2 GiB decoded RGB scratch limit still applies. Use media from sources you trust; the experimental parser and codecs have not had an independent security audit.
- Native export opens a staging file in the output directory. It reopens the file and decodes the full video, checks the zero-based frame grid, dimensions, count and duration, and when present decodes every AAC access unit. AAC-LC uses a single normal-speed edit to skip priming and cut tail padding. The decoded presentation starts at zero and must match the supplied PCM length. This is a timing/decodability check, not a guarantee that lossy AAC or H.264 preserve every signal value. The CLI publishes only after verification, with `video --overwrite` required for replacement; `timeline export` never replaces an existing file. The MP4 puts metadata at the end; no fast-start promise in the native backend.

## Reproduce the checks

Run from the repository root. The Python fixture generator uses FFmpeg/ffprobe as **independent oracles** and gives every native CLI invocation an empty PATH. It synthesizes the source PNGs and PCM, as well as a separately encoded multi-GOP H.264 file for the import test. No media files are downloaded.

```sh
cargo test --release --locked --features native-media --bin tramavelo native_media::tests
cargo build --release --locked --features native-media --bin tramavelo
python3 tests/native-media/run.py target/release/tramavelo
```

The fixture checks silent and AAC-LC output at 720×1280, 30 fps and 1.000 s, with a picture change and a tone starting at 0.500 s. It verifies 30 decoded pictures and checks actual decoded RGB and PCM with the independent oracle. The native tests also check exact presentation sample counts and per-channel onset in mono/stereo at both WAV rates, with and without tail padding. The import test seeks into a later GOP of the externally encoded clip and compares its pixels, then renders and exports a trimmed project. The failure cases include an unsupported profile, an edit list, truncation, and failure to overwrite a valid MP4 when the new WAV is incomplete. This does not measure quality or throughput for long or complex scenes. In external players or tools, use track presentation duration; raw PCM dumps can still include final padding.

At the #24 merge, stripped x86-64 Linux release binaries built on the same checkout with Rust 1.89.0, `--release --locked` and `CARGO_PROFILE_RELEASE_STRIP=symbols`: **4,261,680 bytes** by default and **7,552,200 bytes** with native media (about **3.14 MiB** more). These are executable sizes, not installer or dependency download sizes.

## Colour contract of the FFmpeg MP4 path

The PNG sequence the engine writes is full-range sRGB. The FFmpeg path converts
it explicitly to limited-range BT.709 and tags the stream, instead of letting the
encoder pick a matrix:

```
scale=in_range=full:out_range=tv:in_color_matrix=bt709:out_color_matrix=bt709,format=yuv420p,setparams=color_primaries=bt709:color_trc=bt709:colorspace=bt709:range=tv
```

Any earlier filter, such as burned-in subtitles, runs first in the same chain.
The stream carries `color_range=tv`, `color_space=bt709`, `color_transfer=bt709`
and `color_primaries=bt709`.

Verified on this machine with a synthetic 720x1280 portrait chart (flat patches,
neutrals and a dark gradient), encoded through `tramavelo video` and decoded as
BT.709:

| Patch | Source RGB | Decoded RGB | Largest channel delta |
| --- | --- | --- | --- |
| green | 35, 228, 35 | 34, 228, 33 | 2 |
| red | 228, 35, 35 | 227, 33, 32 | 3 |
| blue | 35, 35, 228 | 33, 33, 227 | 2 |
| mid grey | 128, 128, 128 | 128, 128, 128 | 0 |
| white | 235, 235, 235 | 235, 235, 235 | 0 |
| black | 18, 18, 18 | 17, 17, 17 | 1 |
| dark gradient | 98, 98, 98 | 97, 97, 97 | 1 |

Three levels on a saturated patch is 4:2:0 chroma subsampling, not a matrix
error: an untagged stream decoded as BT.709 moved the same green patch to
19, 195, 28. The subtitles path reports the same tags. The native media backend
keeps its own documented BT.709/sRGB contract; this change touches the FFmpeg
path only.

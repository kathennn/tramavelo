# Tramavelo 0.4.0 stable CLI and engine

Tramavelo 0.4.0 is the stable release of the Rust CLI and engine for production workflows, including CPU rendering, reproducible frame sequences and 2D motion graphics. It is the main Tramavelo distribution. The crates.io publication is separate from the desktop download. **Beta 1 applies only to the optional, unsigned desktop app**, which uses the same engine and adds a timeline editor. Start with the desktop sample to split or move a shot and preview the result without an AI account.

## Desktop app (Beta 1)

[Download the five installers](https://github.com/kathennn/tramavelo/releases/tag/v0.4.0-beta.1) for Linux x86-64, Windows x86-64, and macOS Apple Silicon and Intel. The release includes per-platform checksums and inventories.

- **Edit and preview in English or Spanish.** The app uses Qt Quick and the same Rust engine as the CLI. It offers frame stepping, a short silent preview, timeline editing, export progress and keyboard-editable project and export paths. It is a timeline editor, not a general-purpose 2D drawing or 3D modeling tool. [Desktop guide](desktop.md) · [App captures](media/desktop/wayland/)
- **Export MP4 with FFmpeg installed separately.** The beta ships no native H.264/AAC encoders, FFmpeg or ffprobe. Use a build with libx264, an AAC encoder and ffprobe. The app shows an [installation prompt](media/desktop/beta/ffmpeg-install-help.png) when the tools are missing. You do not need separate software to edit or preview the bundled PNG and WAV project. MP4 sources also need FFmpeg.
- **Use local actions only when you turn them on.** The optional stdio bridge speaks MCP 2025-11-25 and exposes inspection, validation and timeline edits, with permission by session and an explicit review of proposed actions in the app. Edits are staged separately and source files stay unchanged. There is no listener, background sharing or automatic publication. The beta does not expose the MCP render/export tools. Optional provider chat is separate. [Local bridge guide](local-bridge.md)

### Before installing

- The beta targets Linux x86-64 (.deb and AppImage), Windows x86-64 (NSIS), and macOS Apple Silicon and Intel (separate disk images). It has no trusted release signature: the macOS bundle is not signed with a Developer ID certificate and is not notarized. Windows or macOS may warn or refuse to launch it. Do not bypass system security or managed-device policies to run it.
- Qt 6.12.1 has a [known font-loading issue](https://www.qt.io/blog/security-advisory-cve-2026-124650-qt) that can close the app. This beta does not fix it. Save often and keep your original projects.
- Automated installer checks do not cover a physical computer. The user's PC, physical Intel Wayland and a desktop FUSE mount are not qualified. Linux AppImage testing uses its extracted payload. See the [desktop guide](desktop.md) for testing and distribution notes.
- All downloads should come from the official release and match the per-platform SHA-256 file. Checksums are not signatures. The release provides Qt source, the rebuilt Linux ICU source and patch, and the AppImage runtime source separately from the installers.

## CLI

| Work | Included changes |
| --- | --- |
| Assemble | [Timeline trims, splits, transitions and preview/export](timeline.md); [editable project templates](templates.md); [draft review frames](draft-preview.md); [serial render queue](render-queue.md). |
| Style | [Named motion presets](motion-presets.md); [timed 2.5D timeline layers and cards](timeline-layers.md); [portrait captions](portrait-captions.md). |
| Build and sequence 3D | [Procedural scenes](procedural-3d.md), [reusable GLB cast, props and gestures](asset-catalog.md), and [cinematic shot sequences](cinematic-shots.md). |
| Work with sound and speech | [Local audio mix](audio-mix.md), [procedural music](music-bed.md), [native captions](captions.md), [Linux offline voices](offline-voices.md), [narration alignment](narration-alignment.md) and [directed Spanish narration with local sound cues](directed-narration.md). |

The CLI's default build does not require a GPU. Experimental Vulkan visibility is an opt-in backend for supported scenes; shading and timeline export still run on the CPU. The timeline project format can change between versions, so keep your original projects. Offline voices ship on supported little-endian Linux x86-64 and arm64 targets; other platforms can use prepared narration WAV files. The model-assisted alignment route has its own optional feature and local model requirements.

## Install the CLI

Install the stable CLI from [crates.io](https://crates.io/crates/tramavelo/0.4.0) with `cargo install tramavelo --version 0.4.0 --locked`. The registry release is separate from the desktop beta. Cargo builds the Rust source archive locally. The default feature set has no native H.264/AAC implementation, desktop Qt or Vulkan requirement. MP4 import and export can use FFmpeg/ffprobe installed separately; the experimental `native-media` feature is an opt-in local build, not a codec shipped with the desktop beta. Whether particular codec use or further distribution needs patent rights depends on the applicable terms and jurisdiction; the project's source license does not settle that question.

## Requirements and license

Rust 1.89 remains the minimum for the CLI. The repository keeps the [Creator License](../LICENSE); bundled dependencies, font files and voice resources keep their own terms. See the [changelog](CHANGELOG.md). GitHub hosts the desktop installers; crates.io is the distribution channel for the stable CLI.

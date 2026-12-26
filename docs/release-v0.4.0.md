# Tramavelo v0.4.0

This release adds a local desktop workbench and a set of experimental CLI tools for assembling short videos. Start with the included sample: a 2D title, a 3D shot, a caption and an audio track. You can open it, move or split a shot, preview the result and export a verified MP4 without an AI account.

## Desktop

- **Edit and preview in English or Spanish.** The app uses Qt Quick and the same Rust engine as the CLI. It offers frame stepping, a short silent preview, timeline editing, export progress and keyboard-editable project and export paths. It is a timeline editor, not a general-purpose 2D drawing or 3D modeling tool. [Desktop guide](desktop.md) · [App captures](media/desktop/wayland/)
- **Export without a separate encoder.** The desktop uses the experimental native H.264/AAC path for its supported profile. For broader CLI MP4 input and output, FFmpeg and ffprobe remain the default. [Native media profile](native-media.md)
- **Use local actions only when you turn them on.** The optional stdio bridge speaks MCP 2025-11-25 and exposes the v1 local project tools, with permission by session and an explicit review of proposed actions in the app. Edits are staged separately and source files stay unchanged. There is no listener, background sharing or automatic publication. Optional provider chat is separate. [Local bridge guide](local-bridge.md)

Candidates have been built as Linux x86-64 DEB and AppImage, Windows x86-64 NSIS, and macOS DMG for Apple Silicon and Intel. These are automated package checks, not a hardware or OS support promise. Public installers are not yet available. See the [package qualification guide](desktop.md) for what remains before distribution.

## CLI

| Work | Included changes |
| --- | --- |
| Assemble | [Timeline trims, splits, transitions and preview/export](timeline.md); [editable project templates](templates.md); [draft review frames](draft-preview.md); [serial render queue](render-queue.md). |
| Style | [Named motion presets](motion-presets.md); [timed 2.5D timeline layers and cards](timeline-layers.md); [portrait captions](portrait-captions.md). |
| Build and sequence 3D | [Procedural scenes](procedural-3d.md), [reusable GLB cast, props and gestures](asset-catalog.md), and [cinematic shot sequences](cinematic-shots.md). |
| Work with sound and speech | [Local audio mix](audio-mix.md), [procedural music](music-bed.md), [native captions](captions.md), [Linux offline voices](offline-voices.md), [narration alignment](narration-alignment.md) and [directed Spanish narration with local sound cues](directed-narration.md). |

These project formats and media features are experimental. The CLI's default build does not require a GPU. Optional Vulkan visibility does not move shading or the timeline/export path to the GPU. Offline voices ship on supported little-endian Linux x86-64 and arm64 targets; other platforms can use prepared narration WAV files. The model-assisted alignment route has its own optional feature and local model requirements.

## Requirements and license

Rust 1.89 remains the minimum for the CLI. The repository keeps the [Creator License](../LICENSE); bundled dependencies, font files and voice resources keep their own terms. See the [changelog](CHANGELOG.md). Version 0.4.0 is not yet on crates.io.

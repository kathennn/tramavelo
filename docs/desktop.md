# Tramavelo Desktop development and package checks

Tramavelo Desktop is a Qt 6 Quick/QML interface over the same Rust commands used in the terminal. The prototype uses the native CPU media path. It does not invoke FFmpeg for preview or export. Frame stepping shows the full still; **Play preview** prepares up to four seconds of local video frames for a silent timed preview. The verified MP4 includes the project audio. The included example combines a generated 2D title and a generated 3D shot with audio and a caption track. The current editor changes the timeline; it is not a general 2D drawing or 3D modeling tool.

## Build an unsigned test package

Install CMake 3.24+, a C++20 toolchain, Python 3.9+, Rust 1.89+ and Qt 6.8+ with Qt Quick, Quick Controls, LinguistTools and Qt Wayland Client on Linux. Use a platform-native compiler compatible with the selected Qt build. Install working platform development libraries; for Linux these include OpenGL/EGL, Wayland and XKB. For authenticated chat, add QtKeychain 0.18 or later built against the same Qt. Use `-DTRAMAVELO_REQUIRE_KEYCHAIN=ON` when the package must support storing credentials. On Linux, provide a desktop Secret Service or KWallet. Builds without QtKeychain can use keyless endpoints only. Qt and Rust are **build** dependencies, not additional commands the user should install for the bundled sample.

```sh
cmake -S desktop -B desktop-build -G Ninja -DCMAKE_BUILD_TYPE=Release \
  -DCMAKE_PREFIX_PATH=/path/to/Qt/6.8.3/gcc_64 -DBUILD_TESTING=ON
cmake --build desktop-build
cpack --config desktop-build/CPackConfig.cmake -B desktop-pack
```

CMake builds and bundles a locked Rust executable with `native-media`. Add `-DTRAMAVELO_ENABLE_VULKAN=ON` to include the optional Vulkan code path on Linux or Windows. The CPU features never require a Vulkan driver. `-DTRAMAVELO_ENGINE=/absolute/path/to/tramavelo` can reuse a native-media build for local debugging; do not use a reused binary for release qualification. A testing build adds `--smoke-test <empty-folder>`. Build without it for distribution. Nothing here publishes an installer.

## Qualification, not a claim of support

| Platform | Current test package | Before distribution |
| --- | --- | --- |
| Linux x86-64 | CPack self-extracting archive | Verify the intended baseline distribution and its system libraries; test a fresh install on both Wayland and X11, including a physical font-rich Intel Wayland system. Document how to install and remove it; verify the signed checksum and origin. |
| macOS | CPack disk-image target | On clean supported architectures, test the bundle with the Qt runtime and engine included, Developer ID sign the app and bundled code, notarize, staple and verify Gatekeeper from a clean profile. |
| Windows | CPack NSIS installer target | On a clean test machine, verify the included dependencies, sign the installer and shipped binaries and check install/uninstall. |

For all targets, record the architecture, Qt and engine build, exact package checksum and the OS version. Generate a dependency/license inventory for the exact artifacts. Include the project's license, the Noto Sans font license, third-party notices, and the license texts and source/relinking information required by the particular Qt distribution. Review the native media dependency licenses and any distribution obligations before shipping. Consult the [Qt deployment guide](https://doc.qt.io/qt-6/deployment.html) and [Qt LGPL obligations](https://www.qt.io/development/open-source-lgpl-obligations). This is a release gate, not a statement of legal clearance.

## Repeatable sample check

1. Install into a fresh location. Run on a normal desktop with the normal font catalogue. On Linux test the default launch and a separate `--software` launch. Confirm that a real first window appears and not a blank pane. Note the Qt platform, compositor and actual hardware. A virtual compositor is useful evidence, but not physical-machine coverage.
2. Without network access or an AI account, switch English to Spanish and back, including restart. Open the included sample, create a separate copy and move or split a shot using the keyboard. Confirm the project saved, reopens unchanged, and the preview and caption are visible before and after the cut. Check the key controls in the OS accessibility tree, including status and export progress.
3. Export to a new local `.mp4`. The app verifies the container before publishing it and refuses to replace an existing file. Check that cancel does not create or corrupt the target, and repeat with an unwritable or unsupported destination. The built-in sample is 216 × 384, 12 fps, 48 video frames and 4 seconds, with sound. Use an independent examiner after export, not as a requirement of the app.
4. Repeat on each documented OS from the packaged install, not the developer build tree. Keep the screenshots and independent media report with the package test record. Do not put real user projects, API keys, absolute home paths or dumps into public test artifacts.

## Optional Vulkan source preview

**3D source** opens a local GLB separate from the timeline. Render the bundled example or select a GLB and, when it contains multiple cameras or animations, enter the desired name or index. The preview uses a fixed portrait frame and does not replace existing clips. CPU is always the initial choice. **Check Vulkan** asks the same Rust engine to initialize an eligible device; an unavailable build, driver or device leaves the toggle disabled. No CPU adapter is called a GPU. When explicitly selected, the renderer reports the actual visibility and shading paths and the Vulkan tile count for the rendered frame. CPU handles shading, and a Vulkan request may result in zero offloaded tiles. Read the [Vulkan limits](experimental-gpu.md). This does not accelerate timeline composition/export or change Qt drawing. The software Vulkan parity test uses Mesa lavapipe; physical GPU coverage is still required before making driver-specific claims.

## Optional chat

The editor has no configured endpoint and makes no assistant request on startup. To make a request, open **AI chat**, enter the full OpenAI-compatible chat completions URL and model name, then review and confirm what will be sent. Use an `https://` endpoint for an API key, saved only in the OS credential store, or a keyless loopback URL such as `http://127.0.0.1:11434/v1/chat/completions`. The app does not follow redirects or share application cookies. A stored key is bound to its full endpoint. Delete it from the same endpoint in the chat panel. Do not put keys in the URL or message.

By default a request includes only the current message and model name. You can optionally send the displayed timeline summary for that one request; it omits filenames, source paths, rendered media and caption text. No earlier questions or responses are resent automatically. Model responses are plain text and cannot modify the project. See `ctest --test-dir desktop-build -R desktop-assistant --output-on-failure` for local mock checks. A Linux test also ran against [llama.cpp b7650](https://github.com/ggml-org/llama.cpp/releases/tag/b7650) and the [TinyStories test fixture](https://huggingface.co/ggml-org/tiny-llamas/blob/main/stories15M-q4_0.gguf) on loopback without network access. A separate isolated GNOME Secret Service test saved, read and removed a synthetic key. These checks do not qualify other providers or the system keychain on other platforms.

A Linux x86-64 development smoke test of the installed self-extracting archive has passed on a headless Weston compositor with Qt software drawing, the unmodified system font catalogue and only loopback. Run `TRAMAVELO_ISOLATE_NETWORK=1 bash desktop/tests/linux-installed-smoke.sh <test-installer.sh> <new-output-directory>` on Linux with unprivileged network namespaces available; it checks the bundle and independently verifies the MP4. The [prototype screenshots](media/desktop/wayland/) are from that run. The installed app switched languages, rendered 2D and 3D previews, played a short silent preview, split a shot with the keyboard, verified and saved an MP4, refused to overwrite and cancelled without publishing another file. Qt exposed names and button roles for project creation, splitting and export; that is not a full operating-system screen-reader test. The test also used the 3D source tool from the keyboard and verified that the actual CPU visibility and shading paths were reported. The three-OS Actions workflow runs an installer smoke test for each target rather than qualifying the build tree. An independent ffprobe check reported 48 H.264 frames and AAC, both four seconds. This does not qualify macOS, Windows, physical Intel Wayland hardware, signing or distribution.

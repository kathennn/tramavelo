# Local project bridge (experimental)

Tramavelo's optional local bridge exposes a small, typed project API (v1.0.0) via [MCP 2025-11-25 stdio](https://modelcontextprotocol.io/specification/2025-11-25/basic/transports). It does not advertise compatibility with later specifications or every agent client. The desktop and the example client below use the same bridge without a remote service. The bridge does not start on its own, listen on a port, use an AI API key, or require a provider account.

The unsigned desktop beta and a CLI built with `local-bridge` alone provide inspection, scene validation and timeline edits on PNG/WAV projects. They do not launch FFmpeg or offer MP4 rendering/export over MCP. To try the complete native media bridge on a local development build, explicitly enable both `local-bridge` and `native-media`.

## Start or revoke a session

In the app, open a timeline and choose **AI chat → Local actions → Choose folder and allow…**. Pick an existing export directory that is neither inside the project directory nor one of its parents. The folder confirmation starts a new session for the open project. Each action then has its own review and confirmation. A provider response is plain text. You can copy a proposal into the local tab to inspect and approve it, but the app does not run it, send the local tool results back, or give the provider access to the bridge. Use **Stop local session**, close chat, or close or reload the project to revoke the session. Starting again takes a fresh copy of the project. Already exported files are not deleted.

For another client, build with the `local-bridge` feature and configure an explicit stdio executable and argument list. Substitute absolute paths chosen by the owner; don't start a session from a path suggested by the model without review. Use the client's approval settings to review edit, render and export calls. When you need to revoke the session, close its stdin or stop the process and remove the saved client configuration if it can launch the bridge again.

```sh
cargo build --locked --release --features local-bridge,native-media
/path/to/tramavelo mcp --authorize-local --project /path/to/work/project.json --output /path/to/exports
```

Initialize with `protocolVersion: "2025-11-25"`, send `notifications/initialized`, then use `tools/list` to discover the exact input schemas or `tools/call` to run one action. Each request and reply is one UTF-8 JSON line. In the desktop local tab the editor accepts the `tools/call` parameters alone, for example `{"name":"project_inspect","arguments":{}}`.

## Available actions

| Tool | Arguments and effect |
| --- | --- |
| `project_inspect` | `{}`. Returns timeline dimensions, clip ranges, audio presence and the session revision. It does not return original project text or source paths. |
| `scene_validate` | `{"kind":"motion2d","file":"signal-2d.json"}` or `{"kind":"glb","file":"beacon.glb"}`. Validates a scoped relative file using the existing renderer. 2D loads declared local assets such as fonts; 3D requires a self-contained GLB. Validation does not add or render a clip. |
| `timeline_edit` | `split` (`clip`, `at`), `move` (`clip`, `to`), `trim` (`clip`, `start`, `count`), `audio` (`file`, a scoped PCM WAV), or `clear_audio` (no additional fields). Put the operation name in `operation`. Clips are zero-indexed; frame values are integers. Edits are made only to this session's working copy. |
| `render_start` | `{}`. In a `native-media` build, starts native rendering of the current session revision and returns the session job ID. |
| `render_status` | `{"job":1}`. Returns state, frame counts, verification and a structured error if the render failed. |
| `render_cancel` | `{"job":1}`. Requests cancellation; check status until the state changes from `cancelling`. |
| `export_mp4` | `{"job":1,"name":"review.mp4"}`. Saves a verified job under a new filename in the approved export directory and returns its local path. No overwrite option. |

Tool results carry `structuredContent`; rejected calls set `isError` and return a stable error code and message. Only one render job is tracked at a time. Export its verified file before starting another. Neither a failed/cancelled job nor a rejected export replaces a previous file.

Project assets are read only when needed for the selected timeline or an approved validation or audio action. The bridge rejects absolute asset paths, parent traversal, relative symlinks, hard-linked inputs, Windows device aliases, and filenames that are not a single `.mp4` name for export. It won't follow a substituted export directory. Keep the two chosen directories under your control and don't run this prototype with a shared writable workspace or as a stronger OS user. The bridge is an application-level restriction, not a replacement for OS isolation when running untrusted local programs or media. It uses bounded requests and private working storage; project files are never executed as commands. The normal workspace remains unchanged, and output copying requires a filesystem that supports hard links. No shell, generic file reads or writes, file deletion, networking or automatic publishing actions are exposed.

## Run the generic example

The Python client needs only Python 3.9+ and a feature-enabled CLI. Use a new output folder outside the project folder. For example, build the desktop-equivalent sample from the repo root:

```sh
root=$(mktemp -d)
mkdir "$root/project" "$root/exports"
python3 desktop/examples/build_sample.py target/release/tramavelo . "$root/project"
python3 examples/bridge/client.py target/release/tramavelo "$root/project/project.json" "$root/exports"
```

The client inspects the timeline, splits its first clip, waits for MP4 verification, and prints the local path to `review.mp4` without opening the app. Running the example is approval for those actions in the two supplied locations. Use `--name` with a new filename for a repeat. Check both builds with `cargo test --locked --features local-bridge --test local_bridge` and `cargo test --locked --features local-bridge,native-media --test local_bridge`. Desktop installer smoke tests also exercise the scoped workflow separately from provider chat.

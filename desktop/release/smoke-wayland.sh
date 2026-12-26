#!/usr/bin/env bash
# Drive the installed production GUI under an isolated accessibility bus.
set -euo pipefail
[[ $# == 2 ]]
program=$(realpath -- "$1")
work=$2
mkdir -p "$work"/{home,data,config,cache,runtime,checks}
chmod 700 "$work/runtime"
export HOME="$work/home" XDG_DATA_HOME="$work/data" XDG_CONFIG_HOME="$work/config"
export XDG_CACHE_HOME="$work/cache" XDG_RUNTIME_DIR="$work/runtime"
export QT_QPA_PLATFORM=wayland WAYLAND_DISPLAY=tramavelo-release LC_ALL=C.UTF-8
unset QT_ROOT_DIR QTDIR FONTCONFIG_FILE QT_PLUGIN_PATH QML_IMPORT_PATH QML2_IMPORT_PATH QT_QUICK_BACKEND LD_LIBRARY_PATH
weston_bin=${WESTON_BIN:-weston}
weston_help=$("$weston_bin" --help 2>&1 || true)
if grep -q -- '--renderer' <<<"$weston_help"; then drawing=(--renderer=pixman); else drawing=(--use-pixman); fi
"$weston_bin" --backend=headless-backend.so --shell=kiosk-shell.so --socket="$WAYLAND_DISPLAY" \
    --idle-time=0 --width=1440 --height=900 --no-config "${drawing[@]}" >"$work/weston.log" 2>&1 &
weston_pid=$!
cleanup() {
    kill "$weston_pid" 2>"$work/stop.log" || true
    wait "$weston_pid" || true
}
trap cleanup EXIT
for _ in $(seq 1 50); do
    [[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]] && break
    sleep .1
done
[[ -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ]] || { cat "$work/weston.log"; exit 1; }
script_dir=$(dirname -- "${BASH_SOURCE[0]}")
if ! dbus-run-session -- bash "$script_dir/../tests/linux-atspi-installed.sh" "$program" "$work/checks"; then
    for f in "$work/weston.log" "$work/checks/app.log"; do [[ ! -f "$f" ]] || cat "$f"; done
    exit 1
fi

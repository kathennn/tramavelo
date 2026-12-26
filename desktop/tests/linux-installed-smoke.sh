#!/usr/bin/env bash
# Run the Linux test installer in a fresh prefix under headless Weston.
set -euo pipefail
if [[ $# -ne 2 ]]; then
    printf 'usage: %s <test-installer.sh> <new-output-directory>\n' "$0" >&2
    exit 2
fi
package=$(realpath "$1")
output=$(realpath -m "$2")
[[ -f "$package" && ! -e "$output" ]]
mkdir -p "$output"
work=$(mktemp -d)
weston_pid=
cleanup() {
    if [[ -n "$weston_pid" ]]; then
        kill "$weston_pid" 2>"$work/stop.log" || true
        wait "$weston_pid" || true
    fi
    rm -rf -- "$work"
}
trap cleanup EXIT
mkdir "$work/install" "$work/runtime" "$work/data" "$work/config"
chmod 700 "$work/runtime"
bash "$package" --skip-license --exclude-subdir --prefix="$work/install"
export XDG_RUNTIME_DIR="$work/runtime" XDG_DATA_HOME="$work/data" XDG_CONFIG_HOME="$work/config"
export LC_ALL=C.UTF-8
unset FONTCONFIG_FILE QT_PLUGIN_PATH QML_IMPORT_PATH QT_QUICK_BACKEND
weston_bin=${WESTON_BIN:-weston}
weston_help=$("$weston_bin" --help 2>&1 || true)
if grep -q -- '--renderer' <<<"$weston_help"; then drawing=(--renderer=pixman); else drawing=(--use-pixman); fi
"$weston_bin" --backend=headless-backend.so --shell=kiosk-shell.so --socket=tramavelo-preview \
    --idle-time=0 --width=1440 --height=900 --no-config "${drawing[@]}" >"$output/weston.log" 2>&1 &
weston_pid=$!
for _ in $(seq 1 50); do
    [[ -S "$work/runtime/tramavelo-preview" ]] && break
    sleep .1
done
[[ -S "$work/runtime/tramavelo-preview" ]] || { cat "$output/weston.log"; exit 1; }
mkdir "$output/captures"
launch=()
if [[ ${TRAMAVELO_ISOLATE_NETWORK:-0} == 1 ]]; then
    launch=(unshare -Urn)
fi
env QT_QPA_PLATFORM=wayland WAYLAND_DISPLAY=tramavelo-preview "${launch[@]}" \
    "$work/install/bin/TramaveloDesktop" --software --smoke-test "$output/captures"
python3 "$(dirname -- "${BASH_SOURCE[0]}")/verify-smoke-media.py" "$output/captures" --bridge
if [[ ${TRAMAVELO_VERIFY_ATSPI:-0} == 1 ]]; then
    mkdir "$work/atspi-home" "$work/atspi-data" "$work/atspi-config" "$work/atspi-cache"
    env HOME="$work/atspi-home" XDG_DATA_HOME="$work/atspi-data" XDG_CONFIG_HOME="$work/atspi-config" \
        XDG_CACHE_HOME="$work/atspi-cache" QT_QPA_PLATFORM=wayland WAYLAND_DISPLAY=tramavelo-preview \
        "${launch[@]}" dbus-run-session -- bash "$(dirname -- "${BASH_SOURCE[0]}")/linux-atspi-installed.sh" \
        "$work/install/bin/TramaveloDesktop" "$output/atspi"
fi

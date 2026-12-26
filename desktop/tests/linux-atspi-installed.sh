#!/usr/bin/env bash
# Test the packaged process through a separate, fresh accessibility bus.
set -euo pipefail
[[ $# == 2 ]]
program=$1
output=$2
script_dir=$(dirname -- "${BASH_SOURCE[0]}")
mkdir -p "$output"
export QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1
mode=()
if [[ ${TRAMAVELO_SMOKE_NO_FFMPEG:-0} == 1 ]]; then
    mkdir -p "$output/empty-path"
    env PATH="$output/empty-path" "$program" --software >"$output/app.log" 2>&1 &
    mode=(--no-ffmpeg)
else
    "$program" --software >"$output/app.log" 2>&1 &
fi
pid=$!
cleanup() {
    kill "$pid" 2>>"$output/app.log" || true
    wait "$pid" || true
}
trap cleanup EXIT
if ! timeout 35s /usr/bin/python3 "$script_dir/linux-atspi-smoke.py" "$output" "${mode[@]}"; then
    cat "$output/app.log"
    exit 1
fi
if [[ ${TRAMAVELO_SMOKE_NO_FFMPEG:-0} == 1 ]]; then
    if [[ -n ${TRAMAVELO_SMOKE_SCREENSHOT:-} ]]; then
        python3 -c 'from PIL import ImageGrab; import sys; ImageGrab.grab().save(sys.argv[1])' "$TRAMAVELO_SMOKE_SCREENSHOT"
    fi
else
    python3 "$script_dir/verify-smoke-media.py" "$output"
fi

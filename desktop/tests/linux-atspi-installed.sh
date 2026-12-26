#!/usr/bin/env bash
# Test the packaged process through a separate, fresh accessibility bus.
set -euo pipefail
[[ $# == 2 ]]
program=$1
output=$2
script_dir=$(dirname -- "${BASH_SOURCE[0]}")
mkdir -p "$output"
export QT_LINUX_ACCESSIBILITY_ALWAYS_ON=1
"$program" --software >"$output/app.log" 2>&1 &
pid=$!
cleanup() {
    kill "$pid" 2>>"$output/app.log" || true
    wait "$pid" || true
}
trap cleanup EXIT
timeout 35s /usr/bin/python3 "$script_dir/linux-atspi-smoke.py" "$output"
python3 "$script_dir/verify-smoke-media.py" "$output"

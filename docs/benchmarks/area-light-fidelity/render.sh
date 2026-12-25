#!/usr/bin/env bash
# Usage: bash render.sh BIN BASELINE_BIN CYCLES_DIR LUT OUTPUT_DIR
set -euo pipefail
if (( $# != 5 )); then echo 'usage: render.sh BIN BASELINE_BIN CYCLES_DIR LUT OUTPUT_DIR' >&2; exit 2; fi
bin=$1; baseline=$2; inputs=$3; lut=$4; out=$5
mkdir -p "$out"
for case in baseline rough-floor normal-map warm-fill shadowless-fill; do
    args=(render "$inputs/$case.glb" --camera GoldenCamera --size 192x144 --rest --frame 0
        --threads 2 --jobs 1 --quality max --shadows 4 --lighting "$inputs/$case.lights.json"
        --reference-settings "$inputs/$case.look.json" --lut "$lut" --format json --profile)
    for backend in reference avx2 avx512; do
        dest="$out/$case-$backend"
        "$bin" "${args[@]}" --backend "$backend" --output "$dest.png" > "$dest.json" 2> "$dest.log"
    done
    if [[ $case == warm-fill || $case == shadowless-fill ]]; then
        dest="$out/$case-v010"
        "$baseline" "${args[@]}" --backend reference --output "$dest.png" > "$dest.json" 2> "$dest.log"
    fi
done

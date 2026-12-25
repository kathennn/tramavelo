#!/usr/bin/env bash
set -euo pipefail
if [[ $# != 1 ]]; then printf 'Usage: bash examples/timeline/make-fixture.sh NEW_DIR\n' >&2; exit 2; fi
root=$(cd "$(dirname -- "${BASH_SOURCE[0]}")/../.." && pwd)
cli=${TRAMAVELO_BIN:-tramavelo}
out=$1
mkdir -- "$out"
cp -- "$root/examples/timeline/"{project,motion}.json "$root/examples/motion/"{NotoSansDisplay-Bold.ttf,OFL.txt} "$out/"
"$cli" motion "$out/motion.json" --output "$out/motion-frames" --threads 1
"$cli" render "$root/examples/orbital-relay.glb" --camera Camera --clip Motion --frames '0..=3' --fps 10 --size 96x54 --quality preview --threads 1 --output "$out/orbit-frames"
ffmpeg -nostdin -v error -n -f lavfi -i 'color=c=blue:s=96x54:r=10' -frames:v 1 -threads:v 1 "$out/still.png"
ffmpeg -nostdin -v error -n -f lavfi -i 'color=c=yellow:s=96x54:r=10' -frames:v 5 -pix_fmt yuv420p -c:v libx264 -threads:v 1 "$out/insert.mp4"
ffmpeg -nostdin -v error -n -f lavfi -i 'sine=frequency=440:sample_rate=48000:duration=0.3' -af 'adelay=900:all=1' -c:a pcm_s16le "$out/mix.wav"

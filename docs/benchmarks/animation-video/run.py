#!/usr/bin/env python3
"""Time a synthetic Orbital Relay run through a verified MP4 (Python stdlib)."""
import json
import os
import platform
import shutil
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]


def main():
    if len(sys.argv) != 3:
        sys.exit('usage: run.py /path/to/tramavelo NEW_OUTPUT_DIR')
    binary = Path(sys.argv[1]).resolve(strict=True)
    output = Path(sys.argv[2]).resolve()
    output.mkdir(parents=True, exist_ok=False)
    cpu = platform.processor()
    if Path('/proc/cpuinfo').is_file():
        cpu = next((x.split(':', 1)[1].strip() for x in Path('/proc/cpuinfo').read_text().splitlines()
                    if x.startswith('model name')), cpu)
    host = {'arch': platform.machine(), 'cpu': cpu, 'available_logical_cpus': (
        len(os.sched_getaffinity(0)) if hasattr(os, 'sched_getaffinity') else os.cpu_count()),
        'ffmpeg': subprocess.check_output(['ffmpeg', '-version'], text=True).splitlines()[0]}
    os.chdir(output)

    def measure(args, capture=True):
        start = time.perf_counter()
        done = subprocess.run(args, check=True, text=True, stdout=subprocess.PIPE if capture else None)
        stop = time.perf_counter()
        return start, stop, json.loads(done.stdout) if capture else None

    def ms(t):
        return round(t * 1_000, 3)

    start = time.perf_counter()
    shutil.copy2(ROOT / 'examples/make.py', '.')
    g0, g1, _ = measure([sys.executable, 'make.py'], False)
    r0, r1, render = measure([binary, 'render', 'orbital-relay.glb', '--manifest', '--camera', 'Camera',
        '--clip', 'Motion', '--lighting', 'orbital-relay.lights.json', '--frames', '0..=47', '--fps', '24',
        '--size', '640x360', '--quality', 'balanced', '--shadows', '2', '--backend', 'reference',
        '--threads', '2', '--jobs', '1', '--output', 'frames', '--format', 'json'])
    v0, v1, video = measure([binary, 'video', 'frames', '--manifest', '--size', '640x360', '--codec', 'h264',
        '--output', 'orbital-relay-workflow.mp4', '--format', 'json'])
    assert render['rendered_frames'] == video['count'] == 48 and video['manifest_verified']
    report = {'host': host, 'wall_ms': {'prepare_and_export': ms(g1-start), 'python_generator': ms(g1-g0),
        'gap_before_render': ms(r0-g1), 'render_command': ms(r1-r0), 'gap_before_video': ms(v0-r1),
        'video_command': ms(v1-v0), 'start_to_verified_mp4': ms(v1-start)}, 'render': render, 'video': video}
    Path('timings.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps(report['wall_ms'], indent=2))


if __name__ == '__main__':
    main()

#!/usr/bin/env python3
"""Run matched quality settings against three original fixtures on Linux."""
import argparse
import json
import os
from pathlib import Path
import platform
import shutil
from statistics import median
import subprocess

ROOT = Path(__file__).resolve().parents[3]
GOLDEN = 'tests/golden/scenes/'
CASES = {
    'geometry': (GOLDEN + 'depth-clipping.glb', ['--camera', 'GoldenCamera', '--rest', '--size', '640x640', '--frame', '0']),
    'textures': (GOLDEN + 'normals-uv.glb', ['--camera', 'GoldenCamera', '--rest', '--size', '640x640', '--frame', '0', '--lighting', GOLDEN + 'key.lights.json']),
    'animation': ('examples/orbital-relay.glb', ['--camera', 'Camera', '--clip', 'Motion', '--size', '768x432', '--frames', '47..=49', '--lighting', 'examples/orbital-relay.lights.json']),
}
PRESETS = {'preview': 4, 'balanced': 9, 'max': 25}


def render(timer, binary, name, args, preset, folder):
    output = folder / f'{name}-{preset}'
    rss_file = folder / 'rss.tmp'
    cmd = [*timer, '-f', '%M', '-o', str(rss_file), str(binary), 'render', args[0], *args[1],
           '--fps', '24', '--exposure', '1', '--quality', preset, '--threads', '2', '--jobs', '1',
           '--backend', 'reference', '--format', 'json', '--overwrite', '--output', str(output)]
    run = subprocess.run(cmd, cwd=ROOT, capture_output=True, text=True)
    if run.returncode:
        raise RuntimeError(run.stderr)
    data = json.loads(run.stdout)
    rss = int(rss_file.read_text().strip())
    rss_file.unlink()
    if rss <= 0:
        raise RuntimeError('timer did not report positive peak RSS')
    assert data['quality'] == preset and data['coverage_samples'] == PRESETS[preset]
    assert data['shadow_setting'] == 2 and data['backend_requested'] == 'reference'
    timings = data['timings']
    return dict(frame_numbers=[r['frame'] for r in timings], work_ms=data['measured_work_ms'],
                work_ms_per_png=data['measured_work_ms'] / len(timings),
                raster_ms_per_frame=sum(r['render_ms'] for r in timings) / len(timings),
                peak_rss_kib=rss)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('output_dir', type=Path)
    parser.add_argument('--repeats', type=int, default=5)
    args = parser.parse_args()
    if platform.system() != 'Linux' or args.repeats < 1:
        parser.error('requires Linux and at least one repeat')
    if Path('/usr/bin/time').is_file():
        timer = ['/usr/bin/time']
    elif shutil.which('busybox'):
        timer = ['busybox', 'time']
    else:
        parser.error('requires GNU time or BusyBox time')
    folder = args.output_dir.resolve()
    folder.mkdir(parents=True, exist_ok=True)
    data = dict(system=platform.system(), machine=platform.machine(),
                logical_cpus_available=len(os.sched_getaffinity(0)), timer=" ".join(timer), repeats=args.repeats, cases={})
    for name, settings in CASES.items():
        runs = {k: [] for k in PRESETS}
        order = list(PRESETS)
        for i in range(args.repeats):
            for preset in order[i % 3:] + order[:i % 3]:
                runs[preset].append(render(timer, args.binary.resolve(), name, settings, preset, folder))
        data['cases'][name] = dict(asset=settings[0], flags=settings[1], presets={
            k: dict(coverage_samples=PRESETS[k],
                    median_work_ms_per_png=median(r['work_ms_per_png'] for r in v),
                    median_raster_ms_per_frame=median(r['raster_ms_per_frame'] for r in v),
                    max_peak_rss_kib=max(r['peak_rss_kib'] for r in v), runs=v)
            for k, v in runs.items()})
        print(name, {k: (round(v['median_work_ms_per_png'], 1), v['max_peak_rss_kib'])
                     for k,v in data['cases'][name]['presets'].items()}, flush=True)
    (folder / 'results.json').write_text(json.dumps(data, indent=2) + '\n')


if __name__ == '__main__':
    main()

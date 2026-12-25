#!/usr/bin/env python3
"""Compare native scalar and SIMD with the same scene, output and CPU settings."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import platform
from statistics import median
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[3]
SCENE = 'examples/orbital-relay.glb'
FLAGS = ['--camera', 'Camera', '--clip', 'Motion', '--lighting', 'examples/orbital-relay.lights.json',
         '--frames', '47..=49', '--fps', '24', '--size', '768x432', '--quality', 'max', '--shadows', '2',
         '--threads', '2', '--jobs', '1', '--exposure', '1', '--format', 'json', '--overwrite']


def cpu_details():
    data = {}
    for line in Path('/proc/cpuinfo').read_text().splitlines():
        k, sep, v = line.partition(':')
        if sep and k.strip().lower() in {'model name', 'cpu implementer', 'cpu part', 'features', 'flags'}:
            data.setdefault(k.strip().lower(), v.strip())
    return data


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('binary', type=Path)
    p.add_argument('output', type=Path)
    p.add_argument('--repeats', type=int, default=5)
    p.add_argument('--require', default=None, choices=['avx2', 'avx512', 'neon'])
    args = p.parse_args()
    if platform.system() != 'Linux' or args.repeats < 1:
        p.error('requires Linux and at least one measured repeat')
    cpu = cpu_details()
    features = set((cpu.get('flags', '') + ' ' + cpu.get('features', '')).split())
    native = platform.machine()
    modes = ['reference']
    if native == 'x86_64' and 'avx2' in features:
        modes.append('avx2')
        if {'avx512f', 'avx512dq'} <= features:
            modes.append('avx512')
    if native == 'aarch64' and 'asimd' in features:
        modes.append('neon')
    if args.require and args.require not in modes:
        p.error(f'{args.require} was not reported on this CPU')
    modes += ['auto']
    results = {k: [] for k in modes}
    with tempfile.TemporaryDirectory(prefix='tramavelo-simd-') as tmp:
        for i in range(args.repeats + 1):
            for k in modes[i % len(modes):] + modes[:i % len(modes)]:
                folder = Path(tmp) / k
                cmd = [str(args.binary.resolve()), 'render', SCENE, *FLAGS, '--backend', k, '--output', str(folder)]
                run = subprocess.run(cmd, cwd=ROOT, check=True, capture_output=True, text=True)
                r = json.loads(run.stdout)
                assert r['backend_requested'] == k and r['coverage_samples'] == 25
                want = modes[-2] if k == 'auto' else k
                assert r['backend_selected'] == want
                assert r['visibility_backends'] == [{'reference':'scalar', 'neon':'neon'}.get(want, 'avx2')]
                files = sorted(folder.glob('frame-*.png'))
                assert len(files) == 3
                hashes = [hashlib.sha256(f.read_bytes()).hexdigest() for f in files]
                if i:
                    results[k].append(dict(work_ms_per_png=r['measured_work_ms']/3, selected=want,
                                           visibility=r['visibility_backends'], shading=r['shading_backends'],
                                           sha256_png=hashes))
    hashes = results['reference'][0]['sha256_png']
    for k,v in results.items():
        if not all(row['sha256_png'] == hashes for row in v):
            raise RuntimeError(f'{k} does not match scalar PNGs byte for byte')
    data = dict(machine=native, cpu=cpu, logical_cpus_available=len(os.sched_getaffinity(0)),
                scene=SCENE, flags=FLAGS, repeats=args.repeats, warmup_passes_per_backend=1,
                png_bytes_equal=True, results={k:dict(median_ms_per_png=median(x['work_ms_per_png'] for x in v), runs=v) for k,v in results.items()})
    args.output.write_text(json.dumps(data, indent=2)+'\n')
    print(json.dumps({k:round(v['median_ms_per_png'],2) for k,v in data['results'].items()}))


if __name__ == '__main__':
    main()

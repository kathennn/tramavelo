#!/usr/bin/env python3
"""Measure paired small batches on synthetic assets, and verify decoded RGB."""
import argparse
import json
import os
from pathlib import Path
import re
import statistics
import struct
import subprocess
import time

from PIL import Image


def changed(input_path, force_remove):
    src = input_path.read_bytes()
    n = struct.unpack_from('<I', src, 12)[0]
    doc = json.loads(src[20:20+n])
    data = src[20+n:]
    for m in doc['materials']:
        for key in force_remove:
            m.pop(key, None)
            m.get('pbrMetallicRoughness', {}).pop(key, None)
    j = json.dumps(doc, separators=(',', ':')).encode()
    j += b' ' * (-len(j) % 4)
    return struct.pack('<4sIIII', b'glTF', 2, 20+len(j)+len(data), len(j), 0x4E4F534A)+j+data


def run(bin_path, inputs, fixture, opt, out, backend='avx512', n=6, shadows=4, use_lights=True):
    out.mkdir()
    frames = out/'frames'
    scene = inputs / (fixture+'.glb')
    settings = ['--lighting', str(inputs/('motion-stage-textured.lights.json' if fixture != 'lattice-array' else fixture+'.lights.json'))] if use_lights else []
    cmd = [str(bin_path), 'render', str(scene), '--size', '540x960', '--camera', 'Camera', '--clip', 'Motion',
           '--fps', '24', '--frames', f'0..={n-1}', '--quality', 'max', '--shadows', str(shadows),
           '--backend', backend, '--threads', '2', '--jobs', '1', '--timeline', str(inputs/'samples.json'),
           '--profile', '--format', 'json', '--output', str(frames), *settings]
    reports = out/'report.json'; log = out/'profile.log'
    t = time.monotonic()
    with reports.open('w') as stdout, log.open('w') as stderr:
        with subprocess.Popen(cmd, stdout=stdout, stderr=stderr) as child:
            _, status, usage = os.wait4(child.pid, 0)
            child.returncode = os.waitstatus_to_exitcode(status)
            if child.returncode:
                raise subprocess.CalledProcessError(child.returncode, cmd)
    wall = time.monotonic() - t
    d = json.loads(reports.read_text()); text = log.read_text()
    tile = [(float(a), float(b)) for a,b in re.findall(r'triangle_visibility=([\d.]+) surface_and_srgb=([\d.]+)',text)]
    return dict(fixture=fixture, variant=opt, frame_count=d['frames'], wall_s=wall, wall_s_per_png=wall/d['frames'],
                p95_ms=d['p95_frame_ms'], rss_KiB=usage.ru_maxrss,
                effective_backends=sorted(set(re.findall(r'profile_backend ([^\n]+)',text))),
                worker_ms_visibility_median=statistics.median(row[0] for row in tile),
                worker_ms_shade_and_srgb_median=statistics.median(row[1] for row in tile))


def rgb(path):
    with Image.open(path) as im:
        return im.size, im.convert('RGB').tobytes()


def compare(expected, actual):
    expected, actual = [sorted((p/'frames').glob('*.png')) for p in (expected, actual)]
    assert [p.name for p in actual] == [p.name for p in expected] and actual
    count = 0
    for a,b in zip(expected, actual, strict=True):
        (x, ca), (y, cb) = rgb(a), rgb(b)
        assert x == y and ca == cb, f'decoded RGB mismatch: {a.name}'
        count += x[0]*x[1]
    return count


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--baseline', type=Path, required=True)
    p.add_argument('--candidate', type=Path, required=True)
    p.add_argument('--fixtures', type=Path, required=True)
    p.add_argument('--out', type=Path, required=True)
    p.add_argument('--repeats', type=int, default=3)
    p.add_argument('--mode', choices=['gate','profile','avx2','extended'], required=True)
    a = p.parse_args()
    out=a.out.resolve(); out.mkdir()
    inputs=a.fixtures.resolve(); results=[]
    if a.mode == 'profile':
        src=inputs/'motion-stage-textured.glb'
        for label,keys in [('no-normal',['normalTexture']), ('no-base',['baseColorTexture']),
                           ('no-orm',['metallicRoughnessTexture']), ('no-ao',['occlusionTexture'])]:
            dst=inputs/(label+'.glb'); dst.write_bytes(changed(src, keys))
        for fixture, mode, shadows, lights in [
            ('motion-stage-textured','full',4,True), ('no-normal','remove normal map',4,True),
            ('no-base','remove base color map',4,True), ('no-orm','remove metallic/roughness map',4,True),
            ('no-ao','remove occlusion map',4,True), ('motion-stage-textured','no shadow queries',0,True),
            ('motion-stage-textured','ambient only; no direct BRDF or shadows',0,False),
        ]:
            results.append(run(a.baseline.resolve(), inputs, fixture, mode, out/str(len(results)), n=3,
                               shadows=shadows, use_lights=lights))
    else:
        backend='avx2' if a.mode=='avx2' else 'avx512'
        scenes=[('extended-material', 3)] if a.mode == 'extended' else [('motion-stage-textured',6),('lattice-array',3),('extended-material',3)]
        for scene,n in scenes:
            ref=out/(scene+'-scalar'); run(a.baseline.resolve(), inputs, scene, 'scalar parity reference', ref, n=n, backend='reference')
            count=1 if scene == 'extended-material' and a.mode != 'extended' else a.repeats
            for r in range(count):
                labels=[('base',a.baseline),('candidate',a.candidate)]
                if r%2: labels.reverse()
                for label,b in labels:
                    d=out/f'{scene}-{label}-{r+1}'
                    entry=run(b.resolve(), inputs, scene, label, d, n=n, backend=backend)
                    entry['exact_rgb_pixels_vs_scalar']=compare(ref,d)
                    results.append(entry)
    (out/'results.json').write_text(json.dumps(results, indent=2)+'\n')
    print(json.dumps(results, indent=2))


if __name__ == '__main__':
    main()

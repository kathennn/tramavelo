#!/usr/bin/env python3
"""Compare decoded RGB; write JSON for the exact gate and the Blender comparison."""
import argparse
import json
from pathlib import Path

from PIL import Image

CASES = ('baseline', 'rough-floor', 'normal-map', 'warm-fill', 'shadowless-fill')


def read(path):
    with Image.open(path) as im:
        if im.size != (192, 144):
            raise ValueError(f'{path}: expected 192x144, got {im.size}')
        rgb = im.convert('RGB').tobytes()
    return list(zip(rgb[::3], rgb[1::3], rgb[2::3]))


def metrics(a, b):
    delta = [[abs(x-y) for x, y in zip(p, q)] for p, q in zip(a, b, strict=True)]
    return dict(changed_pixels=sum(any(p) for p in delta), max_channel_delta=max(map(max, delta)),
                mean_absolute_rgb=sum(map(sum, delta))/(3*len(delta)))


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--cycles', type=Path, required=True)
    p.add_argument('--eevee', type=Path, required=True)
    p.add_argument('--tramavelo', type=Path, required=True)
    a = p.parse_args()
    cases = {}
    for name in CASES:
        ref = read(a.tramavelo/f'{name}-reference.png')
        row = {'exact_rgb': {b: metrics(ref, read(a.tramavelo/f'{name}-{b}.png')) for b in ('avx2', 'avx512')}}
        if name != 'shadowless-fill':
            row['cycles_vs_tramavelo'] = metrics(read(a.cycles/f'cycles-{name}.png'), ref)
        cases[name] = row
    ee_on, ee_off = (read(a.eevee/f'eevee-{n}.png') for n in ('warm-fill', 'shadowless-fill'))
    new_on, new_off = (read(a.tramavelo/f'{n}-reference.png') for n in ('warm-fill', 'shadowless-fill'))
    old_on, old_off = (read(a.tramavelo/f'{n}-v010.png') for n in ('warm-fill', 'shadowless-fill'))
    roi = [i for i, (p, q) in enumerate(zip(ee_off, ee_on, strict=True)) if sum(p)-sum(q) >= 24]

    def subset(rgb):
        return [rgb[i] for i in roi]

    out = dict(dimensions=[192, 144], cases=cases, warm_fill_default_vs_v010=metrics(old_on, new_on),
        v010_fill_toggle=metrics(old_on, old_off), eevee_fill_toggle=metrics(ee_on, ee_off),
        new_tramavelo_fill_toggle=metrics(new_on, new_off),
        eevee_shadowless_vs_v010=metrics(ee_off, old_off), eevee_shadowless_vs_new=metrics(ee_off, new_off),
        eevee_lit_region=dict(minimum_mean_rgb_increase=8, pixels=len(roi),
            v010=metrics(subset(ee_off), subset(old_off)), candidate=metrics(subset(ee_off), subset(new_off))))
    print(json.dumps(out, indent=2))
    if any(v['changed_pixels'] for row in cases.values() for v in row['exact_rgb'].values()):
        raise SystemExit('SIMD parity failed')
    if out['warm_fill_default_vs_v010']['changed_pixels'] or out['v010_fill_toggle']['changed_pixels']:
        raise SystemExit('unexpected default/old behavior')


if __name__ == '__main__':
    main()

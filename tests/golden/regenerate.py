#!/usr/bin/env python3
"""Explicitly stage/review fresh scalar PNGs. No automatic golden updates."""
import argparse
import json
import os
from pathlib import Path
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parent


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('--reference-bin', type=Path, required=True)
    p.add_argument('--reference-revision', required=True)
    p.add_argument('--write-expected', action='store_true', required=True,
                   help='replace all checked-in PNGs after every render succeeds')
    a = p.parse_args()
    m = json.loads((ROOT / 'manifest.json').read_text())
    if a.reference_revision != m['reference_revision']:
        p.error('wrong reference revision; build the pinned commit')
    with tempfile.TemporaryDirectory(dir=ROOT) as tmp:
        staged = Path(tmp)
        for case in m['cases']:
            # The single shadowless light has the same output as disabling shadows globally.
            # Its existing scalar golden predates the per-light flag.
            if 'golden' in case:
                continue
            out = staged / (case['id'] + '.png')
            cmd = [str(a.reference_bin.resolve()), 'render', 'scenes/' + case['scene'], *m['common_args'],
                   *case['args'], '--backend', 'reference', '--overwrite', '--output', str(out)]
            report = json.loads(subprocess.check_output(cmd, cwd=ROOT, text=True))
            if report['backend_requested'] != 'reference' or report['timings'][0]['sample_time'] != case['seconds'] or not out.is_file():
                raise RuntimeError('unexpected renderer output: ' + case['id'])
            print(case['id'], case['seconds'])
        for out in staged.glob('*.png'):
            os.replace(out, ROOT / 'expected' / out.name)


if __name__ == '__main__':
    main()

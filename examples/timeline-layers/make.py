#!/usr/bin/env python3
"""Build the local 2D/3D example project, without FFmpeg or downloaded media."""
import argparse
from pathlib import Path
import shutil
import struct
import subprocess
import zlib


def marker(path):
    w, h = 48, 36
    rows = []
    for y in range(h):
        row = bytearray([0])
        for x in range(w):
            d = abs(x - w / 2) / 21 + abs(y - h / 2) / 15
            row.extend((244, 158, 57, 255 if 0.55 < d < 1 else 0))
        rows.append(row)

    def chunk(kind, payload):
        return struct.pack('>I', len(payload)) + kind + payload + struct.pack('>I', zlib.crc32(kind + payload))

    path.write_bytes(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0))
                     + chunk(b'IDAT', zlib.compress(b''.join(rows))) + chunk(b'IEND', b''))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--tramavelo', default='tramavelo')
    args = parser.parse_args()
    out = args.output.resolve()
    src = Path(__file__).resolve().parent
    bin_path = shutil.which(args.tramavelo)
    if bin_path is None:
        parser.error('cannot find tramavelo; set --tramavelo')
    out.mkdir()
    for name in ('motion.json', 'project.json'):
        shutil.copyfile(src / name, out / name)
    for name in ('stage.json', 'sequence.json'):
        shutil.copyfile(src.parent / 'cinematic' / name, out / name)
    shutil.copyfile(src.parent / 'motion' / 'NotoSansDisplay-Bold.ttf', out / 'type.ttf')
    marker(out / 'signal-marker.png')

    def cli(*argv):
        subprocess.run([str(Path(bin_path).resolve()), *argv], cwd=out, check=True)

    cli('motion', 'motion.json', '--output', 'motion-frames')
    cli('scene', 'build', 'stage.json', '--output', 'beacon.glb')
    cli('scene', 'sequence', 'render', 'sequence.json', '--output', 'stage-frames', '--threads', '2')
    shutil.copyfile(out / 'stage-frames/frame-000008.png', out / 'a.png')
    shutil.copyfile(out / 'stage-frames/frame-000017.png', out / 'b.png')
    cli('timeline', 'inspect', 'project.json')


if __name__ == '__main__':
    main()

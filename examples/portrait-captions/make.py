#!/usr/bin/env python3
"""Assemble the original portrait caption demo at 360p or 720p wide."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--width', type=int, choices=(360, 720), default=360)
    parser.add_argument('--tramavelo', default='tramavelo')
    args = parser.parse_args()
    out = args.output.resolve()
    src = Path(__file__).resolve().parent
    engine = shutil.which(args.tramavelo)
    if engine is None:
        parser.error('cannot find tramavelo; set --tramavelo')
    engine = str(Path(engine).resolve())
    out.mkdir()
    scale = args.width // 360
    width, height = args.width, 640 * scale
    fonts = {'regular': 'NotoSansMono-Regular.ttf', 'bold': 'NotoSansMono-Bold.ttf'}
    for filename in fonts.values():
        shutil.copyfile(src.parent / 'motion' / filename, out / filename)
    shutil.copyfile(src / 'cues.json', out / 'cues.json')
    track = json.loads((src / 'track.json').read_text())
    shutil.copyfile(src.parent / 'cinematic/stage.json', out / 'stage.json')
    sequence = json.loads((src.parent / 'cinematic/sequence.json').read_text())
    sequence.update(width=width, height=height)

    def save(name, data):
        (out / name).write_text(json.dumps(data, indent=2) + '\n')

    def cli(*argv):
        subprocess.run([engine, *argv], cwd=out, check=True)

    def rect(x, y, w, h, rgba):
        return {'content': {'kind': 'shape', 'shape': {
            'kind': 'rect', 'x': x * scale, 'y': y * scale, 'w': w * scale, 'h': h * scale},
            'fill': {'kind': 'solid', 'color': rgba}}}

    def mark(text):
        return {'kind': 'label', 'position': [12 * scale, 10 * scale], 'text': text,
                'font': fonts['bold'], 'px': 15 * scale, 'color': [231, 249, 255]}

    motion = {'schema': 1, 'width': width, 'height': height, 'fps': 10, 'frames': 14,
              'background': [22, 45, 66, 255], 'fonts': fonts,
              'layers': [rect(24, 233, 312, 125, [27, 67, 94, 255]),
                         rect(52, 281, 256, 3, [108, 231, 226, 255])]}
    save('motion-base.json', motion)
    save('motion-captioned.json', {**motion, 'layers': motion['layers'] + [{'content': {'kind': 'captions', **track}}]})
    cli('motion', 'motion-base.json', '--frame', '0', '--output', 'base-2d')
    save('sequence.json', sequence)
    cli('scene', 'build', 'stage.json', '--output', 'beacon.glb')
    cli('scene', 'sequence', 'preview', 'sequence.json', '--frame', '8', '--output', 'base-3d.png')
    timeline = {'schema': 1, 'width': width, 'height': height, 'fps': 10,
                'safe_area_percent': [8, 8, 8, 9], 'fonts': fonts,
                'sources': {'motion': {'kind': 'still', 'path': 'base-2d/frame-000000.png'},
                            'scene': {'kind': 'still', 'path': 'base-3d.png'}},
                'clips': [{'source': 'motion', 'count': 3}, {'source': 'scene', 'count': 11}],
                'captions': {'x': 0, 'y': 0, 'track': track},
                'layers': [{'id': 'reserved-band', 'at': 0, 'count': 14, 'z': 2,
                            'size': [288 * scale, 42 * scale],
                            'keys': [{'frame': 0, 'position': [36 * scale, 450 * scale]}],
                            'source': {'kind': 'group', 'items': [
                                {'kind': 'rect', 'rect': [0, 0, 288 * scale, 42 * scale], 'rgba': [17, 36, 55, 255]},
                                mark('BEACON CONTROL')]}}]}
    save('project.json', timeline)
    cli('timeline', 'inspect', 'project.json')


if __name__ == '__main__':
    main()

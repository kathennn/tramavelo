#!/usr/bin/env python3
"""Independent check of the installed app's sample export (test-only)."""
import argparse
import json
from pathlib import Path
import subprocess

parser = argparse.ArgumentParser(description=__doc__)
parser.add_argument('folder', type=Path)
parser.add_argument('--bridge', action='store_true', help='also require the local MCP export')
args = parser.parse_args()
folder = args.folder
outputs = [(folder / 'verified.mp4', 'ffprobe.json')]
if args.bridge:
    outputs.append((folder / 'bridge-output/review.mp4', 'bridge-ffprobe.json'))
for video, report in outputs:
    raw = subprocess.check_output([
        'ffprobe', '-v', 'error', '-show_entries', 'stream=codec_name,width,height,nb_frames,duration',
        '-of', 'json', str(video),
    ], text=True, encoding='utf-8')
    (folder / report).write_text(raw, encoding='utf-8')
    print(raw)
    streams = json.loads(raw)['streams']
    assert len(streams) == 2, streams
    picture, audio = streams
    assert (picture['codec_name'], picture['width'], picture['height'], int(picture['nb_frames'])) == ('h264', 216, 384, 48), picture
    assert audio['codec_name'] == 'aac', audio
    assert abs(float(picture['duration'])-4) < 0.002 and abs(float(audio['duration'])-4) < 0.002, streams
assert not (folder / 'cancelled.mp4').exists()

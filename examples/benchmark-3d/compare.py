#!/usr/bin/env python3
"""Reject changed decoded pixels, timing, or decoded audio in two benchmark runs."""
import argparse
import json
from fractions import Fraction
from pathlib import Path
import subprocess


def get(root, *argv):
    return subprocess.check_output(argv, cwd=root)


def hashes(root, pattern):
    out = get(root, 'ffmpeg', '-nostdin', '-v', 'error', '-xerror', *pattern,
              '-map', '0:v:0', '-threads:v', '1', '-pix_fmt', 'rgb24', '-fps_mode', 'passthrough',
              '-f', 'framehash', '-hash', 'sha256', '-')
    return [x.split(',')[-1].strip() for x in out.decode().splitlines() if not x.startswith('#')]


def equal(a, b, count, label):
    if len(a) != count or len(b) != count:
        raise SystemExit(f'{label}: expected {count} frames, got {len(a)} and {len(b)}')
    for i, (x, y) in enumerate(zip(a, b)):
        if x != y:
            raise SystemExit(f'{label}: first difference at frame {i}')


def grid(root, count, fps, timebase):
    output = get(root, 'ffprobe', '-v', 'error', '-select_streams', 'v:0', '-show_frames',
                 '-show_entries', 'frame=best_effort_timestamp,duration', '-of', 'json', 'export.mp4')
    data = json.loads(output)['frames']
    if len(data) != count:
        raise SystemExit(f'{root}: unexpected frame count {len(data)}')
    for i, frame in enumerate(data):
        if (Fraction(timebase) * frame['best_effort_timestamp'] != Fraction(i, fps)
                or Fraction(timebase) * frame['duration'] != Fraction(1, fps)):
            raise SystemExit(f'{root}: bad presentation time or duration at frame {i}')


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('baseline', type=Path)
    p.add_argument('candidate', type=Path)
    a = p.parse_args()
    roots = (a.baseline.resolve(strict=True), a.candidate.resolve(strict=True))
    left, right = [json.loads((r / 'result.json').read_text()) for r in roots]
    roots = tuple(r / 'project' for r in roots)
    for key in ('resolution', 'fps', 'frames', 'input_sha256', 'video_tracks'):
        if left[key] != right[key]:
            raise SystemExit(f'Runs have different {key}')
    fps, n = left['fps'], left['frames']
    assert left['renderer_binary_sha256'] != right['renderer_binary_sha256'] or left['compose_threads'] != right['compose_threads'] or left['jobs'] != right['jobs'], 'expected two distinct configurations'
    for source in left['shot_reports_ms']:
        if left['shot_reports_ms'][source]['frames'] == 1:
            pattern = ('-i', f'{source}.png')
        else:
            pattern = ('-framerate', str(fps), '-i', f'{source}/frame-%06d.png')
        equal(*(hashes(r, pattern) for r in roots), left['shot_reports_ms'][source]['frames'], source)
    equal(*(hashes(r, ('-framerate', str(fps), '-i', 'composed/frame-%06d.png')) for r in roots), n, 'composed PNG')
    equal(*(hashes(r, ('-i', 'export.mp4')) for r in roots), n, 'decoded MP4')
    for r in roots:
        grid(r, n, fps, left['video_tracks'][0]['time_base'])
    audio = [get(r, 'ffmpeg', '-nostdin', '-v', 'error', '-xerror', '-i', 'export.mp4', '-map', '0:a:0',
                 '-f', 'hash', '-hash', 'sha256', '-c:a', 'pcm_s16le', '-') for r in roots]
    if audio[0] != audio[1]:
        raise SystemExit('decoded audio differs')
    print(f'{n} matching composed PNGs and decoded MP4 frames; all source frames, video timestamps and decoded audio match')
    print(f'Decoded audio: {audio[0].decode().strip()}')
    print(f'MP4 file bytes match: {left["video_file_sha256"] == right["video_file_sha256"]}')


if __name__ == '__main__':
    main()

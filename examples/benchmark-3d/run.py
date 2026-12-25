#!/usr/bin/env python3
"""Run one matched, fully verified 3D workload from a frozen set of source files."""
import argparse
from fractions import Fraction
import hashlib
import json
import os
from pathlib import Path
import shutil
import statistics
import subprocess
from time import perf_counter


def sha(path):
    digest = hashlib.sha256()
    with path.open('rb') as f:
        for block in iter(lambda: f.read(1 << 20), b''):
            digest.update(block)
    return digest.hexdigest()


def main():
    p = argparse.ArgumentParser(description=__doc__)
    p.add_argument('binary', type=Path)
    p.add_argument('fixture', type=Path)
    p.add_argument('output', type=Path)
    p.add_argument('--jobs', type=int, choices=[1, 2], default=1)
    p.add_argument('--compose-threads', type=int, choices=[1, 2], default=1)
    p.add_argument('--cold-input-hint', action='store_true', help='request Linux input-file page eviction before starting')
    p.add_argument('--profile-render', action='store_true', help='collect detailed renderer logs; do not compare elapsed time')
    a = p.parse_args()
    cli = str(a.binary.resolve(strict=True))
    out = a.output.resolve()
    if out.exists():
        p.error('output must be new')
    out.mkdir()
    work = out / 'project'
    shutil.copytree(a.fixture, work)
    doc = json.loads((work / 'project.json').read_text())
    w, h, fps = (doc[key] for key in ('width', 'height', 'fps'))
    count = sum(c['count'] for c in doc['clips'])
    stage = {}
    jobs = {}
    inputs = {str(x.relative_to(work)): sha(x) for x in sorted(work.iterdir()) if x.is_file()}

    def run(name, cmd, parse=False):
        begin = perf_counter()
        with (out / f'{name}.stderr').open('wb') as err:
            data = subprocess.check_output(cmd, cwd=work, stderr=err)
        stage[name] = (perf_counter() - begin) * 1e3
        (out / f'{name}.stdout').write_bytes(data)
        return json.loads(data) if parse else data

    if a.cold_input_hint:
        for name in inputs:
            with (work / name).open('rb') as f:
                os.fsync(f.fileno())
                os.posix_fadvise(f.fileno(), 0, 0, os.POSIX_FADV_DONTNEED)

    started = perf_counter()
    for name, source in doc['sources'].items():
        still = source['kind'] == 'still'
        model = {'hold': 'orbit', 'end': 'result'}.get(name, name)
        cmd = [cli, 'render', f'{model}.glb', '--camera', 'camera', '--clip', 'Motion',
               '--frames', '10..=10' if still else '0..=23', '--fps', str(fps), '--size', f'{w}x{h}',
               '--quality', 'max', '--backend', 'auto', '--shadows', '2', '--threads', '2', '--jobs',
               str(a.jobs), '--output', source['path'], '--format', 'json']
        if a.profile_render:
            cmd.append('--profile')
        jobs[name] = run(f'shot-{name}', cmd, True)
    inspection = run('project-inspect', [cli, 'timeline', 'inspect', 'project.json', '--format', 'json'], True)
    assert inspection['frames'] == count and inspection['audio'] and inspection['captions']
    compose = [cli, 'timeline', 'render', 'project.json', '--output', 'composed']
    if a.compose_threads != 1:
        compose += ['--threads', str(a.compose_threads)]
    run('compose-png', compose)
    video = run('encode-and-verify', [cli, 'video', 'composed', '--fps', str(fps), '--size', f'{w}x{h}',
                                         '--count', str(count), '--audio', 'mix.wav', '--output', 'export.mp4',
                                         '--format', 'json'], True)
    info = run('export-probe', ['ffprobe', '-v', 'error', '-show_entries',
               'stream=codec_type,codec_name,width,height,avg_frame_rate,time_base,start_pts,duration_ts,nb_frames,sample_rate,channels',
               '-of', 'json', 'export.mp4'], True)
    picture, audio = info['streams']
    assert (picture['codec_name'], picture['width'], picture['height']) == ('h264', w, h)
    assert (int(picture['nb_frames']), Fraction(picture['avg_frame_rate'])) == (count, fps)
    for stream in (picture, audio):
        assert stream['start_pts'] == 0
        assert Fraction(stream['time_base']) * stream['duration_ts'] == Fraction(count, fps)
    assert (audio['codec_name'], audio['channels'], audio['sample_rate']) == ('aac', 1, '48000')
    run('export-decode', ['ffmpeg', '-nostdin', '-v', 'error', '-xerror', '-i', 'export.mp4',
                         '-map', '0:v:0', '-map', '0:a:0', '-f', 'null', '-'])
    full = (perf_counter() - started) * 1e3
    assert {name: sha(work / name) for name in inputs} == inputs
    shot = {name: {**{key: j[key] for key in ('frames', 'device_requested', 'backend_selected', 'visibility_backends',
                     'shading_backends', 'decode_ms', 'measured_work_ms', 'total_ms')},
                   **{f'{key}_sum': sum(f[key] for f in j['timings']) for key in ('pose_ms', 'render_ms', 'png_ms')},
                   'frame_ms_sample_median': statistics.median(f['frame_ms'] for f in j['timings'])}
            for name, j in jobs.items()}
    report = {'resolution': [w,h], 'fps': fps, 'frames': count, 'jobs': a.jobs, 'compose_threads': a.compose_threads,
              'cold_input_hint': a.cold_input_hint,
              'renderer_binary_sha256': sha(Path(cli)), 'input_sha256': inputs,
              'total_ms': full, 'wall_stage_ms': stage, 'shot_reports_ms': shot,
              'video_ms': {key: video[key] for key in ('preflight_ms', 'encode_ms', 'verify_ms', 'total_ms')},
              'video_tracks': info['streams'], 'video_file_sha256': sha(work / 'export.mp4')}
    (out / 'result.json').write_text(json.dumps(report, indent=2) + '\n')
    print(json.dumps({k: v for k, v in report.items() if k not in ('input_sha256', 'shot_reports_ms')}, indent=2))


if __name__ == '__main__':
    main()

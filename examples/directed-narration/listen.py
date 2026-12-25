#!/usr/bin/env python3
"""Make an anonymous local paired speech fixture. It never installs or downloads anything."""
import argparse
from array import array
import json
import math
from pathlib import Path
import random
import shutil
import subprocess
import sys
import time
import wave

LINES = [
    '¿Has oído el clic? La luz azul parpadea dos veces.',
    'El circuito quedó cerrado. En el jardín, la señal volvió.',
    'Atención: espera un segundo. Después, pulsa el botón.',
]
TARGET_RATE = 48000


def pcm(path):
    with wave.open(str(path), 'rb') as audio:
        if audio.getnchannels() != 1 or audio.getsampwidth() != 2:
            raise ValueError('Expected signed 16-bit mono PCM')
        rate = audio.getframerate()
        decoded = array('h', audio.readframes(audio.getnframes()))
    if sys.byteorder != 'little':
        decoded.byteswap()
    return rate, decoded


def normalize(source, destination):
    rate, raw = pcm(source)
    if not raw:
        raise ValueError('Empty audition WAV')
    block = max(1, rate // 100)
    active = []
    for start in range(0, len(raw), block):
        samples = raw[start:start+block]
        ms = sum(v * v for v in samples) / len(samples)
        if ms > (32768 * 10 ** (-48 / 20)) ** 2:
            active.extend(samples)
    if not active:
        raise ValueError('Audition WAV below active level threshold')
    active_rms = math.sqrt(sum(v * v for v in active) / len(active))
    gain = min(32768 * 10 ** (-23 / 20) / active_rms,
               32767 * 10 ** (-3 / 20) / max(abs(v) for v in raw))
    out = array('h')
    for i in range(round(len(raw) * TARGET_RATE / rate)):
        index, gap = divmod(i * rate, TARGET_RATE)
        start, end = raw[min(index, len(raw)-1)], raw[min(index+1, len(raw)-1)]
        out.append(round((start + (end-start)*gap/TARGET_RATE) * gain))
    if sys.byteorder != 'little':
        out.byteswap()
    with wave.open(str(destination), 'wb') as audio:
        audio.setparams((1, 2, TARGET_RATE, 0, 'NONE', 'not compressed'))
        audio.writeframes(out.tobytes())
    return {'seconds': len(raw)/rate, 'source_rate': rate,
            'active_rms_dbfs_after': round(20*math.log10(active_rms*gain/32768), 2),
            'sample_peak_dbfs_after': round(20*math.log10(max(abs(v) for v in raw)*gain/32768), 2)}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--tramavelo', default='tramavelo')
    parser.add_argument('--espeak', default='espeak-ng')
    parser.add_argument('--seed', type=int, default=724)
    args = parser.parse_args()
    tools = [shutil.which(args.tramavelo), shutil.which(args.espeak)]
    if not all(tools):
        parser.error('both Tramavelo and the separately installed eSpeak NG are required')
    output = args.output.resolve()
    output.mkdir()
    working = output / 'private-results'
    working.mkdir()
    rng = random.Random(args.seed)
    answers, pairs = {}, []
    for row, line in enumerate(LINES, 1):
        project = working / 'voice.json'
        project.write_text(json.dumps({'schema': 2, 'voice': 'pico-es-es',
                            'language': 'es-ES', 'segments': [{'text': line}]},
                            ensure_ascii=False), encoding='utf-8')
        order = ['pico-es-es', 'espeak-ng/es']
        rng.shuffle(order)
        for letter, engine in zip('AB', order):
            sample = output / f'{row:02}-{letter}.wav'
            raw = working / f'{row:02}-{letter}.wav'
            if engine == 'pico-es-es':
                command = [tools[0], 'voices', 'render', str(project), '--output', str(raw)]
                spoken = None
            else:
                command = [tools[1], '-v', 'es', '-s', '175', '-b', '1', '--stdin', '-w', str(raw)]
                spoken = (line+'\n').encode()
            start = time.perf_counter()
            subprocess.run(command, input=spoken, stdout=subprocess.PIPE, check=True)
            elapsed = time.perf_counter()-start
            answers[sample.name] = {'voice': engine, 'synthesis_wall_ms': round(1000*elapsed,2), **normalize(raw, sample)}
        pairs.append({'pair': row, 'script': line, 'files': [f'{row:02}-{letter}.wav' for letter in 'AB']})
    (output/'pairs.json').write_text(json.dumps(pairs, ensure_ascii=False, indent=2)+'\n',encoding='utf-8')
    (working/'answer-key.json').write_text(json.dumps(answers, indent=2)+'\n',encoding='utf-8')
    print('Listen to the pairs before opening the answer key. Score intelligibility, pronunciation and naturalness separately.')


if __name__ == '__main__':
    main()

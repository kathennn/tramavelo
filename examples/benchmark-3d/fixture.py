#!/usr/bin/env python3
"""Generate frozen, synthetic source specs for the matched 3D benchmark."""
import argparse
from array import array
import json
from math import sin, tau
from pathlib import Path
import shutil
import subprocess
import sys
import wave

HERE = Path(__file__).resolve().parent
FPS = 12
FONT = "NotoSansDisplay-Bold.ttf"
BEATS = (
    ("hook", "El pulso enciende el primer nivel."),
    ("orbit", "La cámara se desplaza hacia la izquierda."),
    ("detail", "De cerca se distinguen los dos niveles."),
    ("hold", "La forma queda quieta durante la pausa."),
    ("orbit", "La luz cambia mientras sigue el recorrido."),
    ("detail", "El segundo pulso recupera el detalle."),
    ("result", "El conjunto vuelve a quedar a la vista."),
    ("end", "Fin de la muestra sintética de rendimiento."),
)


def write(path, data):
    path.write_text(json.dumps(data, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def scene(camera, color, light):
    def node(name, shape, material, translation, scale):
        return {"id": name, "translation": translation, "scale": scale,
                "primitive": {"shape": shape, "material": material, **({"segments": 20} if shape != "box" else {})}}
    return {
        "schema": 1,
        "materials": {"floor": {"base_color": [.035, .073, .115]},
                      "gold": {"base_color": [.8, .36, .09], "metallic": .25},
                      "glass": {"base_color": color, "emissive": [.10, .035, .018]}},
        "nodes": [node("floor", "box", "floor", [0, -.42, 0], [7, .28, 7]),
                  node("pedestal", "cylinder", "floor", [0, -.21, 0], [1.38, .38, 1.38]),
                  node("a", "cylinder", "gold", [0, .16, 0], [1.03, .21, 1.03]),
                  node("b", "cylinder", "gold", [0, .41, 0], [.77, .21, .77]),
                  node("pulse", "sphere", "glass", [0, .84, 0], [.43, .43, .43]),
                  {"id": "camera", "translation": camera, "camera": {"look_at": [0, .48, 0]}},
                  {"id": "key", "translation": light, "light": {"kind": "point", "intensity": 95}},
                  {"id": "fill", "translation": [-2, 2.3, -1], "light": {"kind": "point", "intensity": 48}}],
        "animations": {"Motion": [{"target": "pulse", "property": "translation", "keys": [
            {"time": t, "value": [x, y, 0]} for t, x, y in ((0, 0, .84), (.75, .18, 1.25), (1.3, -.14, 1.42), (2, 0, .84))]}]},
    }


def mix(cli, out, phrases, beat_seconds):
    """Position exact rendered synthetic phrases + a quiet tonal bed + cue pulses."""
    rate = 48000
    voices = {"schema": 1, "voice": "pico-es-es", "language": "es-ES", "pace_percent": 130,
              "segments": [{"text": phrase} for phrase in phrases]}
    write(out / "voices.json", voices)
    report = json.loads(subprocess.check_output([cli, "voices", "render", str(out / "voices.json"),
                                                  "--output", str(out / "narration.wav"), "--format", "json"]))
    with wave.open(str(out / "narration.wav"), 'rb') as f:
        assert (f.getnchannels(), f.getsampwidth(), f.getframerate()) == (1, 2, rate)
        narration = array('h', f.readframes(f.getnframes()))
    if sys.byteorder != 'little':
        narration.byteswap()
    marks = report['segments']
    cues, offsets = [], []
    for i, phrase in enumerate(phrases):
        lo, hi = marks[i]['start_sample'], marks[i]['end_sample']
        start = i * beat_seconds * rate + rate // 2
        assert hi - lo <= (beat_seconds * rate - rate // 2)
        offsets.append((start, start + hi - lo, lo))
        cues.append({"text": phrase, "start_ms": start * 1000 // rate, "end_ms": (start + hi - lo) * 1000 // rate})
    pcm = array('h')
    period = beat_seconds * rate
    bed = [round(260 * sin(tau * 110 * j / rate) + 115 * sin(tau * 165 * j / rate)) for j in range(rate)]
    effect = [round(1800 * (1 - j / 4800) * sin(tau * 660 * j / rate)) for j in range(4800)]
    for i in range(len(phrases) * period):
        start, end, offset = offsets[i // period]
        speech = int(narration[offset + i - start] * .65) if start <= i < end else 0
        h = i % period
        pcm.append(max(-32768, min(32767, speech + bed[i % rate] + (effect[h] if h < len(effect) else 0))))
    if sys.byteorder != 'little':
        pcm.byteswap()
    with wave.open(str(out / 'mix.wav'), 'wb') as f:
        f.setparams((1, 2, rate, 0, 'NONE', 'not compressed'))
        f.writeframes(pcm.tobytes())
    return cues


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('output', type=Path)
    parser.add_argument('size', choices=['diagnostic', 'portrait'])
    a = parser.parse_args()
    cli = str(a.binary.resolve(strict=True))
    out = a.output.resolve()
    out.mkdir()
    portrait = a.size == 'portrait'
    w, h = (720, 1280) if portrait else (180, 320)
    scale = w // 180
    beat = 12 if portrait else 4
    beats = BEATS if portrait else (BEATS[0], BEATS[2], BEATS[3], BEATS[-1])
    for name, camera, color, light in (
        ('hook', [2.35, 2.05, 5.7], [.11, .58, .71], [2, 3, 4]),
        ('orbit', [-2.7, 1.85, 5.8], [.34, .46, .82], [-2, 3.4, 4]),
        ('detail', [1.45, 1.12, 4.5], [.85, .24, .11], [1, 3.4, 2.4]),
        ('result', [.1, 2.35, 5.6], [.22, .57, .41], [1.8, 3, 4.3]),
    ):
        spec = out / f'{name}.json'
        write(spec, scene(camera, color, light))
        subprocess.run([cli, 'scene', 'build', str(spec), '--output', str(out / f'{name}.glb')], check=True)
    for name in (FONT, 'OFL.txt'):
        shutil.copyfile(HERE.parent / 'motion' / name, out / name)
    cues = mix(cli, out, [text for _, text in beats], beat)
    clips, titles, review = [], [], []
    for i, (name, _) in enumerate(beats):
        for j in range(beat // 2):
            clip = {"source": name, "count": 2 * FPS}
            if i and j == 0 and name == 'detail':
                clip['transition'] = {"schema": 1, "name": "dissolve", "frames": 5, "easing": "linear"}
            clips.append(clip)
        at = i * beat * FPS
        if name in ('hook', 'detail', 'end'):
            titles.append({"at": at, "count": 4 * FPS,
                           "text": {'hook': 'PULSO ORBITAL', 'detail': 'DETALLE', 'end': 'FIN DE PRUEBA'}[name],
                           "font": FONT, "px": 15 * scale, "x": 20 * scale, "y": 52 * scale,
                           "color": [168, 241, 225]})
        review.append({"name": f'{i + 1:02}-{name}', "frame": at + 12})
    doc = {"schema": 1, "width": w, "height": h, "fps": FPS,
           "sources": {name: {"kind": "png_sequence", "path": name, "fps": FPS}
                       for name in ('hook', 'orbit', 'detail', 'result') if any(k == name for k, _ in beats)},
           "clips": clips, "titles": titles, "audio": "mix.wav", "captions": {"x": w // 2, "y": 246 * scale,
                    "track": {"style": {"size": 12 * scale, "align": "center", "max_width": w * 4 // 5,
                                         "color": [255, 246, 229, 255]}, "cues": cues}}}
    doc['sources'].update(hold={"kind": "still", "path": "hold.png"}, end={"kind": "still", "path": "end.png"})
    write(out / 'project.json', doc)
    write(out / 'checkpoints.json', review)


if __name__ == '__main__':
    main()

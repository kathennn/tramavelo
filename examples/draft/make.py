#!/usr/bin/env python3
"""Create two synthetic portrait timelines; no private media or Python packages."""
import argparse
import json
from pathlib import Path
import shutil
import subprocess
import wave

ROOT = Path(__file__).resolve().parents[2]
WIDTH, HEIGHT, FPS = 180, 320, 12


def write(path, obj):
    path.write_text(json.dumps(obj, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("bin", type=str, help="path to the built Tramavelo CLI")
    parser.add_argument("output", type=Path, help="new output directory")
    args = parser.parse_args()
    cli = str(Path(args.bin).resolve(strict=True))
    out = args.output
    out.mkdir()

    motion = {
        "schema": 1, "width": WIDTH, "height": HEIGHT, "fps": FPS, "frames": 13,
        "background": [25, 38, 62, 255], "layers": [
            {"transform": {"x": 90, "y": 144}, "content": {
                "kind": "shape", "shape": {"kind": "rect", "x": -41, "y": -43, "w": 82, "h": 86},
                "fill": {"kind": "solid", "color": [41, 105, 135, 255]}}},
            {"transform": {"x": 90, "y": 144}, "content": {
                "kind": "shape", "shape": {"kind": "rect", "x": -21, "y": -23, "w": 42, "h": 46},
                "fill": {"kind": "solid", "color": [250, 164, 79, 255]}}},
        ],
    }
    for index, bg in enumerate(([25, 38, 62, 255], [56, 37, 69, 255], [28, 61, 57, 255])):
        motion["background"] = bg
        motion["layers"][1]["transform"]["x"] = 66 + index * 24
        write(out / f"motion-{index}.json", motion)
        subprocess.run([cli, "motion", str(out / f"motion-{index}.json"), "--threads", "1",
                        "--output", str(out / f"shot-{index}")], check=True)
    scene = {
        "schema": 1,
        "materials": {"body": {"base_color": [0.13, 0.42, 0.65]},
                      "signal": {"base_color": [0.95, 0.25, 0.05], "emissive": [0.3, 0.09, 0.0]}},
        "nodes": [
            {"id": "base", "translation": [0, -0.2, 0], "scale": [1.35, 0.34, 1.35],
             "primitive": {"shape": "cylinder", "material": "body", "segments": 16}},
            {"id": "beacon", "translation": [0, 0.38, 0], "scale": [0.57, 0.75, 0.57],
             "primitive": {"shape": "sphere", "material": "signal", "segments": 16}},
            {"id": "camera", "translation": [2.1, 1.7, 4.5], "camera": {"look_at": [0, 0.26, 0]}},
            {"id": "key", "translation": [-2, 3, 4], "light": {"kind": "point", "intensity": 95}},
        ],
        "animations": {"Motion": [{"target": "beacon", "property": "translation", "keys": [
            {"time": 0, "value": [0, 0.38, 0]}, {"time": 0.5, "value": [0, 0.91, 0]},
            {"time": 1, "value": [0, 0.38, 0]},
        ]}]},
    }
    write(out / "beacon.json", scene)
    subprocess.run([cli, "scene", "build", str(out / "beacon.json"), "--output", str(out / "orbit.glb")], check=True)
    subprocess.run([cli, "render", str(out / "orbit.glb"), "--camera", "camera", "--clip", "Motion",
                    "--frames", "0..=12", "--fps", str(FPS), "--size", f"{WIDTH}x{HEIGHT}",
                    "--quality", "preview", "--threads", "1", "--output", str(out / "orbit")], check=True)
    font = "NotoSansDisplay-Bold.ttf"
    for name in (font, "OFL.txt"):
        shutil.copyfile(ROOT / "examples/motion" / name, out / name)

    rate = 48000
    # Alternating PCM pulse starts at first reveal and each hard cut, with a distinct polarity.
    samples = [0] * (rate * 3)
    for frame, value in ((4, 9000), (13, -12000), (25, 16000)):
        i = frame * rate // FPS
        samples[i:i + 2400] = ([value] * 20 + [-value] * 20) * 60
    with wave.open(str(out / "mix.wav"), "wb") as wav:
        wav.setparams((1, 2, rate, len(samples), "NONE", "not compressed"))
        wav.writeframes(b"".join(s.to_bytes(2, "little", signed=True) for s in samples))

    def shot(path):
        return {"kind": "png_sequence", "path": path, "fps": FPS}

    timeline = {
        "schema": 1, "width": WIDTH, "height": HEIGHT, "fps": FPS,
        "sources": {"first": shot("shot-0"), "middle": shot("shot-1"), "close": shot("shot-2")},
        "clips": [{"source": "first", "count": 13}, {"source": "middle", "start": 1, "count": 12},
                  {"source": "close", "start": 2, "count": 11}],
        "audio": "mix.wav",
        "captions": {"x": 90, "y": 250, "track": {
            "style": {"size": 20, "color": [251, 244, 216, 255], "align": "center", "max_width": 140},
            "cues": [{"text": "REVEAL", "start_ms": 333, "end_ms": 1000},
                     {"text": "NEXT SHOT", "start_ms": 1083, "end_ms": 1833},
                     {"text": "LAST SHOT", "start_ms": 2083, "end_ms": 2583}],
        }},
        "titles": [
            {"at": 4, "count": 8, "text": "SIGNAL", "font": font, "px": 19, "x": 46, "y": 65,
             "color": [120, 230, 214]},
            {"at": 31, "count": 5, "text": "REVIEW END", "font": font, "px": 18, "x": 36, "y": 62,
             "color": [177, 220, 248]},
        ],
    }
    write(out / "portrait-2d.json", timeline)
    timeline["sources"].update(first=shot("orbit"), close=shot("orbit"))
    write(out / "portrait-3d.json", timeline)
    points = [("first frame", 0), ("first reveal", 4), ("cut to next shot", 13),
              ("second caption group", 15), ("cut to last shot", 25), ("final card", 31)]
    write(out / "review.json", [{"name": name, "frame": f} for name, f in points])


if __name__ == "__main__":
    main()

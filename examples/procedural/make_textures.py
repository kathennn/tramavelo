"""Generates the original textures used by the lathe examples.

Run from the repository root:

    python3 examples/procedural/make_textures.py

Everything here is produced from a fixed seed, so the PNGs are reproducible and
carry no third-party material: a wood grain, a tangent-space normal map derived
from it, and a marked test texture for the UV seam.
"""
import math
import random
from pathlib import Path

from PIL import Image

OUT = Path(__file__).parent / "tex"
SIZE = (512, 256)


def wood() -> Image.Image:
    w, h = SIZE
    rng = random.Random(7)
    img = Image.new("RGB", SIZE)
    px = img.load()
    for y in range(h):
        for x in range(w):
            # Growth rings along the grain, warped by a slow wobble.
            u = x / w
            v = y / h
            warp = 2.2 * math.sin(v * math.tau * 1.7) + 0.9 * math.sin(v * math.tau * 4.3 + 1.1)
            rings = 0.5 + 0.5 * math.sin((u * 9.0 + warp) * math.tau)
            fibre = 0.5 + 0.5 * math.sin((u * 220.0 + v * 6.0) * math.tau)
            grain = rings**1.6 * 0.62 + fibre * 0.38
            grain += rng.uniform(-0.03, 0.03)
            grain = min(1.0, max(0.0, grain))
            r = int(96 + 120 * grain)
            g = int(62 + 92 * grain)
            b = int(34 + 58 * grain)
            px[x, y] = (r, g, b)
    return img


def normal_map(height: Image.Image, strength: float = 2.4) -> Image.Image:
    w, h = height.size
    grey = height.convert("L")
    src = grey.load()
    out = Image.new("RGB", (w, h))
    px = out.load()
    for y in range(h):
        for x in range(w):
            left = src[(x - 1) % w, y]
            right = src[(x + 1) % w, y]
            down = src[x, (y - 1) % h]
            up = src[x, (y + 1) % h]
            dx = (left - right) / 255.0 * strength
            dy = (down - up) / 255.0 * strength
            n = (dx, dy, 1.0)
            length = math.sqrt(sum(c * c for c in n))
            px[x, y] = tuple(int((c / length * 0.5 + 0.5) * 255) for c in n)
    return out


def seam_test() -> Image.Image:
    """A marked texture: a red line on the u=0 seam and a numbered grid."""
    w, h = 256, 256
    img = Image.new("RGB", (w, h))
    px = img.load()
    quadrants = [(214, 96, 64), (96, 168, 214), (232, 214, 120), (140, 208, 150)]
    for y in range(h):
        for x in range(w):
            px[x, y] = quadrants[(y * 2 // h) * 2 + (x * 2 // w)]
    for x in range(0, w, 32):
        for y in range(h):
            px[x, y] = (28, 28, 32)
    for y in range(0, h, 32):
        for x in range(w):
            px[x, y] = (28, 28, 32)
    for y in range(h):
        for x in range(0, 4):
            px[x, y] = (240, 0, 0)
    return img


def main() -> None:
    OUT.mkdir(parents=True, exist_ok=True)
    grain = wood()
    grain.save(OUT / "wood.png")
    normal_map(grain).save(OUT / "wood-normal.png")
    seam_test().save(OUT / "seam-test.png")
    print(f"wrote {OUT}/wood.png, wood-normal.png, seam-test.png")


if __name__ == "__main__":
    main()

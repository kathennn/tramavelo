"""The next-version demo, written with build.py.

    python3 examples/motion/build-demo.py examples/motion/built-demo.json
    tramavelo motion examples/motion/built-demo.json --check

The raw JSON version of the same scene is next-version-demo.json (about 150
lines); this one is a third of that, and the chip is defined once.
"""

import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from build import (captions, counter, group, layer, linear, path, rect, route,  # noqa: E402
                   scene, solid, stroke, text, words)


def chip(title, at, appear_ms):
    """A white rounded card with a label, popped in with an overshoot."""
    return layer(
        group(
            [
                layer(
                    {"kind": "shape", "shape": rect(-430, -110, 860, 220, 40),
                     "fill": solid("#ffffff")}
                ),
                layer(text(title, font="display", size=76, color="#0e1c2e",
                           align="center"), at=(0, 26)),
            ],
            isolated=True,
        ),
        at=at,
        start_ms=appear_ms,
        end_ms=5000,
        opacity=0.0,
        **{
            "keys_inherit": True,
            "keys": [
                {"at_ms": appear_ms,
                 "transform": {"scale_x": 0.35, "scale_y": 0.35, "opacity": 0}},
                {"at_ms": appear_ms + 600,
                 "transform": {"scale_x": 1, "scale_y": 1, "opacity": 1},
                 "ease": "back"},
            ],
        },
    )


def build():
    return scene(
        1080,
        1920,
        30,
        150,
        [
            # Sea, slower than the camera.
            layer(
                {"kind": "shape", "shape": rect(-160, 1180, 1400, 820),
                 "fill": linear((0, 1180), (0, 2000),
                                [(0, "#1e6884"), (1, "#061628")])},
                parallax=0.35,
            ),
            # Map route that draws itself with marching dashes.
            layer(
                {"kind": "shape",
                 "shape": route([(120, 1520), (520, 1450), (760, 1260), (1000, 920)],
                                trim=[{"at_ms": 200, "from": 0.0, "to": 0.002},
                                      {"at_ms": 2200, "from": 0.0, "to": 1.0}]),
                 "stroke": stroke("#f6ca5b", 16, dash=[28, 18],
                                  dash_offset=[{"at_ms": 200, "value": 0},
                                               {"at_ms": 2200, "value": 140}])},
            ),
            chip("28.800 juguetes", (540, 700), 1150),
            layer(
                text("Tramavelo 0.5", font="display", size=96, align="center",
                     stroke_color="#081424", stroke_width=12,
                     shadow={"color": "#000000", "dy": 10, "blur": 14}),
                at=(540, 300),
                camera=False,
            ),
            layer(
                counter(28800, 300, 2600, suffix=" juguetes", font="display",
                        size=120, stroke_color="#081424", stroke_width=8),
                at=(90, 940),
            ),
            layer(
                captions(
                    [words(("Los", 300, 700), ("patitos", 700, 1400),
                           ("cruzaron", 1400, 2200), ("el", 2200, 2500),
                           ("mundo", 2500, 3200))],
                    pad=10,
                    active_scale=1.08,
                    font="display",
                    size=66,
                    align="center",
                    stroke_color="#0c1420",
                    stroke_width=10,
                    shadow={"color": "#000000", "dy": 6, "blur": 12},
                ),
                at=(540, 1720),
                camera=False,
            ),
        ],
        background="#0a1a2c",
        fonts={"display": "NotoSansDisplay-Bold.ttf"},
        camera_keys={
            "keys": [
                {"at_ms": 0, "zoom": 1.0},
                {"at_ms": 3200, "x": -70, "y": -50, "zoom": 1.22, "ease": "smooth"},
            ],
            "shake": {"seed": 7, "amplitude": 14, "frequency": 7,
                      "decay_ms": 550, "at_ms": 1150, "rotate_deg": 1.2},
        },
    )


if __name__ == "__main__":
    import json

    target = sys.argv[1] if len(sys.argv) > 1 else "built-demo.json"
    with open(target, "w", encoding="utf-8") as f:
        json.dump(build(), f, ensure_ascii=False, indent=1)
    print(f"wrote {target}")

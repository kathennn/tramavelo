"""One component, placed twice: as built, and smaller and flipped.

    python3 examples/motion/build-components.py /tmp/components.json
    tramavelo motion /tmp/components.json --frame 0 --output components.png
"""

import sys

sys.path.insert(0, __file__.rsplit("/", 1)[0])
from build import component, layer, rect, scene, solid  # noqa: E402


def tag(at, scale, flip=False):
    """A card with a red block on its leading edge, so a flip shows."""
    return layer(
        {
            "kind": "group",
            "isolated": True,
            "layers": [
                layer({"kind": "shape", "shape": rect(-100, -50, 200, 100, 16),
                       "fill": solid("#ffffff")}),
                layer({"kind": "shape", "shape": rect(-88, -30, 40, 60, 8),
                       "fill": solid("#d92d20")}),
            ],
        },
        at=at,
        scale=scale,
        flip=flip,
    )


def build():
    return scene(
        800,
        400,
        30,
        1,
        component(
            tag,
            plain=((200, 200), 1.0, False),
            mirrored=((600, 200), 0.6, True),
        ),
        background="#0e1c2e",
    )


if __name__ == "__main__":
    import json

    target = sys.argv[1] if len(sys.argv) > 1 else "built-components.json"
    with open(target, "w", encoding="utf-8") as f:
        json.dump(build(), f, ensure_ascii=False, indent=1)
    print(f"wrote {target}")

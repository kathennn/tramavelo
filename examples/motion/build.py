"""Tramavelo motion scene builder.

Write a scene as Python instead of raw JSON: helpers for shapes, groups, text,
counters, captions, camera keys, trimmed paths and easings, plus components that
are defined once and placed many times. The output is the same schema-1 JSON the
engine already reads, so nothing about rendering changes.

    python3 build.py demo.py scene.json
    tramavelo motion scene.json --check

Every helper returns plain dicts, so anything the builder does not cover can be
written by hand and mixed in.
"""

from __future__ import annotations

import json
import sys


def rgba(color, alpha=255):
    """Accept "#rrggbb", [r, g, b] or a full [r, g, b, a]."""
    if isinstance(color, str):
        c = color.lstrip("#")
        return [int(c[0:2], 16), int(c[2:4], 16), int(c[4:6], 16), alpha]
    color = list(color)
    return color + [alpha] if len(color) == 3 else color


def solid(color):
    return {"kind": "solid", "color": rgba(color)}


def linear(p0, p1, stops):
    return {
        "kind": "linear",
        "from": list(p0),
        "to": list(p1),
        "stops": [{"at": at, "color": rgba(c)} for at, c in stops],
    }


def rect(x, y, w, h, radius=0):
    return {"kind": "rect", "x": x, "y": y, "w": w, "h": h, "radius": radius}


def ellipse(x, y, w, h):
    return {"kind": "ellipse", "x": x, "y": y, "w": w, "h": h}


def path(*ops, trim=None):
    """ops are ("move", x, y), ("line", x, y), ("quad", cx, cy, x, y),
    ("cubic", c1x, c1y, c2x, c2y, x, y) or ("close",)."""
    out = []
    for op in ops:
        name, *points = op
        entry = {"op": name}
        if points:
            entry["p"] = list(points)
        out.append(entry)
    shape = {"kind": "path", "ops": out}
    if trim is not None:
        shape["trim"] = trim
    return shape


def route(points, trim=None, smooth=True):
    """A Catmull-Rom style route through waypoints, as one path.

    `smooth` joins each pair with a cubic; otherwise it is a polyline.
    """
    ops = [("move", *points[0])]
    for a, b in zip(points, points[1:]):
        if smooth:
            mx = (a[0] + b[0]) / 2
            my = (a[1] + b[1]) / 2
            ops.append(("cubic", mx, a[1], mx, b[1], b[0], b[1]))
        else:
            ops.append(("line", *b))
    return path(*ops, trim=trim)


def stroke(color, width, dash=None, dash_offset=None):
    out = {"color": rgba(color), "width": width}
    if dash:
        out["dash"] = list(dash)
    if dash_offset is not None:
        out["dash_offset"] = dash_offset
    return out


def keys(*pairs, ease="smooth", inherit=True):
    """keys((0, {"x": 0}), (500, {"x": 100}), ease="back") -> layer fields."""
    return {
        "keys_inherit": inherit,
        "keys": [
            {"at_ms": at, "transform": pose, "ease": ease}
            for at, pose in pairs
        ],
    }


def layer(content, at=(0, 0), start_ms=0, end_ms=None, opacity=1.0,
          scale=1.0, rotate=0.0, parallax=1.0, camera=True, flip=False, **extra):
    out = {
        "start_ms": start_ms,
        "transform": {
            "x": at[0],
            "y": at[1],
            "scale_x": -scale if flip else scale,
            "scale_y": scale,
            "rotate_deg": rotate,
            "opacity": opacity,
        },
        "content": content,
    }
    if end_ms is not None:
        out["end_ms"] = end_ms
    if parallax != 1.0:
        out["parallax"] = parallax
    if not camera:
        out["camera"] = False
    out.update(extra)
    return out


def group(layers, clip=None, isolated=False):
    out = {"kind": "group", "layers": list(layers)}
    if clip is not None:
        out["clip"] = list(clip)
    if isolated:
        out["isolated"] = True
    return out


def style(font="default", size=64, color="#ffffff", align="left",
          stroke_color=None, stroke_width=0, shadow=None, **extra):
    out = {"font": font, "size": size, "color": rgba(color), "align": align}
    if stroke_color is not None:
        out["stroke"] = {"color": rgba(stroke_color), "width": stroke_width}
    if shadow is not None:
        out["shadow"] = {
            "color": rgba(shadow.get("color", "#000000")),
            "dx": shadow.get("dx", 0),
            "dy": shadow.get("dy", 0),
            "blur": shadow.get("blur", 0),
        }
    out.update(extra)
    return out


def text(value, **style_kwargs):
    return {"kind": "text", "text": value, "style": style(**style_kwargs)}


def counter(to, from_ms, to_ms, group="es", suffix="", decimals=0,
            ease="out", from_value=0, **style_kwargs):
    return {
        "kind": "counter",
        "style": style(**style_kwargs),
        "from": from_value,
        "to": to,
        "from_ms": from_ms,
        "to_ms": to_ms,
        "decimals": decimals,
        "group": group,
        "suffix": suffix,
        "ease": ease,
    }


def captions(cues, active="#f6ca5b", pad=8, active_scale=1.0, **style_kwargs):
    return {
        "kind": "captions",
        "style": style(**style_kwargs),
        "active": rgba(active),
        "highlight": rgba(active),
        "pad": pad,
        "active_scale": active_scale,
        "cues": cues,
    }


def words(*items):
    """words(("Los", 0, 400), ("patitos", 400, 1100)) -> one cue."""
    start = items[0][1]
    end = items[-1][2]
    return {
        "start_ms": start,
        "end_ms": end,
        "words": [
            {"text": t, "start_ms": a, "end_ms": b} for t, a, b in items
        ],
    }


def camera(*pairs, shake=None, pivot=None):
    out = {
        "keys": [
            {"at_ms": at, **pose} for at, pose in pairs
        ]
    }
    if shake is not None:
        out["shake"] = shake
    if pivot is not None:
        out["pivot"] = list(pivot)
    return out


def scene(width, height, fps, frames, layers, background="#000000",
          fonts=None, camera_keys=None):
    out = {
        "schema": 1,
        "width": width,
        "height": height,
        "fps": fps,
        "frames": frames,
        "background": rgba(background),
        "layers": list(layers),
    }
    if fonts:
        out["fonts"] = dict(fonts)
    if camera_keys is not None:
        out["camera"] = camera_keys
    return out


def component(make, **instances):
    """Define a component once, place it many times.

    component(chip, at=(100, 200), at2=(400, 200)) renders the group for each
    placement with its own coordinates.
    """
    return [make(*value) if isinstance(value, tuple) else make(**value)
            for value in instances.values()]


def main(argv):
    if len(argv) != 3:
        print(__doc__)
        return 2
    module = {}
    with open(argv[1], encoding="utf-8") as f:
        exec(compile(f.read(), argv[1], "exec"), module)
    build = module.get("build")
    if build is None:
        raise SystemExit(f"{argv[1]} must define build()")
    with open(argv[2], "w", encoding="utf-8") as f:
        json.dump(build(), f, ensure_ascii=False, indent=1)
    print(f"wrote {argv[2]}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))

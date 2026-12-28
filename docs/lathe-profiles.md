# Lathe profiles: turned props from a curve

A lathe primitive revolves a 2D profile around the Y axis. It is the shortest path to the shapes a turned or thrown object has: a vessel wall, a curved shell, a cap, a foot ring.

## The schema

```json
{"id": "vessel", "translation": [-1.15, 0.1, 0],
 "primitive": {"shape": "lathe", "material": "wood", "segments": 96, "ends": "start",
   "crease_deg": 30,
   "profile": [[0.34, -0.95], [0.34, -0.86], [0.17, -0.72], [0.22, -0.52],
               [0.44, -0.10], [0.47, 0.16], [0.38, 0.44], [0.31, 0.62],
               [0.36, 0.76], [0.36, 0.84]]}}
```

| Field | Range | Meaning |
| --- | --- | --- |
| `profile` | 2..=64 samples | `[radius, height]` pairs, radius 0..=16, height -16..=16, heights strictly increasing. |
| `segments` | 8..=128 | Facets around the revolution. |
| `ends` | `open`, `start`, `end`, `capped` | Which profile ends get a flat disc. `open` is a shell, `capped` closes both. |
| `crease_deg` | 0..=180, default 35 | A profile corner sharper than this becomes a hard edge; a shallower one keeps averaged normals. |

A sample with radius 0 collapses to a point on the axis, which is how a profile closes a tip. Two neighbouring samples cannot both sit on the axis, and the profile must have at least one sample off it.

## Normals, UVs and hard edges

Each band between two samples gets its own two rings, so a corner in the profile is a real crease instead of a smoothed one: `crease_deg` decides which corners count. `u` runs once around the revolution and is duplicated at 0 and 1, so a marked texture shows one crisp line at the seam rather than a smear across the wrap. `v` follows the profile's arc length, not its height, so a texture keeps an even scale along a curve that changes slope.

The builder also writes `TANGENT` from those UVs, so a normal map on a lathe resolves against the same `u` direction as the colour map.

## Textures

```json
"wood": {"base_color": [1.0, 0.95, 0.9], "roughness": 0.62,
         "base_color_map": "tex/wood.png", "normal_map": "tex/wood-normal.png"}
```

Paths are relative to the project file and must stay inside its folder. PNG and JPEG are accepted, up to 4 MiB each, and the bytes are embedded in the GLB, so the result is still one self-contained file. `base_color_map` becomes `baseColorTexture`, `normal_map` becomes `normalTexture`, and `roughness_map` becomes `metallicRoughnessTexture`, where the roughness is the green channel and metalness the blue one, as glTF defines them.

Only lathes carry UVs today, so a textured material on a box, sphere, cylinder or cone is rejected instead of rendering an untagged texture.

## The example

[`examples/procedural/turned-vessel.json`](../examples/procedural/turned-vessel.json) turns two props: a wood vessel with an open top and a capped foot, and the same revolution in a marked test texture with both ends closed. Its textures come from `examples/procedural/make_textures.py`, which draws them from a fixed seed, so the example needs no modeller and no downloaded asset.

```bash
python3 examples/procedural/make_textures.py
tramavelo scene build examples/procedural/turned-vessel.json --output /tmp/vessel.glb
tramavelo render /tmp/vessel.glb --output vessel.png --size 720x480 --camera front
tramavelo render /tmp/vessel.glb --output vessel-close.png --size 720x480 --camera close
```

Measured in the sandbox: the build reports 3 embedded images, 2 lathe profiles, 3,000 triangles and 611 KB; a 720x480 frame at `--quality max` takes 121.96 ms from the wide camera and 156.37 ms from the close one.

## Limits

- A profile is a single closed revolution: no spiral, no partial sweep, no per-sample radius offset along the axis.
- Caps are flat discs with their own radial UVs. A domed cap is a profile that curves to a radius-0 sample.
- The profile is revolved around Y only. Rotate the node for anything else.

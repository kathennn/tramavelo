# Texture filtering: linear light for base colour

A minified texture has to be averaged, and the average depends on the space it
is taken in. Averaging sRGB bytes darkens: the midpoint of black and white
becomes 128 in bytes, which is about 21% of the light, not 50%. Base colour was
also sampled at level 0 only, so a distant surface kept full-resolution detail
and changed from frame to frame as the camera moved.

Both are fixed for opaque base colour. The rest of the sampling is untouched.

## What changed

- A colour image now carries a second mip chain averaged in linear light: each
  level decodes to linear, averages, and encodes back to sRGB. The existing
  byte-averaged chain stays for every data slot.
- An opaque base colour picks its level from the footprint the normal map
  already used, and blends between two levels. Under magnification, or on any
  material that is not opaque, the old single fetch is still used, so a mask or
  a blend material renders exactly as before.
- `TRAMAVELO_TEXTURE_LEVEL0=1` forces the old behaviour for comparison. It is a
  diagnostic control, not a supported option.

Memory: one extra chain per image a material samples as base colour. The levels
add about a third of the level-0 size, so a 256x256 colour texture costs 256 KB
and its chain about 87 KB. Data-only images pay nothing.

## The example

[`examples/procedural/texture-shimmer.json`](../examples/procedural/texture-shimmer.json)
puts a fine checker on a curved barrel and a flat-colour control of the same
shape beside it, then pans the camera across four frames.

```bash
python3 examples/procedural/make_textures.py
tramavelo scene build examples/procedural/texture-shimmer.json --output /tmp/shimmer.glb
tramavelo render /tmp/shimmer.glb --output /tmp/f0.png --frame 0 --fps 8 \
  --size 480x320 --camera camera
TRAMAVELO_TEXTURE_LEVEL0=1 tramavelo render /tmp/shimmer.glb --output /tmp/l0.png \
  --frame 0 --fps 8 --size 480x320 --camera camera
```

## Measured

Sandbox CPU, 480x320, four frames at 8 fps, `--quality balanced`, mean of the
three adjacent-frame comparisons over the textured prop:

| Sampling | Frame-to-frame change | Mean frame time at `--quality max` |
| --- | --- | --- |
| Level 0 (control) | 19.73 levels | 53.69 ms |
| Footprint levels, linear light | 14.53 levels | 56.23 ms |

The flat control beside it moves by 0.49 levels over the same frames, so almost
all of the change above is texture, not the silhouette moving. Decoding the
scene, including the extra chain, takes 6.2 ms.

At full minification the textured prop's average lands within about 4 levels of
the flat control built from the texture's linear average. A byte-averaged chain
lands several levels darker, which is the defect this issue was opened for.

## Limits

- Only opaque base colour uses the filtered chain. Normal, ORM, emissive, MASK
  and BLEND sampling keep the byte-averaged levels they had.
- Levels are chosen from a 2x2 uv gradient per triangle, so a surface with a
  very large footprint or a strongly anisotropic projection is approximated,
  not filtered exactly.
- Anisotropic filtering is not implemented.

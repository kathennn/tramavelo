# Area-light shadows and Blender lighting comparison

This synthetic scene isolates a close warm fill and its blocker, a glossy floor, and a clay-colored sphere. The geometry, camera and lights are original. The sphere does not use subsurface scattering. The examples are small to make the comparison easy to repeat and inspect. They are not a production speed test or a general Blender accuracy score.

## Shadowless fill

Only the close fill changes its shadow flag. The white key still casts shadows. EEVEE in Blender 4.3.2 uses its per-light `use_shadow` setting. Tramavelo uses the exported boolean `blender_casts_shadow` through the compatibility alias; `casts_shadow` would take precedence. Cycles 4.3.2 was not used as the reference for this toggle.

![EEVEE and Tramavelo with the same fill shadow on and off](shadowless-fill.png)

Tramavelo 0.1.0 rendered both inputs identically. With the flag implemented, mean absolute RGB error against the EEVEE **shadowless** image drops from **7.755 to 4.112** on an 8-bit scale across the image. In the 1,613 pixels where the EEVEE toggle increased the mean of the three channels by at least eight values, the error drops from **65.920 to 11.870**. The remaining discrepancy includes stronger fill and harder shadow edges in Tramavelo. The shadow-casting input is unchanged from 0.1.0. AVX2 and AVX-512 each matched the scalar renderer exactly across all five 192×144 inputs (138,240 pixels per backend); this is a backend correctness gate, not a Blender parity claim. See [numeric results](results.json).

## Roughness, normal maps and warm fill

The Cycles rows start with a common baseline, then separately increase floor roughness from 0.14 to 0.65, enable one tangent-space normal map, or warm the fill without changing its power. Tramavelo shows the same broad contrasts: the floor highlight spreads and dims, the normal map changes local shading, and the fill warms the visible clay and floor. The appearance differs: Tramavelo shows harder shadow transitions, darker unlit clay and a different normal-map pattern and highlight footprint. The base image differs from Cycles by 10.35 values per RGB channel on average. These images have the same geometry, lamps, camera, exposure 0, AgX Medium High Contrast and sRGB output. Cycles used 32 CPU path samples with no denoise; Tramavelo uses 25 camera coverage samples and shadow setting 4. These sample counts are not equivalent.

![Cycles and Tramavelo under one-factor roughness, normal map and tint changes](materials.png)

Tramavelo's glTF base color, metallic/roughness and tangent normal inputs drive its direct-light BRDF. Its ambient term approximates background light. It does **not** trace bounced light, glossy scene reflections, or Blender subsurface or arbitrary shader nodes. Light unit conversion, shadow filtering and LUT interpolation are also approximations. The area-light flag fixes the demonstrated direct-light mismatch without a global shading recalibration.

## Reproduce

Use Blender 4.3.2, a portable Tramavelo release build, Python 3.10+ with Pillow, NumPy and PyOpenColorIO. EEVEE needs a working graphics backend; these two reference images were produced with Mesa software rendering. Run from this directory. Pick fresh directories, on a filesystem that supports hard links for the renderer's no-clobber mode. Set `BLENDER`, `OCIO_CONFIG` (Blender's `4.3/datafiles/colormanagement/config.ocio`), `CANDIDATE` (the patched binary), and `BASELINE` (a portable release build of `1ec0eb4584f216c65342794b6e52fff14c8ed288`, equivalent render code to 0.1.0). The comparison command requires a CPU with AVX2 and AVX-512F/DQ; on other CPUs, the Rust integration test skips unavailable SIMD backends.

```sh
work=$(mktemp -d)
"$BLENDER" -b -t 2 --python-exit-code 2 --python make_scene.py -- --out "$work/cycles" --samples 32
"$BLENDER" -b -t 2 --python-exit-code 2 --python make_scene.py -- --out "$work/eevee" --eevee --cases warm-fill shadowless-fill
python3 ../bake_agx.py "$OCIO_CONFIG" "$work/cycles/baseline.look.json" "$work/agx.lut"
bash render.sh "$CANDIDATE" "$BASELINE" "$work/cycles" "$work/agx.lut" "$work/tramavelo"
python3 compare.py --cycles "$work/cycles" --eevee "$work/eevee" --tramavelo "$work/tramavelo"
```

The normals image is generated in the Blender script; no outside texture is required. Render PNGs can differ across Blender software backends. Do not reuse the Blender differences as a tolerance for Tramavelo's scalar-to-SIMD exact-RGB check.

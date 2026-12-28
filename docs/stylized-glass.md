# Stylized glass with a rim opacity

A flat blend factor makes glass look like tinted film: the same opacity in the middle of a pane as at its edge. Real glass shows more of its thickness where the surface turns away from the eye, which is what makes a bottle, a lens or a soap bubble read as glass.

Tramavelo adds one view-dependent term to the blend alpha:

```
alpha = clamp(base_alpha * face + rim * (1 - |N . V|) ^ falloff, 0, 1)
```

`V` is the direction from the sample to the camera, `N` its shading normal, and the absolute dot product makes the term symmetric, so a `double_sided` shell reads the same from both sides.

## Authoring it in a procedural scene

[`examples/procedural/rim-glass.json`](../examples/procedural/rim-glass.json) is a shell in front of a lit lamp with two camera poses:

```json
"glass": {"base_color": [0.62, 0.78, 0.86], "roughness": 0.08, "opacity": 0.06,
          "rim_opacity": 0.9, "rim_falloff": 2.0, "double_sided": true}
```

```bash
tramavelo scene build examples/procedural/rim-glass.json --output /tmp/rim-glass.glb
tramavelo render /tmp/rim-glass.glb --output rim.png --size 640x360 --camera oblique
```

| Field | Range | Meaning |
| --- | --- | --- |
| `opacity` | 0..1 | Face alpha. Below 1 the material becomes glTF `BLEND`. |
| `double_sided` | bool | Draws both faces, which a shell needs. |
| `rim_opacity` | 0..1 | Alpha added at grazing angles. 0 is plain blending. |
| `rim_falloff` | 0.05..64 | Exponent of the ramp. Larger keeps the rim in a thinner band; 2 is a soft edge, 8 a hard one. |

## The same thing on any GLB

The scene builder writes the standard glTF fields and adds one extension:

```json
"materials": [{
  "pbrMetallicRoughness": {"baseColorFactor": [0.62, 0.78, 0.86, 0.06], "roughnessFactor": 0.08},
  "alphaMode": "BLEND",
  "doubleSided": true,
  "extensions": {"TRAMAVELO_rim_opacity": {"rim": 0.9, "falloff": 2.0}}
}]
```

The extension is listed in `extensionsUsed`. It is not in `extensionsRequired`, so any other glTF renderer loads the file as ordinary blended glass. `face` is optional and multiplies the base alpha for hand-authored files; the scene builder leaves it at 1. Values outside `face`/`rim` 0..1 or `falloff` 0.05..64 are rejected instead of silently clamped.

## What it costs

Measured in the sandbox on the example scene at 640x360, `--quality max` (25 coverage samples, reference backends), one frame each:

| Material | Mean frame |
| --- | --- |
| rim opacity 0.9 | 82.28 ms |
| rim opacity 0.0 | 68.92 ms |

The rim adds a normalize and a `powf` per covered sample, about 19% here, on a frame that is mostly transparent coverage. A scene that is mostly opaque pays far less, because the term only runs for blended fragments.

## Limits

- The term is a fresnel-style approximation of thickness, not a refraction or transmission model. It does not bend what is behind the glass, and it does not refract the rim colour.
- Rim opacity is applied per covered sample, so it inherits the usual blend limits: transparent geometry casts no coloured shadow, and layers are composited back to front.
- It only applies to `BLEND` materials. Masked and opaque materials ignore it.

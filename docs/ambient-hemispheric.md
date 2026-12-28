# Hemispheric ambient (opt-in)

The CPU reference path shades ambient as a single flat colour. That is cheap
and predictable, but under ambient light alone a polished metal and a rough
metal look the same, because there is no view- or roughness-dependent term.

This look replaces the flat ambient term with a two-colour hemisphere:

```json
{
  "area_lights": [],
  "world": {"nodes": [{"type": "BACKGROUND", "inputs": {
    "Color": {"default": [0.02, 0.025, 0.03]},
    "Strength": {"default": 1.0}
  }}]},
  "color_management": {"exposure_ev": 0.0},
  "ambient_hemispheric": {
    "sky": [0.55, 0.62, 0.75],
    "ground": [0.06, 0.05, 0.045],
    "diffuse": 1.0,
    "specular": 1.4
  }
}
```

Pass it with `--reference-settings` (it needs `--lighting`, even an empty
manifest). `sky` and `ground` are radiance colours; the hemisphere is sampled
along the shading normal for the diffuse part and along the reflected view for
the specular part, which fades as `(1 - roughness)^2` and is weighted towards
metals. `diffuse` and `specular` scale the two responses and must be in 0..16.

Leaving `ambient_hemispheric` out keeps the flat term, so every existing
reference image renders unchanged.

## Fixture

`examples/procedural/ambient-hemispheric.json` builds three spheres in a row
with no direct lights: polished metal (roughness 0.08), brushed metal (0.62) and
a matte dielectric (0.85). Build and render it with:

```sh
tramavelo scene build examples/procedural/ambient-hemispheric.json --output /tmp/amb/amb.glb
printf '{"formats":[{"camera":{"name":"camera"},"area_lights_and_proxies":[]}]}' > /tmp/amb/lights.json
tramavelo render /tmp/amb/amb.glb --output /tmp/amb/flat.png --size 640x360 \
  --quality balanced --lighting /tmp/amb/lights.json
tramavelo render /tmp/amb/amb.glb --output /tmp/amb/hemi.png --size 640x360 \
  --quality balanced --lighting /tmp/amb/lights.json \
  --reference-settings examples/ambient-hemispheric.look.json
```

Measured on this machine (sandbox CPU), sampling the middle of each sphere at
640x360, exposure and display transform held fixed:

| Sphere | Flat ambient | Hemispheric |
| --- | --- | --- |
| polished metal, roughness 0.08 | 48, 56, 63 | 88, 92, 100 |
| brushed metal, roughness 0.62 | 48, 56, 63 | 34, 36, 40 |
| matte dielectric, roughness 0.85 | 59, 68, 76 | 114, 121, 132 |

With the flat term the two metals are identical; with the look they separate by
54 levels, and the matte control lifts because its diffuse response faces the
bright sky. The change adds one branch and two hemisphere samples per shaded
point; the 640x360 balanced frame took 61 ms before and 62 ms after, which is
inside run-to-run noise on this machine.

This does not add environment maps, bounce light, background presets or cast
shadows.

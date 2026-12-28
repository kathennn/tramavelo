# Examples gallery

Every example in this repository renders on the CPU with no GPU, no Blender and
no network access. Each row is checked by `motion --check` or `validate` in the
test suite, so a broken example fails the build rather than the reader.

Build once:

```sh
cargo build --release --locked
```

## 2D motion graphics

| Example | Canvas | What it shows | Command |
| --- | --- | --- | --- |
| [`signal.json`](../examples/motion/signal.json) | 360x640, 60 frames | The three-command first video: paths, text and timed word highlights | `tramavelo motion examples/motion/signal.json --frame 32 --output signal.png` |
| [`next-version-demo.json`](../examples/motion/next-version-demo.json) | 1080x1920, 150 frames | Overshoot easings, outlined text, counters, keyframed camera and trim-path draw-on | `tramavelo motion examples/motion/next-version-demo.json --frame 60 --output demo.png` |
| [`particles-demo.json`](../examples/motion/particles-demo.json) | 1080x1920, 60 frames | A deterministic seeded particle burst over a gradient | `tramavelo motion examples/motion/particles-demo.json --frame 30 --output particles.png` |
| [`effects-demo.json`](../examples/motion/effects-demo.json) | 800x600, 20 frames | Layer blur, shadow and glow with blend modes | `tramavelo motion examples/motion/effects-demo.json --frame 10 --output effects.png` |
| [`effect-stack.json`](../examples/motion/effect-stack.json) | 640x360, 48 frames | An ordered effect stack per layer: blur, shadow, glow, outline and motion blur, with keyframed strength and named presets | `tramavelo motion examples/motion/effect-stack.json --frame 24 --output stack.png` |
| [`orbital-anchors.json`](../examples/motion/orbital-anchors.json) | 640x360, 96 frames | A 2D card anchored to a glTF node, with a per-pixel depth test, plus a marker that ignores depth | see below |
| [`metal-wood.json`](../examples/motion/metal-wood.json) | 720x1280, 1226 frames | A long scene: 40 seconds of composed 2D animation | `tramavelo motion examples/motion/metal-wood.json --frame 600 --output long.png` |
| [`built-demo.json`](../examples/motion/built-demo.json) | 1080x1920, 150 frames | The output of the Python builder: `examples/motion/build-demo.py` is 122 lines and produces a 465-line scene, and `examples/motion/build.py` carries the helpers (shapes, fills, strokes, keyframes with easings, groups, text, counters, captions, camera, components) | `python3 examples/motion/build-demo.py /tmp/built.json && tramavelo motion /tmp/built.json --check` |
| [`built-components.json`](../examples/motion/built-components.json) | 800x400, 1 frame | One component defined once and placed twice, the second at 0.6 scale and flipped | `python3 examples/motion/build-components.py /tmp/components.json && tramavelo motion /tmp/components.json --frame 0 --output components.png` |

A full sequence to video, with FFmpeg installed:

```sh
tramavelo motion examples/motion/signal.json --output /tmp/signal-frames
tramavelo video /tmp/signal-frames --fps 30 --size 360x640 --count 60 --output /tmp/signal.mp4
```

## 3D scenes

| Example | What it shows | Command |
| --- | --- | --- |
| [`orbital-relay.glb`](../examples/orbital-relay.glb) | A staged product shot with area lights and a turntable clip | `tramavelo render examples/orbital-relay.glb --output relay.png --frame 0 --size 960x540 --lighting examples/orbital-relay.lights.json --quality balanced` |
| [`prism-steps.glb`](../examples/prism-steps.glb) | A second staged scene for look checks | `tramavelo render examples/prism-steps.glb --output prism.png --frame 0 --size 960x540 --lighting examples/prism-steps.lights.json --quality balanced` |
| [`procedural/beacon-keeper.json`](../examples/procedural/beacon-keeper.json) | Native 3D authoring: boxes, spheres, cylinders and cones with materials and animation | `tramavelo scene build examples/procedural/beacon-keeper.json --output /tmp/beacon.glb` |
| [`procedural/ambient-hemispheric.json`](../examples/procedural/ambient-hemispheric.json) | Polished and brushed metal plus a matte control under the opt-in hemispheric ambient | `tramavelo scene build examples/procedural/ambient-hemispheric.json --output /tmp/amb.glb` |
| [`procedural/texture-shimmer.json`](../examples/procedural/texture-shimmer.json) | A fine checker on a barrel beside a flat-colour control, with a camera pan for measuring minified shimmer | `python3 examples/procedural/make_textures.py && tramavelo scene build examples/procedural/texture-shimmer.json --output /tmp/shimmer.glb` |
| [`procedural/water-vessel.json`](../examples/procedural/water-vessel.json) | Water at three fill levels inside glass vessels, with a close camera for the ripple | `tramavelo scene build examples/procedural/water-vessel.json --output /tmp/water.glb` |
| [`procedural/turned-vessel.json`](../examples/procedural/turned-vessel.json) | A lathe vessel and a capped marked copy, with embedded wood, normal and seam-test textures | `python3 examples/procedural/make_textures.py && tramavelo scene build examples/procedural/turned-vessel.json --output /tmp/vessel.glb` |
| [`procedural/rim-glass.json`](../examples/procedural/rim-glass.json) | Stylized glass with a view-dependent rim opacity, wide and oblique cameras | `tramavelo scene build examples/procedural/rim-glass.json --output /tmp/rim.glb` |

The anchored overlay, end to end:

```sh
tramavelo render examples/orbital-relay.glb --camera Camera --clip Motion \
  --frames 0..=95 --fps 24 --size 640x360 --quality preview \
  --lighting examples/orbital-relay.lights.json \
  --motion-overlay examples/motion/orbital-anchors.json --output /tmp/anchors
```

## 3D finishing

The depth buffer and the post stack turn a render into a finished frame:

```sh
tramavelo render examples/orbital-relay.glb --output /tmp/frame.png --depth-out /tmp/depth.png \
  --frame 0 --size 960x540 --lighting examples/orbital-relay.lights.json --quality balanced
tramavelo post /tmp/frame.png --depth /tmp/depth.png --near 5.32 --far 64.37 \
  --focus 6.5 --aperture 1.5 --max-radius 16 --output /tmp/finished.png
```

See [3d-post.md](3d-post.md) for the measured cost of each stage,
[ambient-hemispheric.md](ambient-hemispheric.md) for the ambient look,
[stylized-glass.md](stylized-glass.md) for the rim opacity and
[lathe-profiles.md](lathe-profiles.md) for the turned props and
[texture-filtering.md](texture-filtering.md) for minified base colour and
[water-surfaces.md](water-surfaces.md) for the ripple.

# 0.5.0 captures

Every image here was rendered by this engine on the reference CPU path, from the
examples in this repository. They are the evidence behind the 0.5.0 notes: each
one is a still from a command you can run yourself, not a mockup.

The scenes live in `examples/`, the documentation for each feature is linked
below, and the numbers quoted next to a picture are sandbox CPU timings at the
size shown, so they describe the machine this was built on rather than a
promise about yours.

## 3D post: depth of field, grade and grain

![Depth of field before](post/dof-before.png)
![Depth of field after](post/dof-after.png)

`tramavelo render examples/orbital-relay.glb --depth-out` writes the depth
buffer, and `tramavelo post` applies the finish. The pair above is the same
frame at 960x540: the first is the render, the second has depth of field with
the focus on the relay body, a colour grade and grain. The zoomed crop shows the
falloff on the panel edges, which is where a fake blur usually gives itself away.

![Depth of field, zoomed crop](post/dof-zoom.png)
![Grade, zoomed crop](post/grade-zoom.png)

Measured: depth of field costs 21.3 ms at 1080x1920, the full post stack
65.6 ms. See [3d-post.md](../../3d-post.md).

## Shadow maps

![Blotches at 384](shadows/shadow-map-384.png)
![Clean at 1024](shadows/shadow-map-1024.png)

Curved surfaces carried blotches from the shadow map's depth quantisation. The
second frame is the same geometry with a 1024 map and a smooth-normal bias: the
banding on the sphere is gone. Cost: +15 ms at this size.

![Before the bias fix](shadows/shadows-before.png)
![After the bias fix](shadows/shadows-after.png)
![Shadow detail, zoomed](shadows/shadows-zoom.png)

## Hemispheric ambient

![Polished, brushed and matte under hemispheric ambient](ambient/hemispheric-ambient.png)

Flat ambient makes a polished metal and a brushed one look identical. The
opt-in hemispheric look gives each a sky and ground radiance with a
roughness-dependent specular response; the matte control on the right shows the
diffuse term is unchanged. See [ambient-hemispheric.md](../../ambient-hemispheric.md).

## Motion 2D

![The 0.5.0 motion frame](motion/next-version-frame.png)
![Particles and instancing](motion/particles-frame.png)
![Text and shape effects](motion/effects-frame.png)

Stills from `examples/motion/next-version-demo.json`,
`particles-demo.json` and `effects-demo.json`.

![Story beats template](motion/template-story-beats.png)
![Story beats template, corrected](motion/template-story-beats-fixed.png)

The second frame is the template after the caption placement fix: the line no
longer collides with the lower third.

## Motion over 3D

![Motion overlay, frame 0](overlay/overlay-frame.png)
![Motion overlay, frame 47](overlay/overlay-frame-47.png)

`render --motion-overlay SCENE.json` composites a 2D motion scene over each
rendered glTF frame. Both stills come from the same render pass, which is why
the type tracks the camera move.

## Ported from the delivery projects

![Ordered effect stacks](delivery/ordered-effects.png)
![Anchored layers](delivery/anchors-compare.png)
![Anchored layers, ours](delivery/anchors-ours.png)
![Demo frame 30](delivery/demo-frame-30.png)
![Demo title glow](delivery/demo-title-glow.png)

Ordered per-layer effect stacks, 2D anchors attached to glTF nodes, and the demo
frames used to check the port against the reference renders frame by frame.

## Stylized glass

![Glass without the rim term](glass/glass-without-rim.png)
![Glass with the rim term](glass/glass-rim.png)

`examples/procedural/rim-glass.json`, camera `front`, 640x360 at
`--quality max`. Without the rim term the shell is a flat tint; with it the
silhouette thickens while the lamp still reads through the middle.

![Rim, zoomed](glass/glass-rim-zoom.png)
![Oblique pose](glass/glass-rim-oblique.png)
![Oblique pose, zoomed](glass/glass-rim-oblique-zoom.png)

The oblique camera moves the rim with the eye, which is what makes it read as
thickness rather than a painted edge. Cost: 82.28 ms against 68.92 ms at this
size. See [stylized-glass.md](../../stylized-glass.md).

## Lathe profiles

![Turned vessel and marked copy](lathe/turned-vessel.png)
![Turned vessel, close](lathe/turned-vessel-close.png)

`examples/procedural/turned-vessel.json` at 720x480, `--quality max`, cameras
`front` and `close`. The right-hand prop uses the marked test texture: the red
line on the `u=0` seam draws once, as a thin column, which is the visible proof
that the seam is duplicated instead of smeared. The close-up shows the wood
grain and the hard edge where the profile creases. Measured: 121.96 ms and
156.37 ms, and the GLB is 611 KB with three embedded images. See
[lathe-profiles.md](../../lathe-profiles.md).

## Water

![Water at three fill levels](water/water-wide.png)
![The ripple in close-up](water/water-close.png)

`examples/procedural/water-vessel.json` at 640x400, `--quality max`. One vessel
profile at three fills: the waterline follows the fill and the surface stops at
the wall. The close-up shows the concentric rings and the highlights travelling
across them while the camera is still. Measured: 471.90 ms from the wide camera
and 955.70 ms from the close one. See [water-surfaces.md](../../water-surfaces.md).

## The 0.5.0 sailboat and the builder

![The sailboat hourglass](hourglass/sailboat-sloop.png)
![One component placed twice](motion/builder-components.png)

The hourglass is `examples/procedural/sailboat-hourglass.json`, built and
rendered with

```sh
tramavelo scene build examples/procedural/sailboat-hourglass.json --output hourglass.glb
tramavelo render hourglass.glb --output opening.png --frame 0 --camera opening --quality max --exposure 1.8
```

It is a glass vessel with a lathe profile, a water primitive, and a boat whose
hull and sails are extruded outlines, so the sails are flat triangles rather
than cones. The second image is `examples/motion/build-components.py`: the same
component placed at full size with its block on the leading edge, and again at
0.6 scale and flipped, with the block on the trailing edge. The builder writes
the scene, `motion --check` validates it, and a test in `tests/cli.rs` renders
it and asserts the two blocks land on opposite edges.

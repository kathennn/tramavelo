# 3D post-processing: the look target and what it costs

The reference is a 41-second vertical reel (@marcoandinoai, 540x960): stylized
3D diorama shots with matte plastic materials, soft shadows, a blurred
background, a warm highlight bloom, fine grain and a lifted-black grade, with
bold outlined typography and a yellow accent word.

Tramavelo already does the typography (outlines, shadows, active word, counters,
camera moves, particles). What separates its 3D output from that reel is the
image finish, not more 2D features. This page records the plan and the measured
cost of the pieces on the sandbox CPU.

## What is missing

| Effect | Today | Why it matters |
| --- | --- | --- |
| Depth of field | none | Every reel shot separates foreground and background by blur; without it a CPU render reads as flat. |
| Bloom | none | Highlight roll-off and glow around bright props. |
| Grain and vignette | vignette can be faked with a 2D multiply layer | Kills the "clean CG" look. |
| Soft shadows and AO | hard shadow maps | Matte toy materials need soft contact shadows. |
| Grade | exposure and a display LUT exist | Needs a per-scene look, not a global constant. |

## Measured cost of a blur on this CPU

Sandbox: Xeon, 2 vCPU, ~2 GB RAM, no GPU. Scene: one 1080x1920 group, five
frames, PNG output included.

| Work | ms/frame |
| --- | --- |
| No effect | 12 |
| Full-frame box blur, radius 8 | 105 |
| Full-frame box blur, radius 24 | 107 |

Two conclusions:

1. The sliding-sum blur is linear in the radius, so a large radius is free. That
   matters because a defocus blur wants a large radius.
2. Full-resolution blurring still costs about 100 ms per frame. Depth of field
   must run at half or quarter resolution: at quarter resolution there are 16x
   fewer pixels, which puts the blur around 7 ms/frame and keeps a 10-minute
   video inside a sane render time.

## Plan

1. **Depth buffer as an output of the raster pass.** The renderer already builds
   depth for shadow maps; the frame pass needs to keep per-pixel depth (or
   linear view depth) alongside the colour buffer.
2. **Circle of confusion per pixel** from depth and a `focus` / `aperture` pair
   in the scene's post settings.
3. **Half or quarter-resolution gather** with the running-sum blur, then a
   bilinear upsample and a composite weighted by the per-pixel CoC. This is the
   standard cheap approximation and is deterministic.
4. **Bloom**: threshold the bright pixels, downsample twice, blur, add back.
5. **Grain and vignette**: a seeded noise pass and a radial falloff, both
   deterministic per frame so repeated renders match.
6. **Grade**: keep the existing exposure and LUT, and let the scene name a look.

Every step must be opt-in, reported in the render manifest, and cost-labelled in
`--check`, the same way the 2D effects are.

## Measured, on the sandbox CPU

Two cores, no GPU, `orbital-relay.glb` at 960x540 with nine coverage samples.

| Stage | Cost |
| --- | --- |
| Frame with a depth buffer | 249.2 ms (250.9 ms without) |
| Depth of field, 1080x1920 | 21.3 ms |
| Full stack, 1080x1920 | 65.6 ms |
| Full stack, 960x540 | 20.3 ms (dof 9.1, bloom 5.0, grade 3.1, grain 3.1) |
| Shadow map 384 to 1024 | +15 ms on the same frame |

`render --depth-out MAP.png` writes the linear depth of every pixel as a grey
image: black is the nearest surface, white the farthest or the background. The
JSON row reports `depth_near` and `depth_far`, which are the numbers `post`
needs.

![Depth map of orbital relay](media/post-3d/depth-map.png)

`post IN.png --output OUT.png --depth MAP.png --near 5.32 --far 64.37
--focus 6.5 --aperture 1.5 --max-radius 16` defocuses by that map and then adds
bloom, a grade and grain.

![Frame after the post stack](media/post-3d/post-frame.png)

Two defects found by zooming into the frames, both fixed:

- The shadow map was 384 pixels square while `Shadow::vis` taps span up to six
  texels, which left blotches a dozen pixels wide on the sphere. The map is now
  1024, and the bias follows the smooth shading normal instead of the face
  normal.
- The defocus averaged every pixel, so the bright rings bled into the
  background and left a grey halo. The blur now only gathers pixels that are out
  of focus, and divides by their coverage.

![Sphere before and after the shadow fix](media/post-3d/shadow-blotches-before-after.png)

![Ring halo before and after the weighted gather](media/post-3d/dof-halo-before-after.png)

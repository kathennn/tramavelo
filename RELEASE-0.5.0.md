# Release 0.5.0 work plan

Internal checklist for the 0.5.0 release. Not published documentation.

## Scope

Everything in `next-version-motion` (motion 2D features, 3D post, motion overlay,
ordered effect stacks) plus the open issues #71-#80, then merge to `main`, tag
`v0.5.0` and a GitHub release. crates.io is prepared but not published: the engine
depends on `tramavelo-ease`, so the publish order is tramavelo-ease first.

## Motion issues

- [x] #83 text and caption outline and shadow
- [x] #84 overshoot easings and per-property keyframe tracks
- [x] #85 trim-path and animated dash offset (path morph still missing)
- [ ] #85b path morph: keyframed `ops` with interpolation
- [x] #86 deterministic particles and instancing
- [x] #87 path following and keyframed 2D camera
- [x] #88 animated counters with locale formatting
- [x] #89 Python authoring builder
- [x] #90 shadow, glow, blur, outline, motion blur, blend modes, effect presets
- [ ] #90b clip by arbitrary path with optional feather
- [ ] #90c SVG import for static artwork
- [ ] #82 recreate three reference scenes natively (acceptance for the above)

## Delivery 3: 2D anchors on glTF nodes

- [x] layer `anchor` (node name + local position), projected through the camera
- [x] per-pixel depth test against our own depth buffer, `depth_test: false` to opt out
- [x] port `examples/motion/orbital-anchors.json` and reproduce the demo
- [ ] document the limit: opaque and alpha-mask geometry only, BLEND not yet

## 3D and tooling issues

- [ ] #71 matched portrait 3D quality fixture for the sailboat hourglass
- [x] #72 lathed and profile meshes with UVs in native 3D scenes (78ac8ce)
- [x] #73 view-dependent rim opacity for stylized glass (7e5d8e8)
- [ ] #74 deterministic animated water surfaces
- [x] #75 report missing tangents and ignored texture transforms in GLB validation
- [x] #76 FFmpeg MP4 export with explicit SDR conversion and tags
- [x] #77 reduce opaque base-color shimmer with linear-light mipmaps (503e547 + the fixture, measurements and docs in this commit)
  - plan: `Texels` gains a second chain `color_mips` built by averaging in linear light (srgb decode, average, re-encode) only for images used in a colour slot; `tex_level` picks the chain from its `color` flag, so normal, ORM, emissive, MASK and BLEND sampling keep the byte chain.
  - base colour then uses the existing footprint trilinear sampler (`render.rs` ~1256) instead of `tex(...)` level 0, opaque only.
  - fixture: a high-frequency texture plus a flat-colour control, moving camera; measure adjacent-frame difference (shimmer), near-camera detail, render time and extra memory (one extra chain per colour image).
  - keep a level-0 control flag for comparison and document the change to existing minified images.
  - done so far (uncommitted at first pass, then committed as "render: filter minified base colour in linear light"): the colour chain, `uv_footprint`, `base_tex` and the opaque-only switch in `material_channels`; the turned-vessel frame renders correctly with a visibly smoother far side. Still to do: the shimmer fixture, the temporal/near-detail/cost measurements, the level-0 control and the docs entry, then close the issue.
- [x] #78 opt-in hemispheric ambient look
- [x] #79 expose CPU quality settings and effective render options in sequences
- [x] #80 CPU-first examples gallery and first-video workflow test

## Release chores

- [x] version 0.5.0 in Cargo.toml, Cargo.lock, desktop CMake, README, workflows
- [~] CHANGELOG entry for v0.5.0 written; release notes page pending
- [ ] README: badges, features, install, what the engine can produce
- [ ] docs: motion effects, post 3D, overlay, images with licences
- [ ] demo videos rendered by this engine, with fonts and their OFL licence
- [ ] `cargo package` check for both crates (temporary patch override, not committed)
- [ ] document the two-step publish order with exact commands
- [ ] merge to main, tag v0.5.0, GitHub release
- [ ] close the issues that are actually done, each with its commit

## Where the next run starts

1. Finish #71-#74, #77, #80, each with its fixture and measurement.
2. Close the motion gaps: path morph (#85), path clip and SVG import (#90),
   and the three reference scenes (#82).
3. Then the release: release notes page, README images and demo videos with
   their font licences, `cargo package` check with a temporary patch override,
   documented two-step publish order, merge to `main`, tag and GitHub release
   `v0.5.0`, and one closing comment per issue naming its commit.

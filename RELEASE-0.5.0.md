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
- [x] #85b path morph: keyframed `ops` with interpolation (9c3645a)
- [x] #86 deterministic particles and instancing
- [x] #87 path following and keyframed 2D camera
- [x] #88 animated counters with locale formatting
- [x] #89 Python authoring builder
- [x] #90 shadow, glow, blur, outline, motion blur, blend modes, effect presets
- [x] #90b clip by arbitrary path with optional feather (e7e7713, `a_group_clips_to_a_shape_and_feathers_its_edge`, `examples/motion/magnifier-clip.json`)
- [x] #90c SVG import for static artwork (a4679ce, `svg_artwork_imports_into_native_paths`, `examples/motion/svg-import.json`; the importer now honours `viewBox` and `transform=` after c9779f1)
- [x] #90 effects report their cost class in `--check` (55d2873); flash and vignette by blend wash (c0355ca, `examples/motion/flash-vignette.json`)
- [x] #82 recreate three reference scenes natively (5373f6f, a1c8a6a, eb5d3e5 wave impact; 85be992, b30fa31 map route with Natural Earth coastlines; 2cb4433, 44afd22 sunset close with Poppins)

## Delivery 3: 2D anchors on glTF nodes

- [x] layer `anchor` (node name + local position), projected through the camera
- [x] per-pixel depth test against our own depth buffer, `depth_test: false` to opt out
- [x] port `examples/motion/orbital-anchors.json` and reproduce the demo
- [ ] document the limit: opaque and alpha-mask geometry only, BLEND not yet

## 3D and tooling issues

- [x] #71 matched portrait 3D quality fixture for the sailboat hourglass (fixture 413fc76, beats and test 1c7644d)
  - `examples/procedural/sailboat-hourglass.json`: 27 nodes, 13 meshes, 528,720 bytes, one clip `Turn` of 9.5 s at 24 fps in four beats (opening 0-2 s, close-up 2-4.5 s, 180-degree turn 4.5-7.5 s, return 7.5-9.5 s). The turntable carries the rotation, the three water bodies switch inside a thousandth of a second at the cuts, and the boat steps to each level with them.
  - checkpoints at frames 24, 78, 144 and 216, rendered at 720x1280 with `--quality max`; the command sequence and the clip assembly are in docs/sailboat-hourglass.md.
  - v0.4.0 CPU baseline against a matched primitive-only control, which v0.4.0 can build: 260.64 / 465.30 / 257.57 / 264.84 ms against 272.97 / 474.12 / 275.31 / 270.64 ms on 0.5.0, so the renderer costs 1.9 % to 6.9 % and the fixture itself costs 2.8 to 11.2 s per frame.
  - test `sailboat_hourglass_holds_its_beats`: the same frame renders identically, the waterline is lower in the opening than in the turn, the boat turns between the middle and the end, and the close-up shows the hull.
  - polish before the release (owner's note, 7:39 PM; after the 2D gaps): it reads dim and flat. Brighter lighting, a glass that is not milky over the bulbs, a proper hull instead of a scaled box, and a mast that meets the boat with sails that read as sails.
  - done: `examples/procedural/sailboat-hourglass.json` builds (22 nodes, 10 meshes, 5,492 triangles, 279,756 bytes, 2 cameras, 5 lights, one clip) and renders a 720x1280 portrait opening frame that reads as a sailboat hourglass: lathe glass, wooden base and cap, brass rings, water in the lower bulb, boat on the waterline. Two beats are authored as cameras (`opening`, `close`); the 180-degree turn is a `turntable` rotation track in the `Turn` clip, which is why the water ripple keys into the same clip (the renderer refuses a scene with two clips and no `--clip`).
  - open: the water level does not rise yet. `fill` is a build-time field, so a rising level needs either a stack of vessel-radius discs whose Y scale grows in sequence (exact radius, small slope error per disc) or a keyed `fill` that rebuilds geometry; decide and implement. Then the checkpoints (opening, close, high water, mid-turn, return), the v0.4.0 baseline, the render sequence plus MP4, the deterministic checks and the review checklist, and `docs/sailboat-hourglass.md`.
  - open: the glass reads milky grey rather than clear; tune opacity and rim before calling the look done.
- [x] #72 lathed and profile meshes with UVs in native 3D scenes (78ac8ce)
- [x] #73 view-dependent rim opacity for stylized glass (7e5d8e8)
- [x] #74 deterministic animated water surfaces (surface winding b4e0045, liquid inset and accepted look 506d595; docs and captures regenerated; issue close pending the owner seeing the frames)
  - current state: one connected height field for the surface (no gaps) plus a lathed volume down to the waterline, so the water is a filled body. The surface mesh now winds both triangles of every quad the same way round (b4e0045); before that half of them shaded as back faces, which is what read as a checkerboard, and the duplicated centre row left a dot on the axis. The ripple is a long swell plus a shorter chop.
  - closed since: the white stripes were the liquid wall and the vessel sharing the same pixels (0.3% inset, 506d595); the close camera now frames the whole vessel; the doc images are re-rendered from the current build.
  - fixed: the fragments were ripple crests breaking the waterline silhouette with the wide camera only 8 degrees above the surface; the wide camera now sits at y=1.15 looking at the surface, the ripple dies out at 55% of the radius and the fixture amplitude is 0.028 with 26 rings. Both edges are clean at 8x zoom.
  - open before closing (owner's note, 7:05 PM): the high-fill vessel shows jagged dark fragments above the waterline and the close-up shows ragged bits at the surface edge. Tried and ruled out in dfeef48: closing the volume top with a cap, flattening the ripple to 78% of the radius, a shallow meniscus, hiding the glass entirely (fragments persist) and single-sided water (fragments persist). The fragments are therefore front-facing water geometry at the rim. Next: build the volume and the surface with one shared rim ring (same vertices, no cap) so nothing can sit above the waterline, or dump the built mesh and look for water vertices with y > 0.
  - earlier design (superseded): a `"shape": "water"` primitive that expands into concentric lathe rings, one node per ring. The rings left visible gaps between them. Its `profile` is the vessel profile; the builder interpolates the radius at `fill`, so the outermost ring stops at the wall and cannot protrude. Each ring is a shallow cone band (two profile samples) with the sign alternating outward, so ring motion tilts the normals and the specular highlight travels.
  - rings are animated by generated translation keys on Y: `y = amplitude * sin(TAU * (t / period + k * phase + seed))`, keyed at a fixed rate; the keys are merged into the animation named by `"animation"`. Everything is a pure function of time, so re-renders are byte-identical, and a period that divides the clip gives a clean loop.
  - `"amplitude": 0` (or omitting the animation) disables the effect without touching the rest of the shading.
  - fixture: the vessel profile at low, middle and high fill, a close-up camera that moves, and a still camera for the surface-only check. Verify no protrusion (the waterline stays inside the wall), the waterline follows the fill, the pattern moves with a still camera, and two renders of the same frames are identical.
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
- [x] demo videos: the owner switched video production off (Telegram 287073146), so 0.5.0 publishes no videos of our own making
- [x] fonts carry their licences: Noto Sans Display Bold (`examples/motion/OFL.txt`) and Poppins Bold (`examples/motion/Poppins-OFL.txt`), both SIL OFL 1.1
- [x] `cargo package` check: `tramavelo-ease` packages clean (9 files, 29.2 KiB); the engine cannot resolve `tramavelo-ease 0.1.0` from the registry until the first publish, which is the reason for the order below. Its package contents are checked with `cargo package --list`: 275 files, 10.2 MiB uncompressed, about 4.6 MiB compressed. `docs/` and `examples/motion/data/` were removed from `include` because they pushed the crate past the registry size limit.
- [x] two-step publish order documented with exact commands (`docs/release-v0.5.0.md#crates`)
- [x] release notes page `docs/release-v0.5.0.md`
- [ ] merge to main, tag v0.5.0, GitHub release
- [ ] close the issues that are actually done, each with its commit

## Where the next run starts

1. Finish #71-#74, #77, #80, each with its fixture and measurement. #71, #73, #74, #77 and #80 are done; #71 gets its polish pass after the 2D gaps.
2. Close the motion gaps: path morph (#85), path clip and SVG import (#90),
   and the three reference scenes (#82).
3. Then the release: release notes page, README images and demo videos with
   their font licences, `cargo package` check with a temporary patch override,
   documented two-step publish order, merge to `main`, tag and GitHub release
   `v0.5.0`, and one closing comment per issue naming its commit.

## Issue state, verified against the tree on 28 December, 22:16 CET

Each row was checked against code, an example and a test in this branch, not
against the plan below.

| Issue | State | Evidence |
| --- | --- | --- |
| #71 sailboat hourglass fixture | done, look still improving | `examples/procedural/sailboat-hourglass.json`, `docs/sailboat-hourglass.md`, `sailboat_hourglass_holds_its_beats` |
| #72 lathe with UVs | done | `78ac8ce`, `lathe-profiles.md` |
| #73 rim opacity | done | `7e5d8e8`, `tests/golden` |
| #74 animated water | done | water primitive, `b4e0045`, fixture test |
| #75 validate tangents and texture transforms | done | `9f6600c` |
| #76 FFmpeg SDR tags | done | `e0c6e72` |
| #77 linear-light mipmaps | done | `503e547`, `4689b0a` |
| #78 hemispheric ambient | done | `aa2db2d`, `3484fa0` |
| #79 sequence quality settings | done | `489dbd8` |
| #80 examples gallery and first-video workflow | done | `390f04b`, `ff79fcc` |
| #81 Endurance real creation times | measured | `docs/benchmarks/long-video-creation/README.md`: 13.8 ms per frame at 720x1280 on two cores, 4 min 44 s to render 11:26 and 5 min 34 s for 13:26, against the 2 h 0 min 10 s end-to-end record quoted in the issue |
| #82 three story scenes | done | `story-wave-impact.json`, `story-map-route.json`, `story-sunset.json` |
| #83 text outline and shadow | done | `caption_outline_draws_behind_the_fill_on_a_bright_background` |
| #84 overshoot easings | done | `back_ease_overshoots_and_then_lands_on_the_target` |
| #85 path morph, trim, dash offset | done | `path_morph_interpolates_between_its_keys`, `trimmed_dashed_path_draws_only_its_fraction_and_marches` |
| #86 particles and instancing | done | `particle_burst_moves_and_expires`, `scatter_instances_are_deterministic_and_counted` |
| #87 path following and 2D camera | done | `camera_moves_world_layers_and_leaves_hud_layers_fixed`, map-route duck |
| #88 counters with locale grouping | done | `Counter`/`Grouping` in `src/motion/format.rs`, `counter_is_reported_and_its_value_holds_after_the_end` |
| #89 Python authoring builder | done | `examples/motion/build.py` (255 lines) with `flip` on layers, `build-demo.py` (122 lines) emitting a 465-line scene, `build-components.py` placing one component at 0.6 scale and flipped, and `a_component_instanced_at_another_scale_and_flipped_renders_mirrored` |
| #90 motion effects, blend, clip, SVG | done | effects + `flash-vignette.json`, `magnifier-clip.json`, `svg-import.json` |

Open work before the merge: nothing from the issue list. #89's line-count criterion holds against the pretty-printed scene (122 authored lines for 465), not against the compact 154-line hand-written JSON, and the page records that.

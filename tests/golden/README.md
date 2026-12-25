# Deterministic render goldens

Ten renders of original 80×80 scenes check depth, shading and animation against eight checked-in reference PNGs. Nothing needs Blender, a GPU, private assets, or Python when running the tests. The PNGs come from the pre-optimization scalar renderer, not the candidate. `manifest.json` records its source commit, commands, pose times, sampling and output color settings. Comparisons use decoded 8-bit RGB with no tolerances; compression and metadata are not considered.

- `depth-clipping`: colored near/far crossings and a middle occluder. Three landmarks also assert that each surface remains visible on the intended side of the edge.
- `shadow`: same blocker and receiver with shadows globally disabled, with shadows enabled, and with the single area light's `casts_shadow` disabled while global shadows remain on. It checks a lit receiver pixel, an occluded pixel and the equivalent shadowless output.
- `normals-uv`: asymmetric texels and tangent-space normals over repeat/nearest and mirror/clamp/linear samplers.
- `alpha-mask`: green cutout over purple opaque backing. The `alpha-blend-checker` variant exercises fractional texture alpha.
- `skinning`: blended joints at 0, 0.5 and 1 second, with a second independent render at 0.5 s to check repeatability.

Separate equation-based checks render `blend-layers` and `blend-intersecting`. They cover opaque depth, factor × vertex × texture alpha, camera and layer motion, crossing surfaces, shared edges and single- versus double-sided back faces. The expected landmark bytes are computed from known linear emissions and alpha, then converted to sRGB. On supported CPUs the test also requires exact decoded RGB against scalar for AVX2 and AVX-512.

## Check

```sh
cargo test --locked                 # scalar and general tests
bash tests/golden/run-linux-ci.sh    # Linux: explicitly skips unsupported SIMD
```

With a CPU and OS supporting both AVX2 and AVX-512F/DQ, run the whole image matrix without the Linux wrapper:

```sh
cargo test --locked --test golden -- --include-ignored --nocapture
```

You can select just one SIMD backend on a host that supports it using, for example, `cargo test --locked --test golden avx2_matches_golden -- --ignored --exact --nocapture`. Unsupported SIMD tests are ignored in ordinary Cargo runs and shown as `SKIP` in CI. Effective paths are printed and checked on the area-shadow, normal-map and cutout cases. The SIMD paths can still share scalar work for individual operations.

On pixel mismatch the runner prints fixture, pose time, backend, changed-pixel count, maximum channel delta, and artifact directory. That case's directory has `expected.png`, `actual.png`, and a high-contrast `diff.png`. Black means exact equality; bright magenta marks changed pixels. Cases whose renderer failed before generating an image preserve the expected image and stderr instead. To keep failures in a specific local directory, set `TRAMAVELO_GOLDEN_ARTIFACTS`; otherwise look in your system temp directory. CI uploads failure artifacts. A test intentionally changes one RGB channel by one value and verifies that it fails comparison and creates the three diagnostic PNGs.

## Regenerate intentionally

Build the revision pinned in `manifest.json` with portable flags in a separate checkout. From the repository root:

```sh
python3 tests/golden/make_scenes.py
python3 tests/golden/regenerate.py \
  --reference-bin /path/to/pinned/tramavelo \
  --reference-revision 1ec0eb4584f216c65342794b6e52fff14c8ed288 \
  --write-expected
```

The script stages every reference render before replacing the checked-in files. The two repeated/equivalent cases reuse an existing PNG. Review changes to both GLBs and PNGs; never regenerate to make an unexplained regression pass. CI does not update goldens. No cross-platform exception has been granted. If a verified platform rounding exception is ever needed, document the fixture, platform, maximum delta and pixel-count bound; do not apply it to the exact performance gate.

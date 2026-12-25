# Texture sampling reuse

This change shares a texture footprint when base color and metallic/roughness sample at the same UV, level zero, dimensions, wrapping, filtering and bit-identical UV transform. Each image still decodes its own texels in the proper color space. The base/emissive value is shared only if both use the same image, the same sampler and the same sRGB sample. AO/ORM reuse retains its existing stricter same-image test. Texture layout and the order of interpolation do not change. For magnified normal maps the fast path skips `log2` only when the existing LOD equation would clamp to exactly zero; the scalar normal-map path still uses the original formula.

Existing AVX2 and AVX-512 material, BRDF and shadow batches from the performance PR remain in use. Check `profile_backend` when interpreting timings: on these three workloads visibility runs in AVX2 and shading uses the requested SIMD packet width. With glTF punctual lights, packet shading is ineligible and uses the scalar shading path; compare decoded RGB rather than assuming a backend name guarantees a particular path.

## Exact RGB and timing

Portable Rust 1.101.0 release builds, one exposed Intel Xeon core (two hardware threads), 540×960, 25 coverage samples, shadows 4, two workers and one frame in flight. Baseline is the render code on main at `000e09e`. Pinned poses come from `samples.json`; Motion Stage uses six per batch and the higher-overdraw Lattice and extended materials use three. The AVX-512 runs alternate baseline and candidate. These short local batches do not replace the 48-frame gate in [the earlier validation](../v020-motion-stage/VALIDATION.md).

| Workload | AVX-512, wall seconds/PNG, baseline → candidate | Individual p95, baseline → candidate | Peak RSS, baseline → candidate |
| --- | ---: | ---: | ---: |
| Motion Stage Textured | 0.869 → 0.840 (−3.3%) | 0.886–0.904 → 0.857–0.884 s | 149 → 151 MiB |
| Lattice Array | 1.430 → 1.394 (−2.5%) | 1.402–1.454 → 1.386–1.413 s | 241 → 226 MiB |
| Extended alpha, emissive and UV transforms | 1.721 → 1.726 (within run variation) | 1.732–1.805 → 1.710–1.818 s | 414 → 392 MiB |

All measured PNGs matched the baseline scalar renderer exactly. Single-batch AVX2 spot checks also matched, with Motion Stage 1.016 → 0.968 s/PNG and Lattice 1.686 → 1.660. The extended material fixture measured 1.891 → 1.842 on AVX2; that is one pair, not a throughput claim. Running the scalar and available SIMD goldens, sampler tests, and shadow/alias checks passes in Rust 1.89. See [raw measurements, p95, peak RSS and effective paths](results.json).

## What the prior shading path spends time on

One factor at a time on the baseline with AVX-512, three Motion Stage poses: full 1,268 worker-ms/frame for surface and display work; removing normals 911, removing base color 1,143, removing metallic/roughness 1,237, removing AO 1,256, globally disabling area shadows 907, ambient-only without shadows or direct BRDF 735. The last two runs help separate shadow work from direct-light evaluation. These are **ablation timings**, not exclusive instruction-level costs: removing a map or lighting changes the image and may change visible lighting branches, and ORM/AO share some work. Worker times sum two workers and are not wall time. None of the ablations is used as an optimization or a substitute for the exact RGB gate.

## Reproduce

Generate the three input fixtures using the [Motion Stage instructions](../v020-motion-stage/README.md). With portable release binaries, Python 3.10+ and Pillow, run in a fresh local output path on Linux:

```sh
python3 run.py --baseline "$BASELINE" --candidate "$CANDIDATE" \
  --fixtures ../v020-motion-stage --out /tmp/texture-locality-gate --mode gate
```

Use `--mode avx2 --repeats 1` for the shorter AVX2 spot check, `--mode extended` for three additional extended-material pairs, or `--mode profile` for the baseline ablations. Use separate output paths. The profiling mode writes its temporary GLB variants into the fixture directory; make a separate copy of the inputs if you want to keep the repository clean.

# Runtime SIMD: native ARM64 and x86-64

[Native GitHub Actions run](https://github.com/kathennn/tramavelo/actions/runs/51704876327) · [ARM64 raw data, flags and PNG hashes](native-arm64.json) · [x86-64 raw data, flags and PNG hashes](native-x86-64.json)

Portable Rust 1.89.0 release, no `target-cpu=native`. Each runner used the same original Orbital Relay GLB and lighting manifest, camera, frames 47 to 49 at 24 fps, 768×432, 25 coverage samples (`max`), shadow setting 2, exposure 1, the built-in display transform, two workers and one frame in flight. Each backend ran one unmeasured pass and five measured passes in rotating order. The table is median elapsed render work per PNG, including pose, rendering and PNG output but excluding asset load and process start. Compare backends within a machine, not absolute timings across machines.

| Native runner and selected backend | Opaque visibility | Opaque shading | Median ms / PNG |
| --- | --- | --- | ---: |
| ARM64 (Arm implementer `0x41`, part `0xd49`, `asimd`), scalar | scalar | scalar | 349.29 |
| Same ARM64 runner, explicit NEON | NEON | scalar | 321.05 |
| Same ARM64 runner, `auto` → NEON | NEON | scalar | 321.08 |
| x86-64 (AMD EPYC 9V45, AVX2/AVX-512F/DQ), scalar | scalar | scalar | 247.64 |
| Same x86-64 runner, explicit AVX2 | AVX2 | AVX2 tile | 100.91 |
| Same x86-64 runner, explicit AVX-512 | AVX2 | AVX-512 tile | 81.71 |
| Same x86-64 runner, `auto` → AVX-512 | AVX2 | AVX-512 tile | 79.93 |

This run's explicit NEON path took 8.1% less time per PNG than ARM64 scalar; it accelerates visibility only. The PNG files were byte-identical across backends on each runner (995,328 decoded pixels per comparison). Both architectures also passed the [exact RGB fixture suite](../../../tests/golden/README.md) with their native paths. No benchmark was run for NEON shading, shadow maps or transparency because those stay on scalar paths. These timings cover one scene, not a claim about speed on every ARM CPU or GLB. The reported [Manus preview render](../../sandbox-timings.md#manus-ai-kinetic-sculpture) uses different settings and does not establish NEON performance.

## Reproduce

```sh
cargo +1.89.0 build --release --locked
python3 docs/benchmarks/portable-simd/run.py target/release/tramavelo portable-simd.json
```

To require a NEON comparison on Linux ARM64, append `--require neon`. The script records CPU identifiers and features, confirms actual dispatch, and refuses to report timings if encoded PNGs differ from scalar. It never treats emulation as native performance.

For an additional dispatch check on x86-64, we ran the portable binary under QEMU 6.2 with the `Nehalem` CPU model (no AVX2 or AVX-512). At 25 samples, `auto` selected `reference` and produced the same PNG as explicit scalar; explicit `avx2`, `avx512` and `neon` returned the unavailable-backend diagnostic. This is a functional fallback check only. The native ARM test separately rejects an explicit x86 backend.

# Render quality preset comparison

![Preview, balanced and max across geometry, textured and animated scenes](quality-presets.png)

Portable Rust 1.89.0 release build, scalar `reference`, two workers on an x86-64 Intel Xeon environment exposing two logical CPUs, one frame in flight. Each case used the same GLB, camera, frame times, lighting, shadow setting 2, exposure 1 and display transform across the presets. We ran each combination five times in fresh processes, rotating preset order and doing no explicit warmup. Time is median measured frame work per PNG, including pose, raster and PNG output, excluding GLB load and process startup. Peak is the maximum process RSS of five runs, recorded in KiB by BusyBox `time`. RSS includes loader and allocator overhead; the small reversal in animation peak RSS is an observation, not evidence that 25 samples generally use less memory.

| Scene and size | Preview ms/PNG / peak MiB | Balanced ms/PNG / peak MiB | Max ms/PNG / peak MiB |
| --- | ---: | ---: | ---: |
| Near/far clipped geometry, 640×640 | 16.2 / 22.7 | 21.4 / 23.6 | 37.5 / 27.9 |
| Textured UV and normal maps, 640×640 | 60.2 / 29.8 | 67.5 / 30.7 | 87.9 / 33.7 |
| Orbital Relay frames 47 to 49, 768×432 | 117.8 / 56.7 | 169.6 / 56.0 | 361.8 / 54.1 |

The geometry and textured scenes show how silhouette and texel edges change. Orbital Relay shows thin moving rings and highlights. All three comparisons intentionally produce different pixels; none replaces the separate exact-RGB regression gate. These small scenes do not predict the speed or memory of a new GLB, and coverage counts are not path-tracing samples.

```sh
cargo build --release --locked
python3 docs/benchmarks/quality-presets/run.py target/release/tramavelo /tmp/tramavelo-presets
```

The reproduction script requires Linux and GNU or BusyBox `time`. See [raw results](results.json), [test scene generator](../../../tests/golden/make_scenes.py) and [preset flags](../../usage.md#render-quality).

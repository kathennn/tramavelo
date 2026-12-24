# Orbital Relay CPU comparison

## Results and scope

The nine native sample indices at 24 fps were `0,12,24,36,48,60,72,84,95`. All engines rendered the original Orbital Relay demo, including the moving camera, at 768×432 to 8-bit RGB PNG. The machines were not equivalent to an unrestricted workstation: the x86-64 Linux environment (6.1.190+) exposed two logical CPUs on one Intel Xeon core and no GPU device. Each engine used two workers and one frame in flight. None of the measurements includes video encoding or cold process startup. Do not interpret this as a quality-normalized comparison or as a test of GPU performance.

| Engine | Active runs, seconds | Warm-up, seconds | Initial setup | Timing boundary |
| --- | --- | --- | --- | --- |
| Tramavelo 0.1.0 | 0.749, 0.725, 0.725 | ~0.08 each | ~1.2 ms GLB decode, LUT and other startup excluded | Sum of the nine frame timings for pose, render and PNG; first frame in the same process excluded |
| Mitsuba 3.10.0 | 6.463, 6.368, 6.348 | 0.715–0.722 | 0.152–0.223 s | Wall time for scene rebuild, path trace, AgX and PNG; initial GLB-to-PLY conversion excluded |
| Blender Cycles 4.3.2 | 52.676 | 5.989 | 0.147 s including 0.077 s GLB import | Wall time for animation evaluation, Cycles render, CPU denoise and PNG |

Tramavelo was installed from a clean release build without `target-cpu=native`. It used the AVX-512 backend, 25 coverage samples and shadow setting 2. Blender used the official Linux 4.3.2 build `32f5fdce0a0a`, fixed 16 path samples, no adaptive sampling, up to six bounces, OIDN CPU denoise and persistent data. Mitsuba (Dr.Jit 1.6.0, LLVM CPU) used 16 path samples, box filtering, at most seven vertices on a path, and no denoise. Mitsuba converts glTF material parameters to a Principled BSDF, reconstructs the scene per frame, and converts area-light power to radiance. The area emitters themselves can appear in camera in Mitsuba. The original lamp sizes, positions and target directions were used; the engines' radiometric units, ambient model, BSDF, reflection and shadow algorithms are not identical. Cycles and Mitsuba use Blender's supplied AgX configuration (sRGB, Medium High Contrast, exposure 0, gamma 1); Tramavelo samples a LUT baked from it. PNG compression settings differ; PNG export is included for each.

The matched Tramavelo and Cycles PNGs differ by roughly 12–13 values per RGB channel on average on the 0–255 scale. That describes difference, not which image is better. The figure uses frame 48 for all three engines. In source JSON, Tramavelo output filenames are contiguous and time is recorded separately. Source frame 48 is Tramavelo output `frame-000005.png` in this run, because the first filename is the warm-up. See [`data/`](data/) for per-frame timings.

## Reproduce

Run from the repo root. Install Tramavelo with `cargo install --path . --locked` on a CPU with AVX-512 for this particular test. Obtain [Blender 4.3.2](https://download.blender.org/release/Blender4.3/). Set `BLENDER` to its executable path and `OCIO` to its `4.3/datafiles/colormanagement/config.ocio`. Install Python dependencies in a virtual environment: `python -m pip install mitsuba==3.10.0 numpy pillow opencolorio`. For Mitsuba's LLVM variant, use a compatible LLVM shared library (LLVM 18 or newer) and set `DRJIT_LIBLLVM_PATH` to the full library path if it cannot find it automatically. Use a fresh output folder for repeat runs.

```sh
mkdir -p /tmp/tramavelo-orbital
out=/tmp/tramavelo-orbital
"$BLENDER" -b -t 2 --python-exit-code 1 --python docs/benchmarks/cycles_compare.py -- \
  --scene examples/orbital-relay.glb --lights examples/orbital-relay.lights.json \
  --samples 16 --out "$out/cycles"
python docs/benchmarks/bake_agx.py "$OCIO" docs/benchmarks/orbital-look.json "$out/agx.lut"
python -c 'import json; print(json.dumps([0]+[f/24 for f in (0,12,24,36,48,60,72,84,95)]))' > "$out/timeline.json"
for run in 1 2 3; do
  tramavelo render examples/orbital-relay.glb --camera Camera --clip Motion \
    --frames '0..=9' --timeline "$out/timeline.json" --fps 24 --size 768x432 \
    --quality max --backend avx512 --threads 2 --jobs 1 --shadows 2 \
    --lighting examples/orbital-relay.lights.json --reference-settings docs/benchmarks/orbital-look.json \
    --lut "$out/agx.lut" --output "$out/tramavelo-$run" --format json > "$out/tramavelo-$run.json"
done
for run in 1 2 3; do
  python docs/benchmarks/mitsuba_compare.py --scene examples/orbital-relay.glb \
    --lights examples/orbital-relay.lights.json --ocio "$OCIO" --samples 16 \
    --out "$out/mitsuba-$run"
done
```

The Mitsuba converter is specific to this demo's rigid meshes and LINEAR translation and quaternion rotation tracks. It is not a general glTF importer. The official reference describes [Cycles](https://docs.blender.org/manual/en/4.3/render/cycles/introduction.html), its [CPU backend](https://developer.blender.org/docs/features/cycles/devices/), and [Mitsuba variants](https://mitsuba.readthedocs.io/en/stable/src/key%5Ftopics/variants.html). Results are not expected to repeat exactly on another CPU.

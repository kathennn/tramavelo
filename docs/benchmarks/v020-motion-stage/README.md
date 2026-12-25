# Motion Stage Textured performance fixture

These generators use only original synthetic geometry, curves and pixels and run with Python 3's standard library. They write GLB and light manifests alongside the scripts. Generate the fixture and the separate material regression variant:

```sh
python3 make_motion_stage.py --textured
python3 make_material_regression.py motion-stage-textured.glb extended-material.glb
python3 make_lattice.py
```

Use a portable release build with no machine-specific RUSTFLAGS. From this directory, run three fresh 48-frame batches for the 540×960 gate. Name each output directory uniquely. Set `--overwrite` only for an empty output directory on a filesystem that cannot hard-link a finished PNG.

```sh
tramavelo render motion-stage-textured.glb --camera Camera --clip Motion \
  --frames '0..=47' --fps 24 --size 540x960 --quality max --shadows 4 \
  --backend avx512 --threads 2 --jobs 1 --lighting motion-stage-textured.lights.json \
  --output results-candidate-1 --format json --profile --progress jsonl
```

Record process wall time and peak RSS, effective visibility and surface shading backends, p95 individual frame latency, and decoded RGB parity for all PNGs against a previous portable build using `--backend reference`. Reference batches may be split to fit process limits; candidate throughput is for one continuous 48-frame batch. Use separate output paths for every repetition. Record the host, build revision and `rustc --version`. `--backend avx2` and `--backend reference` can also be measured separately; do not mix their results with the AVX-512 gate.

For the separate native vertical check at 1080×1920, use `--size 1080x1920 --frames '0..=5' --timeline samples.json` and measure `--jobs 1` and `--jobs 2` separately. The timeline gives six reproducible poses; this is not the 48-frame acceptance run. Render time includes PNG output but not compositing, video encoding, scene export, or waiting between stages. The extended material variant adds alpha masks, rotated UVs, emission, different samplers sharing an image, and double-sided faces. Compare it against reference with shadow settings 0–4.

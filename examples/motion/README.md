# Signal in motion

![Tramavelo render of the synthetic Signal in Motion scene](preview.png)

A two-second synthetic 2D scene. Its artwork is vector geometry in `signal.json` and the caption is rendered at playback time. It uses the unmodified Noto Sans Display Bold v2.003 font included here under the [SIL Open Font License 1.1](OFL.txt). The font is separate from the project's code license. The larger [metal and wood demo](../../docs/benchmarks/motion-2d/README.md) also uses the unmodified Noto Sans Mono Bold and Regular fonts under the same OFL.

From the repository root after `cargo build --release --locked`:

```sh
target/release/tramavelo motion examples/motion/signal.json --check
target/release/tramavelo motion examples/motion/signal.json --output signal-frames
target/release/tramavelo video signal-frames --fps 30 --size 360x640 --count 60 --output signal.mp4
```

[Scene format and integration](../../docs/motion-2d.md).

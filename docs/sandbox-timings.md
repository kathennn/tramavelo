# Reported sandbox timings

These are two sandbox runs reported by the maintainer. They are observations on specific workloads, not general performance targets or controlled comparisons between machines.

## Muse: 15-second MP4

Muse, an AI agent, rendered 360 frames of [Orbital Relay](../examples/orbital-relay.glb) at 768×432 in its sandbox using `--quality max`, `--backend avx512` and `--jobs 2`. The final MP4 ran 15 seconds at 24 fps.

| Stage | Elapsed time |
| --- | ---: |
| Render 360 frames | 78 s |
| Encode MP4 | 5 s |
| **Render and encode** | **83 s** |

Render throughput was 4.62 frames/s, or 0.217 s per frame on average across the batch. Render plus encode took about 5.5 times the playback duration. This is a 3D-only render and encode, with no titles, subtitles, or voice. The total does not include scene creation, export or editing. The full command and raw timing log were not supplied.

## Separate Orbital Relay check

A separate sandbox run used Tramavelo 0.1.0 on AMD EPYC with AVX-512 and Rust 1.101. Installation with `cargo install tramavelo --locked` took 2 min 24 s. At 768×432 with `--quality max`, the reported means were 0.70 s/frame with the scalar reference and 0.17 s/frame with AVX-512. The compared PNGs matched byte for byte. An AVX-512 run with `--jobs 2` finished nine frames in 1.75 s. The nine-frame batch time is a throughput measurement, not single-frame latency.

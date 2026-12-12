# F1 native render benchmark

This is a **Linux sandbox render-only measurement**, not Windows application FPS.
Physics, audio rendering, WinMM, GDI presentation, engine loading and disk image
writes are outside the timed region. The example uses actual loaded EJ25
geometry and explicitly synthetic 1,800-sample histories to exercise plotting.
It warms four frames and measures 60 frames per case. Times vary with the host.

From the repository root:

```sh
cargo run --manifest-path rust/Cargo.toml --release -p engine-sim-shell \
  --example dashboard_bench -- --frames 60
```

Frame count is bounded to 1–120; memory and retained sample counts are bounded.

## Observed results

Milliseconds per frame, one warmed release-build run:

| Target | Scene | Median | p95 | Maximum |
|---|---|---:|---:|---:|
| 960×540 | normal | 2.862 | 2.924 | 3.007 |
| 960×540 | telemetry collapsed | 3.264 | 3.304 | 3.336 |
| 960×540 | overlays | 2.953 | 2.975 | 3.099 |
| 960×540 | settings | 3.005 | 3.066 | 3.138 |
| 1280×800 | normal | 2.031 | 2.073 | 2.079 |
| 1280×800 | telemetry collapsed | 2.434 | 2.464 | 2.509 |
| 1280×800 | overlays | 2.103 | 2.142 | 2.145 |
| 1280×800 | settings | 2.165 | 2.218 | 2.230 |
| 1600×1000 | normal | 5.465 | 5.523 | 5.598 |
| 1600×1000 | telemetry collapsed | 5.919 | 7.214 | 9.897 |
| 1600×1000 | overlays | 5.573 | 6.457 | 7.488 |
| 1600×1000 | settings | 5.697 | 10.838 | 11.198 |

The 1280×800 target matches the logical console and takes a direct RGBA-copy
path. Other sizes resample uniformly; 960×540 uses a centred 864×540 viewport
with slate margins, keeping gauges circular. The pointer uses the same transform.

Replaced per-pixel panel copies with clipped row blits, added the exact-size
frame copy, and stopped drawing hidden telemetry/duplicate plots in collapsed
mode. A preliminary normal 1280×800 median before these copy optimizations was
about 4.6 ms in this sandbox. This is a local before/after observation, not a
cross-machine guarantee.

## Still requires Windows hardware

Measure complete frame time and responsiveness with simulation, audio and GDI
active, including focus loss, repeated file-picker cancellation/reload, high DPI,
held starter release, wheel/thumb dragging and long dyno sessions. A render-only
2 ms result does not guarantee that the complete application can sustain 60 FPS.

## Mechanical antialiasing follow-up

2026-11-23, Linux Arena sandbox, release build based on `7fda637` with the
subsequent coverage-antialiasing changes, same 60-frame/1,800-sample method:

| Target | Normal median / p95 | Collapsed median / p95 |
|---|---:|---:|
| 960×540 | 3.287 / 3.717 ms | 3.667 / 4.244 ms |
| 1280×800 | 2.403 / 2.621 ms | 2.799 / 3.062 ms |
| 1600×1000 | 6.376 / 6.829 ms | 6.684 / 7.091 ms |

The highest observed maximum across all twelve cases was 10.918 ms. Gauge
rims/ticks/needles and schematic rods/outlines now blend coverage at their edges.
The native normal median increased by approximately 0.4 ms compared with the
earlier run above; these are separate sandbox observations, not a controlled
cross-machine guarantee. No Windows, simulation or audio timing is implied.

# Packaged engine numerical migration — before/after comparison

**Status: candidate, not accepted.** This comparison does not by itself establish physical correctness or acceptable audio.

52 cases per matrix (26 configurations × 25%/100% throttle) ran before and after: 208 successful captures. All CSV and WAV files differed after the correction. Every CSV contained finite values. Each run covers three simulated seconds with a one-second starter; no subjective listening, physical Windows playback, long-duration reliability or independent engine performance validation was performed.

The free-running peak RPM delta is the largest absolute frame-aligned difference over the three seconds; peak pressure deltas can exaggerate small phase shifts. The dyno columns report **peak absolute differences during the transient**, not a steady-state power comparison. WOT dyno torque can be motoring torque if the engine does not make enough power at 2000 RPM. Audio RMS is a sample-aligned PCM difference; it is not a perceptual loudness score. Full per-case measurements and checksums are stored in the adjacent JSON files.

| Engine configuration | Throttle | Free final RPM before → after | Free peak Δ RPM | Dyno peak Δ torque N·m | PCM difference RMS / 32768 |
|---|---:|---:|---:|---:|---:|
| `main.mr` | 25% | 6467.6 → 6461.7 | 82.1 | 0.257 | 0.800 |
| `main.mr` | 100% | 6732.4 → 6724.9 | 53.4 | 0.506 | 0.569 |
| `engines/atg-video-1/01_honda_trx520.mr` | 25% | 5586.8 → 5579.6 | 70.7 | 0.869 | 0.607 |
| `engines/atg-video-1/01_honda_trx520.mr` | 100% | 4732.5 → 4911.7 | 241.3 | 0.918 | 0.686 |
| `engines/atg-video-1/02_kohler_ch750.mr` | 25% | 1740.1 → 1744.8 | 15.4 | 0.181 | 0.557 |
| `engines/atg-video-1/02_kohler_ch750.mr` | 100% | 3836.8 → 3838.4 | 28.4 | 0.588 | 0.592 |
| `engines/atg-video-1/03_harley_davidson_shovelhead.mr` | 25% | 4963.2 → 4959.0 | 41.2 | 3.680 | 0.801 |
| `engines/atg-video-1/03_harley_davidson_shovelhead.mr` | 100% | 5179.7 → 5193.9 | 23.7 | 3.076 | 0.790 |
| `engines/atg-video-1/04_hayabusa.mr` | 25% | 11347.2 → 11448.3 | 504.9 | 0.089 | 0.835 |
| `engines/atg-video-1/04_hayabusa.mr` | 100% | 10790.3 → 10855.1 | 299.7 | 0.067 | 0.689 |
| `engines/atg-video-1/05_honda_vtec.mr` | 25% | 8628.9 → 8496.7 | 137.3 | 0.120 | 0.715 |
| `engines/atg-video-1/05_honda_vtec.mr` | 100% | 9181.3 → 9326.1 | 336.1 | 0.055 | 0.594 |
| `engines/atg-video-1/06_subaru_ej25.mr` | 25% | 6280.6 → 6067.3 | 397.6 | 0.785 | 0.688 |
| `engines/atg-video-1/06_subaru_ej25.mr` | 100% | 6431.9 → 6336.3 | 210.0 | 0.490 | 0.722 |
| `engines/atg-video-1/07_audi_i5.mr` | 25% | 6029.9 → 6021.0 | 73.2 | 0.074 | 0.645 |
| `engines/atg-video-1/07_audi_i5.mr` | 100% | 5965.5 → 5937.0 | 67.0 | 0.082 | 0.722 |
| `engines/atg-video-1/08_radial_5.mr` | 25% | 3380.2 → 3393.8 | 22.8 | 6.228 | 0.246 |
| `engines/atg-video-1/08_radial_5.mr` | 100% | 3404.7 → 3402.9 | 48.8 | 11.802 | 0.235 |
| `engines/atg-video-2/01_subaru_ej25_eh.mr` | 25% | 6467.6 → 6461.7 | 82.1 | 0.257 | 0.800 |
| `engines/atg-video-2/01_subaru_ej25_eh.mr` | 100% | 6732.4 → 6724.9 | 53.4 | 0.506 | 0.569 |
| `engines/atg-video-2/02_subaru_ej25_uh.mr` | 25% | 6398.6 → 6461.3 | 70.4 | 0.291 | 0.729 |
| `engines/atg-video-2/02_subaru_ej25_uh.mr` | 100% | 6705.8 → 6700.3 | 34.9 | 0.563 | 0.715 |
| `engines/atg-video-2/03_2jz.mr` | 25% | 6457.0 → 6455.2 | 38.8 | 0.072 | 0.198 |
| `engines/atg-video-2/03_2jz.mr` | 100% | 6407.7 → 6449.1 | 173.7 | 0.097 | 0.301 |
| `engines/atg-video-2/04_60_degree_v6.mr` | 25% | 4146.0 → 4143.1 | 17.0 | 0.218 | 0.763 |
| `engines/atg-video-2/04_60_degree_v6.mr` | 100% | 5397.5 → 5371.3 | 80.2 | 0.185 | 0.650 |
| `engines/atg-video-2/05_odd_fire_v6.mr` | 25% | 4693.3 → 4679.4 | 20.3 | 0.229 | 0.332 |
| `engines/atg-video-2/05_odd_fire_v6.mr` | 100% | 5178.3 → 5171.6 | 169.7 | 0.205 | 0.288 |
| `engines/atg-video-2/06_even_fire_v6.mr` | 25% | 4662.9 → 4654.9 | 34.7 | 0.247 | 0.460 |
| `engines/atg-video-2/06_even_fire_v6.mr` | 100% | 4956.2 → 5017.8 | 61.5 | 0.406 | 0.160 |
| `engines/atg-video-2/07_gm_ls.mr` | 25% | 6352.0 → 6349.5 | 26.5 | 2.002 | 0.651 |
| `engines/atg-video-2/07_gm_ls.mr` | 100% | 6823.3 → 6766.9 | 97.5 | 2.516 | 0.173 |
| `engines/atg-video-2/08_ferrari_f136_v8.mr` | 25% | 5536.7 → 5538.2 | 30.4 | 1.314 | 0.632 |
| `engines/atg-video-2/08_ferrari_f136_v8.mr` | 100% | 9262.4 → 9253.8 | 13.4 | 2.052 | 0.130 |
| `engines/atg-video-2/09_radial_9.mr` | 25% | 0.0 → 0.0 | 0.3 | 2.227 | 0.001 |
| `engines/atg-video-2/09_radial_9.mr` | 100% | 0.0 → 0.0 | 0.3 | 2.040 | 0.001 |
| `engines/atg-video-2/10_lfa_v10.mr` | 25% | 8259.6 → 8257.2 | 12.8 | 0.786 | 0.756 |
| `engines/atg-video-2/10_lfa_v10.mr` | 100% | 9352.2 → 9539.7 | 421.5 | 1.433 | 0.659 |
| `engines/atg-video-2/11_merlin_v12.mr` | 25% | 0.0 → 0.0 | 0.0 | 2.012 | 0.002 |
| `engines/atg-video-2/11_merlin_v12.mr` | 100% | 0.0 → 0.0 | 0.0 | 27.044 | 0.003 |
| `engines/atg-video-2/12_ferrari_412_t2.mr` | 25% | 16562.7 → 16544.1 | 126.7 | 0.111 | 0.583 |
| `engines/atg-video-2/12_ferrari_412_t2.mr` | 100% | 18320.6 → 18514.3 | 410.0 | 0.110 | 0.642 |
| `library: audi_i5.mr` | 25% | 0.0 → 0.0 | 0.8 | 0.088 | 0.000 |
| `library: audi_i5.mr` | 100% | 0.0 → 0.0 | 1.2 | 0.093 | 0.000 |
| `library: bmw_M52B28.mr` | 25% | 6573.0 → 6581.4 | 24.1 | 0.207 | 0.591 |
| `library: bmw_M52B28.mr` | 100% | 5738.8 → 5759.6 | 55.0 | 0.135 | 0.455 |
| `library: chevrolet_chev_truck_454.mr` | 25% | 5658.5 → 5650.4 | 120.5 | 0.872 | 0.690 |
| `library: chevrolet_chev_truck_454.mr` | 100% | 5875.9 → 6209.0 | 371.8 | 0.622 | 0.503 |
| `library: chevrolet_engine_03_for_e1.mr` | 25% | 6381.8 → 6379.8 | 47.7 | 0.525 | 0.570 |
| `library: chevrolet_engine_03_for_e1.mr` | 100% | 5861.1 → 5829.9 | 85.1 | 0.619 | 0.420 |
| `library: kohler_kohler_ch750.mr` | 25% | 4550.4 → 4586.6 | 45.5 | 0.170 | 0.290 |
| `library: kohler_kohler_ch750.mr` | 100% | 4751.3 → 4746.9 | 14.2 | 0.259 | 0.164 |

## Notable limits and checks

- Same-runs were deterministic: 52/52 baseline CSV hashes and 52/52 WAV hashes matched a repeated baseline capture.
- All 52 free-running comparisons and all 52 dyno comparisons changed CSV and WAV hashes. This is expected to be possible after active calibration/timing changes, but it is not proof that each difference is benign.
- Baseline dyno tests used the original `es/` tree extracted from `HEAD`; corrected dyno tests used the modified tree. Scripts and binary variants were otherwise the same.
- Free-running CSV contains no AFR and no meaningful load torque (dyno was off). The dyno matrix adds load but a 3-second transient does not replace a stabilized torque curve. Neither matrix tests configured-fuel AFR across every engine; the focused custom-fuel unit test checks the formula.
- Corrected C++ versus Rust: 4,000 drivetrain values matched before re-recording the fixture; 185 gas checkpoints, 89,640 whole-core checkpoints at 2,000 steps and 22,412 dyno checkpoints at 500 steps matched. The full scripted audio/physics oracle matched **142 runs and 5,640,098 samples**, row for row. The initial oracle command exited nonzero only after that successful comparison because its requested temporary baseline path was relative to the wrong directory; its retained results were then recorded and independently checked successfully against the refreshed 51-render baseline. The ram-effect reference was independently rerun against the corrected C++ code and pinned maths, giving `0x3fb2e5885949903b`, peak angle `161.43750000000003`.
- Since pressure and audio are phase-sensitive, do not interpret sample-aligned peaks or PCM difference RMS as a measurement of long-term power, physical accuracy or perceived sound quality.
- Isolated 5/10/20/40 kHz impulse checks measured 9/18/36/72 samples respectively: each is 1.8 ms against a 1.798 ms nominal delay. A 0.100 kg/mol custom fuel reports 17.16643 AFR, matching the independent configured-mass calculation.
- The air/inert AFR calculation still treats all inert species as nitrogen; the simulator does not model a physical hot-exhaust speed of sound or exhaust sensor/heat soak. Those are model limitations, not solved by unit conversions.

## Reproduction

Build the original commit and current tree with the same pinned toolchain and run `rust/tools/capture-numerical-engines.py` with the corresponding executable and `--es` library tree. Add `--dyno 2000` for the held matrix. Then run `python3 rust/tools/compare-numerical-engines.py before after` with the chosen phase names. The `build/` output contains WAV and CSV and is deliberately not committed.

## Regression state

`cargo test --release --locked --offline -p engine-sim-core -p engine-sim-shell --all-targets` passed on Linux. The core and shell golden fingerprints, drivetrain values and audio baseline were intentionally refreshed for this candidate after the respective comparisons; previous versions remain available in Git history. This is not Windows desktop/audio validation or user acceptance.

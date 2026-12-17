# Numerical migration: flow reference research and baseline

Status: before/after captures completed for the candidate migration; physical
validation and user acceptance remain open. See [comparison report](comparison-report.md).
Do not treat passing captures as proof of physical accuracy.

## Automotive flowbench references

- SuperFlow explains that its ratiometric flowbenches indicate flow as if the air
  were at **60 °F and 29.92 inHg**, rather than directly reporting actual volume
  or mass flow. Its bench CFM is not necessarily actual CFM or actual SCFM:
  [air-density correction](https://superflow.com/tech-corner/air-density-correction-and-superflow-flowbenches/),
  [flow measurement and correction](https://superflow.com/tech-corner/flow-measurement-and-correction/).
- A current industry discussion describes **28 inH2O test depression** as the
  standard for cylinder heads; other test pressures exist and must be stated:
  [EngineLabs (2025)](https://www.enginelabs.com/tech-stories/going-with-the-flow-we-discuss-flowbench-uses-and-misconceptions/).
  Pressure drop and the standard conditions used to express airflow are distinct.
- Four-barrel carburetor flow ratings conventionally use **1.5 inHg** pressure
  drop, not 28 inH2O:
  [Dragzine](https://www.dragzine.com/tech-stories/engine/john-dickey-picking-the-right-carburetor-for-your-engine-combination/).
- NIST lists **1 inH2O = 249.0889 Pa** in its pressure conversion table:
  [NIST](https://www.nist.gov/pml/owm/metric-si/unit-conversion/pressure-and-gas-flow-unit-conversions).
- SuperFlow distinguishes the 60 °F / 29.92 inHg STP dyno correction from SAE
  J1349 power correction at 77 °F / 99 kPa dry air:
  [SuperFlow configuration reference](https://superflow.com/wp-content/themes/SuperFlow2020/downloads/SF-PowerMark_Config_File_Desc.pdf).
  The latter is a **power-correction** reference, not evidence that the flowbench
  CFM convention is 77 °F.

Recommended project convention for ideal-gas conversion: dry air at 60 °F
(288.7055556 K) and 101325 Pa (1 atm, approximately 29.92 inHg), with 28
conventional inH2O for head-flow depression and 1.5 inHg for four-barrel
carburetor calibration. The standard temperature/pressure are not universal to
all flow instruments; document them explicitly. This is a modeling convention,
not a claim that the ideal-gas calculation reproduces every real flowbench.
The current `0.002641 lbmol/ft³` is an approximately rounded 60 °F convention,
not evidence that the original author intended a separate 14.9168 °C standard.
The actual flowbench calibration and its interaction with engine behavior still
need validation before this convention is promoted.

## Before capture

`baseline-3s.json` records 52 captures: `assets/main.mr`, 20 numbered standalone
engine scripts and five separately packaged engine definitions invoked through
minimal generated wrappers, each at 25% and 100% throttle. The radial scripts,
themes and part library are dependencies, not standalone engine configurations.
Three seconds of simulated time, one-second starter, synchronous audio, default
ignition and 60 fps were used. Every process exited zero and produced non-empty,
finite CSV plus a WAV. The JSON records the final telemetry, frame counts and
SHA-256 hashes; full CSV/WAV are kept only in ignored `build/` and may be removed
by workspace cleanup. The baseline binary was built from commit `382d90c` with
the pre-existing shell-only uncommitted display edits; neither core, CLI nor
engine assets were changed. Binary SHA-256:
`f1b0c5b94c0fae4801f2204ddce5de1a73f5cb989593b312f2cd980b04d3f935`.

Reproduction, with the pinned offline toolchain configured:

```sh
cd rust && cargo build --release --locked --offline -p engine-sim-cli --bin engine-sim-cli && cd ..
python3 rust/tools/capture-numerical-engines.py rust/target/release/engine-sim-cli before
```

The short transient is a broad smoke/comparison gate, not a steady-state dyno,
long-run stability, physical Windows playback, AFR report, pressure-vs-cam, or
multi-timestep test. The final acceptance report must separately measure AFR,
delay timing, audio differences, and meaningful physics/telemetry changes for
all engines, and record any failures instead of excluding them. A hash mismatch
alone is not a pass or failure when a deliberate numerical correction changes output.

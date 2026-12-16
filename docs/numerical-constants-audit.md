# Numerical constants audit — initial findings

Status: initial audit with a subsequent narrow Rust molecular-prefix fix (see below), not an angular numerical migration or release approval. The original findings below describe the pre-fix state unless noted. Exhaust integration remains paused for validation/go-no-go. The angular validation plan is now [Markdown](angular-numerics-validation-plan.md).

Follow-up: [active-path delay, AFR and flow diagnostics](active-numerical-investigation.md) now measures the timing and configured-fuel reporting issues and checks flow calibration round trips.

## Implemented Rust-only fix and bitwise verification

`rust/crates/engine-sim-core/src/units.rs` now defines `KMOL = MOL * 1000`
and `MMOL = MOL / 1000`. A new test checks their exact f64 bits and conversion
scales independently. No other production values changed. In particular, the
shared `.mr` library and C++ reference remain unchanged; their definitions in
the historical findings below are still outstanding.

Fresh release builds were captured before and after this fix on the same host:

| Workload | Result |
|---|---|
| TRX core trace, 20,000 steps, 31,269,501-byte output | Byte-identical |
| EJ25, 5 seconds, telemetry CSV | Byte-identical |
| EJ25, same run, PCM WAV | Byte-identical |
| EJ25 rolling road, 960 frames | Byte-identical |
| All captured stdout/stderr alongside these artifacts | Byte-identical |

Comparisons used full byte equality, not tolerances or only rounded summary
metrics. Shared output SHA-256 values:

- Core: `d9e0cce460980d5127a559fb0ca4e93119c3c2a890195b8b625f57d96fef380d`
- EJ25 CSV: `cd7a48b0844a7cfc4d80fda0da0d95a077d31d2159ebd7170d00d593818f2e5b`
- EJ25 WAV: `167ea8db224466e123f1b31f20a4a4f9daf69e4f4cbf535a3d37194909c9eda4`
- Road: `49c022407ef1358a3e9abe2e577055f101c249ec1d26f20ea73b3d908ef10b66`

Core all-target tests: **95 passed, 0 failed**, including the new SI-prefix test.
Captures, bounded capture script, build/test logs and comparison summary are in
ignored `build/rust-unit-fix/`. This verifies the listed workloads, not every
possible engine/platform. A caller explicitly using either corrected public
constant necessarily receives the corrected value rather than the old value.
No unsafe code, tolerance changes, golden refresh, commit or push was involved.

## Reinspection: definition errors versus running-engine impact

The initial headline did not adequately distinguish unused API definitions from
values on the engine's active path. **The large factors below are not measured
errors in the running simulator.** A working simulator is consistent with these
findings because the affected definitions are not used by the inspected bundled
engine path. There is no evidence here of millionfold errors in gas quantities or
a 9.8-fold pressure error in that engine.

On reinspection:

- Gas quantities are initialized directly as `n = P*V/(R*T)` in `gas.rs`, not by
  multiplying by `KMOL` or `MMOL`. Atmosphere initialization uses `ATM = 101325 Pa`.
- Active combustion code uses **core** `units::PSI` (approximately 6894.75 Pa),
  not the script's defective `units.psi`. C++ pressure gauges likewise use the
  core C++ conversion. Choosing the string `"psi"` for a gauge does not invoke
  the script's numerical PSI output.
- EJ25 flow inputs call `k_carb`; that active path uses SCFM plus atmosphere and
  mercury-column pressure conventions. Those are separate from the unused large
  molecular-prefix and script-PSI errors. Their convention needs review, but the
  audit has not established a catastrophic flow error.

### Controlled runtime check

A temporary copy of `es/` under ignored `build/constants-reinspection/es-corrected`
changed **only** script `kmol`, `mmol` and `psi` definitions to SI-consistent
expressions. Production sources stayed untouched. An actual script value dump
confirmed the copied library evaluates `kmol=1000`, `mmol=0.001`,
`psi=6894.75`, and `psig=6894.75` (force rounding deliberately retained).

Using the existing release CLI, the same `assets/main.mr` EJ25 was run against
each library, at 1 second and then 5 seconds. **Both telemetry CSV and PCM WAV
were byte-identical in each pair.** The 5-second capture has 273 frames and ends
at approximately 6674 RPM. Thus fixing these script definitions had no observable
impact in this bounded case, supporting the unused-definition explanation.
This does not prove equivalence for external engines that explicitly use them,
nor experimentally test replacing compiled Rust/C++ prefixes.

Reproduction (POSIX shell, existing release CLI required):

```sh
for variant in legacy corrected; do
  search=es
  if [ "$variant" = corrected ]; then
    search=build/constants-reinspection/es-corrected
  fi
  timeout 30s rust/target/release/engine-sim-cli assets/main.mr \
    --search "$search" --search assets --seconds 5 --throttle 1 --starter 1 \
    --no-async-audio --quiet \
    --wav "build/constants-reinspection/$variant-5s.wav" \
    --csv "build/constants-reinspection/$variant-5s.csv"
done
cmp build/constants-reinspection/legacy-5s.csv build/constants-reinspection/corrected-5s.csv
cmp build/constants-reinspection/legacy-5s.wav build/constants-reinspection/corrected-5s.wav
```

The copied library must be prepared with the three edits described above before
rerunning. Outputs are transient evidence, not committed fixtures. Shared SHA-256:
CSV `cd7a48b0844a7cfc4d80fda0da0d95a077d31d2159ebd7170d00d593818f2e5b`;
WAV `167ea8db224466e123f1b31f20a4a4f9daf69e4f4cbf535a3d37194909c9eda4`.

**Revised priority:** classify unused public-definition defects separately from
active-path numerical/calibration issues. Do not infer engine failure, realism
gains or urgency from an unused conversion's percentage error alone. The delay
sample-rate issue remains an active-path candidate requiring its own timing test,
not a demonstrated engine-wide physics failure.

## Confirmed conversion defects

| Quantity | Current value (SI) | Definition-consistent value | Assessment |
|---|---:|---:|---|
| `KMOL` / script `kmol` | 0.001 mol | 1000 mol | **1,000,000 times too small** |
| `MMOL` / script `mmol` | 0.000001 mol | 0.001 mol | **1,000 times too small** |
| Script `psi` / `psig` scale | 703.0695796391593 | 6894.757293168361 Pa | Uses pound mass rather than pound-force; dimensionally wrong, 89.8028% low |

Important distinction: the two molecular-prefix errors are **not the same factor**. Rust and C++ share both prefix mistakes; script evaluation confirms them. Rust/C++ PSI use force and do not share the script's mass/force mistake.

Sources: `rust/crates/engine-sim-core/src/units.rs`, `include/units.h`, `es/constants/units.mr`. Bounded compiled Rust/C++ probes confirmed actual values; a real script `graph_dump --values` evaluation returned `kmol=0.001`, `mmol=1e-06`, `psi=703.07`, `psig=703.07` (the script dumper rounds printed values).

Repository searches of `rust/crates`, `src`, `include`, `es`, and `assets` found definitions and resolver fixtures but no runtime consumers of these molecular prefixes, `psia` helpers, or explicit script `units.psi`/`units.psig` references. This is a scoped textual search, not proof of absence of dynamically composed or external consumers. These are public APIs; changes need focused compatibility tests even if bundled engines do not use them.

## Rounded conversions and inconsistent copies

| Quantity | Current | Definition-consistent decimal | Relative discrepancy |
|---|---:|---:|---:|
| LBF | 4.44822 N | 4.4482216152605 N | −0.363125 ppm |
| Core PSI | 6894.754789509579 Pa | 6894.757293168361… Pa | −0.363125 ppm |
| FT_LB | 1.355817456 N·m | 1.3558179483314004 N·m | −0.363125 ppm |
| Mechanical HP | 745.699872 W | 745.69987158227022 W | +0.000560185 ppm |

Definitions used: international pound = 0.45359237 kg, standard gravity = 9.80665 m/s², international inch = 0.0254 m, foot = 12 inches, mechanical horsepower = 550 ft·lbf/s. Decimal arithmetic avoids confusing intended decimal rounding with ordinary f64 representation.

The shell's imperial telemetry already uses the more precise torque, horsepower and PSI coefficients (`rust/crates/engine-sim-shell/src/telemetry.rs`). Thus input/core and display conversion conventions differ. These small errors warrant consistency work, not claims of large physical gains.

Previously measured: legacy PI (`3.14159265359`, now retained as `LEGACY_PI`) differs from nearest f64 π by 2.06946e-13; the historical RPM factor is 0.104719755 (`LEGACY_RPM_COEFF`) rather than approximately 0.10471975511965977 (`RPM_COEFF = (2.0 * PI) / 60.0`). Option C (`docs/angular-numerics-validation-plan.md`) subsequently validated and promoted nearest binary64 `PI` and coherent `RPM_COEFF` across C++, script, and Rust, updating `tools/audit-numerical-constants.py` to check both active and legacy constants.

## Conventions or model assumptions — not automatically bad constants

- **SCFM:** `0.002641 * LBMOL / MINUTE` converts standard volumetric flow to molar flow. At 1 atm and the exact SI gas constant this implies **288.0667769925868 K (14.9168 °C)**. Relative to a 60 °F standard it is about 0.22175% high in molar flow; relative to 0 °C, about 5.17824% low. A declared standard pressure/temperature is needed before selecting a replacement. This is not actual-condition CFM; do not substitute it into the live exhaust flow display. Trace calibration consumers separately.
- **Water/mercury columns:** `IN_H2O = IN_HG * 0.0734824` gives about 248.83996656 Pa. Conventional water gives 249.08891 Pa; density-at-temperature alternatives differ. Establish the intended convention (including flowbench calibration) before declaring either coefficient incorrect.
- **`psia` / `to_psia`:** subtract/add one atmosphere. They round-trip but do not implement the ordinary interpretation “absolute psi to absolute Pa” and its inverse. At zero input `psia` returns negative atmospheric pressure. No callers found in the scoped search. Clarify API semantics rather than silently changing pressure references.
- **Sound propagation:** `synth::SPEED_OF_SOUND = 343 m/s` is a plausible room-temperature-air approximation, not a universal constant for hot exhaust. With γ=1.4 and M=0.02897 kg/mol, the ideal-gas result is about 343.204 m/s at 293.15 K, 346.118 at 298.15 K, and 601.351 at 900 K. These comparisons are illustrative, not a validated exhaust-acoustic model or authorization to remove existing sound elements.
- **Air molecular mass / degrees of freedom / flame-speed fits:** 28.97 g/mol, fixed thermodynamic degrees of freedom, and fitted flame-speed coefficients encode a simplified model. Changing them requires a separate model contract and evidence, not a constant-precision cleanup.

## Similar numerical hazards found

### Delay sample rate — source-confirmed mismatch, runtime validation pending

`simulator.rs` initializes each exhaust delay filter with `filter.initialize(delay, 10000.0)`, but advances it in `write_to_synthesizer`, called once per simulation step. The synthesizer's input rate uses the configured simulation frequency. The filter's delay count is rounded from seconds × 10000 regardless of that configured frequency.

Consequently, at 20 kHz a nominal delay represented by that count occupies approximately half the intended simulated time (subject to rounding and filter queue behavior). This needs an isolated impulse/timing test and frequency-change audit before any repair, and must be accounted for in audio/timestep convergence. It is more consequential than adding digits to π. No filter changes made.

### Error function — domain assumption and documentation

`utilities::erf_approximation` uses a fourth-power reciprocal-polynomial fit. An independent 60,001-point grid over [0,6] gives maximum absolute error about **0.00046587946** at x=0.7543; this is a sampled diagnostic, not a rigorous supremum bound. At x=−1 the expression returns **+0.10851165**, while erf(−1) ≈ **−0.84270079**: it does not apply odd symmetry for negative inputs.

No consumers found beyond its declaration/definition in Rust/C++. Determine the intended nonnegative domain before treating this as a used-path regression. The current “A&S 7.1.26 style” comment should be checked against the actual polynomial family; do not blindly replace fitted coefficients.

### Fuel chemistry / AFR reporting

`gas.rs` documents `25 O2 + 2 C8H16 -> 16 CO2 + 18 H2O`; those coefficients instead balance **C8H18** (octane). This is a confirmed formula/comment mismatch, not evidence that the reaction ratios need changing. `chamber::last_event_afr` hardcodes octane's 114.23 g/mol even though combustion energy uses the configured fuel molecular mass. For a non-octane custom fuel this reported AFR may disagree with its configured mass basis. Trace supported fuel contracts and add a custom-fuel diagnostic before selecting a change.

## Checked and not found inaccurate

- `R = 8.31446261815324` matches the exact SI decimal product of k_B and N_A; its compiled f64 is the expected rounding.
- Long `ROOT_2` and `E` literals round correctly to f64; shortening them would be maintainability work, not increased numerical accuracy.
- The international pound, inch/foot/mile, minute/hour, standard atmosphere, SI prefixes for length/mass/pressure, and US liquid gallon definitions checked here are definition-consistent (allowing ordinary floating-point rounding). This is not a claim that every duplicated literal throughout the application has been checked.

## Reproduce and evidence limits

Run from the repository root:

```sh
python3 -B tools/audit-numerical-constants.py
```

See [tools README](../tools/README.md). This read-only probe uses the Python standard library, checks key source expressions before reporting, and calculates independent reference values. It deliberately does not turn known defects into passing correctness tests or exercise all engine paths.

Transient captures are under ignored `build/constants-audit/`: compiled Rust/C++ values, actual script values and logs, and independent unit-definition text. No downloaded code was executed. All probes were bounded (5–15 seconds execution; the Rust build completed in roughly 3 seconds). Temporary Rust example removed; no production source changes, new unsafe code, golden updates, commits or pushes.

Independent cross-check: [Pint unit definitions](https://github.com/hgrecco/pint/blob/072281c5f1b3d5fe30d097cbb0791be03ee24d45/pint/default_en.txt) and [SI/constants definitions](https://github.com/hgrecco/pint/blob/072281c5f1b3d5fe30d097cbb0791be03ee24d45/pint/constants_en.txt), pinned at the inspected commit. These are a secondary independent implementation, not a replacement for normative SI/NIST references before migration approval.

## Next work, in order

1. Add independent unit/API tests for confirmed defects; determine compatibility policy and source-of-truth sharing across Rust/script/C++ without combining these fixes with the angular experiment.
2. Test angle wrap/event boundaries under the proposed coherent PI/RPM convention. Investigate the existing C++-pinned ram-effect golden; do not loosen it indiscriminately.
3. Validate delay impulse timing and configured-fuel AFR reporting; establish SCFM/manometer conventions and their calibration impact.
4. Continue the agreed multi-engine, timestep, audio and native Windows gates in the angular plan. A matched modified C++ comparison remains highly desirable but is not independently a blocker. No numerical adoption or exhaust integration approval is implied by this audit.

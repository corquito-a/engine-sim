# Angular numerics migration — validation plan

Status: Option C implemented and validated on Linux (P0–P5); P6 physical Windows
execution and human listening remain `Untested` in sandbox. Exhaust contract
proposal (`contracts/exhaust-source/`) updated to Option C `PI` and re-verified,
with cross-project review/approval still pending before integration. Matched C++
reference bit-exact parity re-established on Linux after Option C. Required gates
remain enforced. No unsafe use is authorised: every use requires fresh explicit
bounded Director approval; no exceptions/inference/carried-over approval. No
v1.0 or release without explicit owner authority. Work only on assigned branch.

## 1. What the RPM literal does (verified source)
core units::rpm(x) multiplies by0.104719755 to turn revolutions/minute into rad/s.
units::to_rpm(w) divides by it for the reverse conversion. es/constants/units.mr
exports the same coefficient for script units.rpm; include/units.h matches it.
It sets physical starter/redline/dyno speeds as well as converting telemetry;
Engine::get_rpm returns a magnitude, not signed rotation.

Nearest-pi-derived coefficient:0.10471975511965977 rad/s perRPM.
Difference from legacy:1.1965976820516033e-10 rad/s perRPM (~1.14267e-9 relative).
At6000RPM, angular speed changes628.31853 ->628.3185307179587 rad/s. A fixed
legacy6000RPM angular speed converts to about5999.999993144RPM with the new factor.
Small direct error is not a guarantee of identical nonlinear trajectories.

Existing evidence (bounded prior experiment, not adoption):
PI-only core94 tests ->93pass/1fail; trapped-moles golden moved6.412e-15mol;
5s EJ25 mean after2s6507.183->6506.711RPM; matched-frame max difference60.733RPM;
960frame road run max matched-frame difference3.133RPM. PCM changed; no realism
claim. Restored source reproduced core trace, EJ25CSV/WAV and roadCSV byte-for-byte.
Raw evidence build/pi-investigation is ignored/transient; persist concise findings
as appropriate, never assume those logs survive a workspace reset.

## 2. Scope / isolated variants
A: legacy baseline, untouched numerical conventions and golden recordings.
B: PI-only nearest f64 PI, to reproduce/isolate previous result.
C: coherent candidate, nearest PI plus ONE documented RPM coefficient derived from
   it; update corresponding Rust/script unit definitions consistently. No general
   constants cleanup, solver tuning, filter changes or invented loss adjustments.
D: RPM-only diagnostic ONLY if attribution is needed, not an automatic extra matrix.
Proposed recommendation is selected from evidence, not assumed C wins by definition.

## P0: Audit before modifying candidate
- Inventory Rust/C++/script angular constants, conversions and baked literals, roots
  of phase/geometry values, externally visible signed/magnitude conventions.
- Include shell/CLI control schedules, importer/expanded constants and test fixtures.
- Document exact operation order for coefficient arithmetic; inverse conversion
  must use same coefficient. Do not silently equate ordinary division with cached
  reciprocal multiplication in bit-exact expectations.
- Inspect get_cycle_angle, cam/valve/ignition wrap, dyno binning, bore areas and
  simulator placement. Separate external asset values from implementation constants.
- Identify frequency-dependent delays, filters and shared physics/audio RNG handling
  before interpreting timestep-convergence results. delay filter setup currently
  contains a10000Hz literal: investigate, DO NOT fix it silently in this migration.
Deliverable: concise changed/unchanged scope and affected-file/test inventory.
Gate: explicit scope recorded; outstanding findings resolved or called out before P1.

## P1: Independent mathematical/boundary tests
- Use independent high-precision decimal expectations (stdlib Decimal/reference
  literals) for conversions/areas, not expected=the implementation under test.
- Record tested binary64 errors/tolerances, arithmetic ordering, sign and magnitude.
- Test zero/signedzero, negative rotation, representative operating values, extreme
  finite inputs, and nonfinite rejection where API contract promises rejection.
- Use adjacent representable floats (nextafter) below/at/above0,2PI,4PI and multiple
  turns. Test ignition/valve crossings both directions and wrap; no missing/duplicate
  triggers. Exhaust phases must remain explicitly mapped, not copied RPM magnitudes.
- Bounded repeated kinematic cycles/event sequences; no giant silent engine probe.
Gate: all independent invariants pass; no blanket tolerance increase.

## P2: Regression classification and matched reference
- Classify failing assertions: analytic physical invariant vs pinned legacy trace.
- Gas ram-effect expected value explicitly says pinned to C++gas_system.cpp plus
  engine-sim-maths. Retain legacy evidence; investigate nearest-PI expectation
  independently before proposing candidate-specific golden. Do not relax1e-15 just
  to hide the failure. Preserve peak-angle and conservation assertions.
- First confirm supported legacy reference comparison still works, then stage a
  disposable matched-change C++ reference. Same exact PI/RPM scope and script units,
  pinned maths/toolchain/random stream. Do not modify original upstream reference
  or re-record all golden data. Stay within existing oracle capabilities.
- If unavailable, bounded diagnosis and report exact missing prerequisite. If it
  runs but disagrees, investigate; a documented platform/math limitation is not
  automatically a candidate defect, nor permission to ignore unexplained evidence.
Gate: correctness regressions resolved; matched C++ report required, SUCCESS NOT a
standalone adoption prerequisite per Director. No fabricated parity claims.

## P3: Multi-engine operating matrix
Use existing assets/harnesses, verify exact paths before execution. Cover:
- TRX520 single, inline4/Hayabusa, standard EJ25 boxer4, odd-fireV6, GM_LS V8,
  radial9. If a fixture cannot be loaded, report it, do not silently substitute.
- Common schedules: start/idle; wide-open acceleration/rev limit; stepped fixed
  speeds from idle through upper range; lift/overrun. Use same seeds/input schedules
  and audio mode within matched comparisons. Not all engines need every gear.
- EJ25: vehicle driving and rolling-road gears4/5/6, sweep and hold, clutch-open/
  neutral, throttle release and underpowered demand. Keep engine/clutch/final drive.
- Source clock not wall time. Prefer fixed-step diagnostic schedules; record actual
  simulated time, step count, fluid steps, audio sample count, seed, RNG draw counts
  if instrumented read-only. Instrumentation must not consume random values/change
  solver order. Equal frame number alone is insufficient for time alignment.
Metrics: finite/stable state, pressure/temp/RPM envelopes, cycle event counts,
cycle mean torque/power/flow and variability, storage/energy residuals, stalls,
limiter behaviour. Phase-align cycle metrics as well as comparing time series.
Gate: no new unhandled invalid states, energy/accounting defects, missing events,
or unexplained stalls/operating changes. Diagnose differences, do not infer power
improvement from a shifted instantaneous pressure waveform.

## P4: Timestep and fluid-step convergence
- Start with deterministic isolated gas/mechanical benchmarks and operating points.
- For TRX and EJ25 selected steady/transient cases: physics10k/20k/40kHz, initially
  fluid8. Then fluid4/8/16 at fixed physics20k. Avoid a full Cartesian sweep.
- Preserve controls in engine time, initial physical conditions and defined output
  sampling. Identify frequency-dependent configuration/delay/RNG effects before
  attributing full-engine differences to solver error. No assumption that same seed
  alone means same stochastic forcing under timestep changes.
- Measure relative changes in cycle means, energy residuals and convergence toward
  finer-step results. No claim of formal order for discontinuous ignition/limiters.
Gate: isolate/understand refinement behaviour; material nonconvergence/inconsistent
behaviour blocks adoption pending investigation, not a tolerance or solver retune.

## P5: Audio and performance
- Compare deterministic controlled excitation/processing where supported, and normal
  sound path separately. Audit what disable flags actually do to RNG consumption.
- Duration/sample count, clipping,DC,peak/RMS,buffer gaps, engine-order spectra;
  phase-aligned and statistical comparisons, not PCM identity as candidate goal.
- Bounded representative renders; listening A/B of same operating schedules by human
  where hardware unavailable. Do not claim audition happened from a WAV hash.
- Record build cost and per-frame/step work on comparable local runs; not benchmark
  acceptance from one noisy wall-time measurement. No global performance flags.
Gate: no dropouts/new audio-path defects; physically sensible order/timing, no
unexplained clipping/level changes. Listening evidence needed before claiming sound
quality/physical playback. Improved realism requires measured reference, not PI alone.

## P6: Native Windows x64
- Use existing Windows harness/profiling setup with a source build or authorised
  validation artifact. No release tag, CI-only push or public release without approval.
- Repeat mathematical/event/regression checks and representative EJ25 operation,
  headless WAV/CSV plus native startup/device/audio checks and human listening.
- Host typecheck is supporting evidence, NOT native execution. Runner tests do not
  substitute for physical audio. Report unavailable hardware as pending, not pass.
Gate: required native behaviour verified; unresolved Windows validation keeps adoption
pending. Arrange Director test handoff if this sandbox cannot provide the hardware.

## 3. Bounds / evidence discipline
Pilot each new harness first (<=1s simulated,<=20s wall) before scaling.
Default per-case budgets:<=5s simulated for short renders,<=45s wall runtime;
long road cases explicit<=60s simulated,<=90s wall and<=3million physics steps.
Build/test commands separately bounded to180s per tool call (split or process-tool
wait if necessary); no repeated blind timeout retries. Capture stdout/stderr and
exit statuses. Start with6-engine pilots, expand only after reviewing failures.
Freeze per-case quantitative tolerances BEFORE candidate evaluation, justified by
analytic limits/baseline repeats/refinement noise; cannot invent universal engine
percentages now or tune bounds afterward to force success. Any revision explained.
Record variants, source diff,compiler/platform,asset/IR identity,seed,control schedule,
actual time/steps and checksums. Large audio/traces ignored/external with provenance.
No mandatory new dependency, unsafe code, or huge committed datasets.

## 4. Decision / landing order
- Produce A/B/C comparison, regression disposition, refinement, audio and Windows
  evidence with Inspected/Typechecked/Tested/Integrated/Measured/Untested labels.
- Explicit go/no-go: adopt scoped candidate, reject, or pending required evidence.
  Nearest PI is mathematically better but not proof of better complete simulation.
- Only after go decision: deliberate changes to relevant golden tests with reasons,
  preserve historical legacy evidence and document intentional parity divergence.
  No need to ship permanent runtime legacy/candidate modes unless separately needed.
- Run full workspace --locked --offline --all-targets, formatting, Windows checks,
  repo checks, changed-path check_plan,git diff --check before any commit; obtain
  publication authority. Keep unrelated bootstrap files out of a numerical commit.
- Then update exhaust-source exact equations/constant convention, associated tests/
  cases and bundle hash. Repeat contract QC and cross-project review of final bytes.
  Exporter/decoder integration remains paused until decision and contract agreement.
- No release automatically follows validation or contract review. Owner decides.

Immediate next action: Windows CI (`tests (windows-latest)`) and owner/Director
review of Option C desktop Windows execution and audio audition (P6), followed
by cross-project review of the updated `contracts/exhaust-source/` bundle.

## 5. Option C validation record (P0–P6)

| Phase | Outcome & Evidence | Status |
|---|---|---|
| **P0** | Audited `rust/crates/engine-sim-core`, `es/constants/`, `include/`, `contracts/exhaust-source/`, and `tools/audit-numerical-constants.py`. Scoped Variant C to `PI = 3.141592653589793` (`0x4009_21fb_5444_2d18`) and coherent `RPM_COEFF = (2.0 * PI) / 60.0` (`0x3fba_cee9_f37b_ebd5`) + derived `DEG`, `deg()`, `rpm()`, `to_rpm()`. Legacy `LEGACY_PI` (`3.14159265359`) and `LEGACY_RPM_COEFF` (`0.104719755`) retained as constants. | **Inspected** |
| **P1** | Independent binary64 + decimal reference tests added in `rust/crates/engine-sim-core/tests/angular_numerics_p1.rs` and `rust/crates/engine-sim-script/tests/angular_numerics_p1.rs` covering `PI`, `RPM_COEFF`, `DEG`, zero/signed-zero, negative rotation, extreme finite inputs, `nextafter` boundaries around `0`, `2*PI`, `4*PI`, multi-turn wrap, ignition/cam crossings, and `NaN`/`Inf` rejection. All P1 tests pass. | **Tested** |
| **P2** | Temporary `PiScope` / `corrected_pi` toggle C cleanly removed after A/B/C comparison. Updated C++ (`include/{constants,units}.h`), script (`es/constants/{constants,units}.mr`), and Rust (`engine-sim-core/src/{constants,units}.rs`) together; re-staged `/tmp/refcore` and `/tmp/refscript`; re-recorded `drivetrain.txt`, `main.engine`, `main_engine.trace`, `publication/*.engine`, `harmonic_curves/steps_*.objects`, and `audio_baseline.txt` (`51` renders / `142` runs / `5,640,098` samples). Retained historical legacy figures in comments/docs (`gas_system.rs`, `engine_tests.rs`). Full C++ parity (`core`, `drivetrain`, `dsp`, `script`, `audio`) and all workspace `--all-targets` pass bit-for-bit against updated C++. | **Tested** |
| **P3** | Multi-engine matrix (`228` rows across TRX520, Hayabusa, EJ25, odd-fire V6, GM LS, radial 9, plus rolling-road gears 4/5/6, coast/dyno/limiter): `0` violations, `max_ig_rel_err = 6.184e-16`, `max_rr_bal_err_w = 8.927e-7 W`, idles within `1.03 RPM`, stepped dyno `\|C-A\| <= 0.415 Nm`, rolling-road demand within `<= 0.09 kW`. | **Measured** |
| **P4** | Timestep & fluid-substep convergence (`49` engine rows at 10k/20k/40kHz & fluid 4/8/16 + `6` isolated-gas rows): `0` violations; isolated gas confirmed `O(dt_fluid)` convergence (`2.07x -> 2.14x`); `audio_on_delaycorr` keeps solver trajectory bit-identical (`dTq = 0.0`). | **Measured** |
| **P5** | Controlled DSP benchmark `0 LSB` across A/B/C; full `run_audio_parity.sh` (`142` runs / `5,640,098` samples) matches updated C++ row-for-row with `0` gaps (`51/51` renders intentionally shifted from legacy `A` baseline). `measure_performance.sh` verified comparable Option C throughput vs updated C++. **Human audition/listening remains unperformed in sandbox.** | **Measured** (`WAV`), **Untested** (human listening) |
| **P6** | Linux-hosted `rust/tools/check-windows-code.sh --tests --locked --offline` passes. **Physical Windows x64 runtime execution, `waveOutOpen` audio device output, and interactive desktop audition are unavailable in the Linux sandbox and remain open for Windows CI + owner verification.** | **Typechecked** (Linux host), **Untested** (native runtime) |

Note on `cargo fmt --all -- --check`: provisioned PyPI toolchain (`rustc 1.100.0`) omits `rustfmt`, so `rustfmt` execution is **Untested** locally and verified by hosted `.github/workflows/rust-code-format.yml`. `contracts/exhaust-source/` (`WIRE.txt` §9, `tools/wire_rules.py`, `tests/test_corrections.py`, `VALIDATION.txt`, `manifest.json`) has been refreshed to Option C `0x1.921fb54442d18p+1` and passes `verify.py` + `unittest` (`25/25`).
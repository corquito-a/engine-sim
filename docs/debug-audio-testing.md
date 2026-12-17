# Debug dropdown, FPS and Windows test package — stackable experiments

> Current candidate update: corrected delay timing is now the default and B is
> selected. Deselect B and restart only to compare legacy timing. Earlier
> release-specific descriptions below are historical. See
> [numerical migration results](numerical-migration/comparison-report.md).

## Live browser transport

The old recorded-profile browser review has been replaced by a live Rust bridge.
See [live preview README](../rust/tools/live-debug-preview/README.md) for commands,
controls and validation. The Debug button underneath ENGINE SIM operates the actual panel and live simulator;
the extra browser toolbar has been removed.

## Current native UI (supersedes the earlier A/B popup)

**DEBUG** is underneath ENGINE SIM at the upper left. Opening it drops a panel over the upper-left
portion of the existing screen. **Nothing moves or resizes**: native instruments,
telemetry, keyboard help, scroll positions and pointer coordinates are unchanged.
The panel captures clicks/wheel events within its bounds so underlying controls
cannot be accidentally activated. Other controls retain their original behavior.
Closing the dropdown reveals the same underlying layout and retains selections.

The live browser page now presents the original 1280×800 F1 arrangement, without
the added browser toolbar or forced compact/stacked 960×600 layout. It remains a
live Rust simulation/audio stream, not recordings. Native ignition and starter
mouse positions were separately tested at idle throttle: the engine continued
running at approximately 785 RPM after releasing the starter.

The panel contains a delay-timing comparison checkbox (B selected by default):

- **B — delay uses simulation frequency.** Corrects the exhaust delay's sample
  count while retaining the existing 343 m/s acoustic model.

(The former **C — corrected core PI (PI-only)** experiment toggle has been retired
following Option C adoption: nearest binary64 π (`3.141592653589793`), derived
`(2*π)/60` RPM, and coherent `deg` are permanently active across core, scripts,
and matched C++ headers.)

Select or deselect B (`Apply & restart` is required before changes take effect).
**Select all** and **Select none** modify the pending selection. Nothing changes
in the running engine until **Apply & restart** is clicked. Applied B state
and pending-change status are displayed separately. The native application
prepares a complete replacement first; a failed rebuild retains the old engine
and applied profile and reports the error. A successful apply resets engine,
history and audio state to ignition off, neutral, released starter and no dyno.
This restart is intentional for reproducible initialized-state comparisons.

Dyno run controls remain in their existing location. Only implemented, testable
experiments are exposed; additional options should follow the same independent
selection/staged-apply pattern, not a mutually exclusive mode selector.

## Numerical isolation (historical note)

Prior to Option C adoption, legacy constants (`3.14159265359` and `0.104719755`)
were the default and a thread-local `PiScope` isolated the opt-in PI-only
experiment. Option C permanently promotes nearest-`f64` π and `(2*π)/60` RPM
to compile-time constants (`constants::PI`, `constants::RPM_COEFF`, `units::DEG`)
across `engine-sim-core`, `es/constants/`, and `include/`, removing runtime
`PiScope` / `corrected_pi` switching while preserving `LEGACY_PI` and
`LEGACY_RPM_COEFF` constants and historical test records for provenance.

## Validation

Current local results:

- **100 core all-target tests pass**, including SI-prefix tests, three opt-in
  delay tests, and scope restoration (including unwinding).
- **168 shell all-target tests pass**: 137 library, 10 binary, 9 controls,
  12 visuals. Panel tests cover independent combinations, pending versus applied
  state, Select all/none, one-shot apply, no repeat toggles on held pointer, and
  button access at 640×480, 1280×800 and 3840×2160. An exact pixel test
  confirms all pixels outside the dropdown/button bounds are unchanged by opening
  Debug; no dashboard displacement or click-coordinate translation remains.
- **130 script library tests pass.**
- Windows-only application code passes the repository's Linux-hosted Windows
  typecheck, hosted Windows CI (`tests (windows-latest)`), and the `v0.3.0`
  Windows x64 `Shell release` runner checks (`49104051996`). Physical audio
  hardware (`waveOutOpen`) and desktop listening remain outside headless CI
  runners, which have no sound device.
- Native captures produced at 640×480, 1280×800 and 3840×2160 for all four
  combinations, panel open and closed. 640/1280 open captures inspected.
- Legacy 20,000-step TRX trace remains byte-identical to the saved pre-experiment
  output. Legacy EJ25 five-second CSV/WAV remain byte-identical too.
- The new C-only EJ25 CSV **and WAV** are byte-identical to the saved earlier
  experiment that temporarily replaced the compiled PI constant. This is an
  independent check that the scoped mode reproduces that experiment, not merely
  a changed checkbox label.
- All four EJ25 combinations render 220,922 PCM samples. B leaves the entire
  corresponding telemetry CSV unchanged: baseline versus B, and C versus B+C.
- C and B+C synchronous versus asynchronous rendering produce identical PCM
  within each profile, checking worker propagation.
- Documentation/plan checks and `git diff --check` pass. Rustfmt/Clippy are not
  available in the provisioned toolchain; no claim of those gates passing.

An existing projection test now exercises `draw_content` specifically so its
exact scaled-instrument comparison remains intact; the new client-pixel Debug
chrome is tested separately. No physics golden or numerical tolerance was
relaxed to accommodate C. The known C++-pinned ram-effect golden remains a
baseline-only test; its earlier C-mode discrepancy still needs classification
before any permanent migration.

In the initial prototype pass before PR `#157`, no unsafe code was added and
no version bump or push had been performed yet; `v0.3.0` (`96ffa94`) and PR
`#158` (`757b2dc`) subsequently landed on `master` (see below). There is no
sound-quality/realism claim from the changed PCM.

## Reproduce (repository root, provisioned POSIX environment)

```sh
source .toolchain/env.sh
cd rust
cargo test --locked --offline -p engine-sim-core --all-targets
cargo test --locked --offline -p engine-sim-shell --all-targets
cargo test --locked --offline -p engine-sim-script --lib
cargo build --release --locked --offline -p engine-sim-shell --example debug_audio_probe
cargo build --release --locked --offline -p engine-sim-core --example core_trace
cd ..
timeout 90s rust/target/release/examples/debug_audio_probe
timeout 25s rust/target/release/examples/core_trace 20000 > build/debug-delay/core.csv
rust/tools/check-windows-code.sh
```

Files were historically named `legacy`, `corrected` (B), `C`, and `BC`.
Following Option C adoption (`PiScope` / `corrected_pi` toggle C removed),
`debug_audio_probe` writes `default` (Option C baseline) and `B`
(Option C + B delay rate), and checks sync vs async PCM on each profile.
For interactive Linux-hosted review, the live Rust bridge (`rust/tools/live-debug-preview/README.md`)
drives the real Debug panel and live simulator directly. Hosted Windows
release/CI checks verify compilation, offscreen/GDI window creation, and
controls, while physical sound-card playback and interactive desktop listening
remain user-hardware checks.

## Investigation items still open

AFR reporting is not a one-literal correction: intake reporting uses an
oxygen/0.21 formula and octane mass, while injection uses a 25% oxygen mixture.
Exhaust inert gas also includes combustion products. See the
[active numerical investigation](active-numerical-investigation.md). No AFR
behavior is changed by B or C.

The expanded flow diagnostic's 63 choked/unchoked/reversal checks passed with
maximum relative discrepancy 1.473251039222e-14. That validates those internal
ideal-gas cases, not physical flowbench calibration or the choice of SCFM and
manometer standards. Finite-timestep convergence, wider engine coverage,
acoustic review, physical Windows validation and the final numerical go/no-go
remain outstanding. Exhaust integration remains paused.


## FPS and Windows 0.3.0 test packaging

FPS is at the upper right, measured from completed display frames per wall-clock
second over half-second windows, not the configured 60-Hz target or engine Hz.
The counter starts at -- until sufficient time has elapsed. A deterministic
clock test checks 60 and 30 FPS against known frame completion times.

The release build bumps the shell feature version to `0.3.0` and was tagged
and published as `engine-sim-shell v0.3.0` (`2026-12-13T11:33:13Z`) from merged
PR `#157` (`96ffa94b810f75c45a119d2e1db4eae6390cc191`). `Shell release` run
`49104051996` (`windows-latest`, `success`) built `engine-sim-shell.exe`
(`0.3.0 (windows-x86_64)`), passed `exhaust_delay` and `engine-sim-shell --lib`,
passed the tag/version check, packaged assets/script library/PDBs/README, and
recorded the following runner checks:

- `--selftest`: `renderer ok` (`1280x800` frame, checksum `0x65795e487a13b9a3`),
  `window ok` (opened, one frame drawn, client area `1028x749`), and
  `sound FAILED` (`waveOutOpen failed with 2 (no audio device?)` — expected on
  the audio-device-free GitHub Actions `windows-latest` runner).
- `--controls`: `849 rpm` (cranked, then idle), `6438 rpm` (cranked, then
  `0.25` throttle), and `6835 rpm` (cranked, then wide open).

Because hosted `windows-latest` runners have no physical speaker or display,
audible playback and desktop graphics remain physical-machine observations.

A recovered rustfmt 1.11.0 (from the separately pinned toolchain-cache commit
1aa885df2a1bea85380cff4a37520b22b21e6aa2, Rust 1.100.1 payload) formatted the
changed files locally. The compilation toolchain remains the repository's
1.100.0 pin; its hosted formatting gate remains authoritative.

## Windows feedback follow-up (included in v0.3.0)

- Shell Q/W/E/R targets are now 5/25/50/100 percent; the historical app
  binding table remains unchanged for reference/parity callers.
- Throttle numbers use integer percent. Exhaust-flow and absolute manifold
  pressure numbers use a trailing 0.1 simulated-second time-weighted mean
  (right-endpoint samples, partial window at startup). Physics and raw traces
  remain untouched. The live preview now forwards Q and E as well as W/R.
- Space retains the last throttle target when no throttle preset is held and
  slows clutch engagement. It does not change throttle smoothing or act as a brake.
- User reported no noticeable sound difference on the prior test build: audible
  improvement remains unestablished. No sound elements were removed or changed in
  this follow-up.
- Earlier dyno report remains unresolved from logs alone. A bounded 960-frame
  EJ25 rolling-road probe completed through sixth gear with nonzero crank and
  wheel power; that does not reproduce or dismiss a physical desktop failure.
  Need switch/load/graph symptom and selected gear if reproduced on `v0.3.0+`.
  Neutral and an open clutch disconnect the engine from roller load/capture.

### Additional display/capture feedback

- Removed scientific notation for sub-resolution numerical residuals: values
  below half the displayed decimal unit round to unsigned zero. Nonfinite
  values still show missing data; raw readouts, traces and physics stay intact.
- Readout now carries the existing ignition rev-limit timer state. Dyno capture
  freezes before recording the first observed active-limiter sample and labels
  the run STOPPED AT LIMITER. It remains latched across limiter cycling, gear
  changes and dyno toggles until NEW RUN or CLEAR. This stops recording only;
  it does not shut the engine down or release the rolling-road load.
- Selected runs display peak crank torque and power, each with its own RPM,
  respecting metric/imperial units. Full-run peaks survive bounded curve-point
  eviction and are independent of which run is currently being captured.
- Shell all-target tests pass, including limiter latching/rearming, retained
  peaks and tiny-number presentation. These changes landed in PR `#157`
  (`96ffa94`) and shipped in the published `v0.3.0` Windows artifact (`49104051996`).

### Light dyno run-sheet smoothing

Dyno sweep curves (crank torque, crank power and wheel power) now use a single
three-point 25/50/25 display-only pass. RPM coordinates and endpoints stay exact;
repeated RPM and reversal boundaries are not blended, and hold scatter is not
smoothed. Each run is processed independently. Captured points, raw peak values
and their associated RPM, physics and audio remain unchanged. Shell library
suite passes (`140` tests), including smoothing/boundary preservation; landed in
PR `#157` (`96ffa94`) and shipped in `v0.3.0` (`49104051996`).

## Post-v0.3.0 status (PR #158 / master `757b2dc`)

- PR `#158` (`9915945` -> merged into `master` at `757b2dc` on
  `2026-12-14T05:59:43Z`) updated `win32.rs` (`pump_shared` / `WM_TIMER` modal
  move/resize handling and fake-boundary lifecycle tests), `engine-sim-play` CLI/recorder
  edge cases, script/core checks, and vendored `libm 0.2.16`.
- All CI checks passed on PR `#158` (`49179285400`, `2026-12-13T23:55:52Z`) and
  post-merge `master` (`49223562177`, `2026-12-14T06:03:49Z`): `tests
  (windows-latest)` (including PowerShell 5.1/7 and Python validation harness
  regression tests plus full Rust Windows tests), `tests (ubuntu-latest)`, and
  `parity gates (ubuntu)`.
- `757b2dc` has not yet been re-tagged into a `Shell release` zip newer than
  `v0.3.0` (`96ffa94`); any future numerical migration still includes
  `docs/angular-numerics-validation-plan.md` P6 desktop verification before
  adoption.

## Option C angular numerics adoption update

Following P0–P5 validation (`docs/angular-numerics-validation-plan.md`), Option C
(nearest IEEE-754 `f64` π = `3.141592653589793` and coherent
`RPM_COEFF = (2.0 * PI) / 60.0`) was adopted across `engine-sim-core`,
`es/constants/`, and C++ `include/`:

- The temporary `PiScope` / `corrected_pi` runtime toggle and UI checkbox C
  were removed from `simulator.rs`, `audio.rs`, `debug_panel.rs`,
  `engine_loader.rs`, `telemetry.rs`, `dashboard.rs`, `schematic.rs`, `main.rs`,
  `RUNNING.txt`, `debug_audio_probe.rs`, `live_debug_bridge.rs`, and
  `rust/tools/live-debug-preview/`.
- Experiment `B` (`corrected_exhaust_delay` — configured simulation frequency
  instead of hardcoded `10000.0` Hz on exhaust delay initialization) remains intact
  as the single opt-in Debug experiment (`legacy` vs `corrected`).
- Native Windows x64 runtime execution and physical speaker listening remain
  `Untested` in the Linux sandbox (Windows shell/tests pass Linux-hosted
  `check-windows-code.sh --tests`).

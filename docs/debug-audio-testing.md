# Debug dropdown, FPS and Windows test package — stackable experiments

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

The panel contains independent checkboxes:

- **B — delay uses simulation frequency.** Corrects the exhaust delay's sample
  count while retaining the existing 343 m/s acoustic model.
- **C — corrected core PI (PI-only).** Uses nearest-f64 π for core calculations
  and script-native geometry generation, rebuilding initialized geometry/DSP.
  It deliberately retains script-authored angle literals and the separate
  legacy RPM coefficient, matching the previous PI-only experiment. This is
  not the proposed future coherent PI+RPM migration.

Select neither for the legacy baseline, either individually, or both together.
**Select all** and **Select none** modify the pending selection. Nothing changes
in the running engine until **Apply & restart** is clicked. Applied B/C state
and pending-change status are displayed separately. The native application
prepares a complete replacement first; a failed rebuild retains the old engine
and applied profile and reports the error. A successful apply resets engine,
history and audio state to ignition off, neutral, released starter and no dyno.
This restart is intentional for reproducible initialized-state comparisons.

Dyno run controls remain in their existing location. Only implemented, testable
experiments are exposed; additional options should follow the same independent
selection/staged-apply pattern, not a mutually exclusive mode selector.

## Numerical isolation

Legacy constants remain the default. A safe thread-local PI scope chooses the
operational value during construction and individual simulator calls. Each
simulator captures its own PI convention; nested scopes restore the previous
one, including on unwinding. Guards are not Send. Audio jobs carry the PI
convention explicitly to the rendering worker. No process-global mutable
numerical setting or unsafe code was introduced.

The immutable legacy `PI` and `DEG` constants remain available for compatibility.
Code using lower-level core objects directly, outside a simulator boundary,
should enter the intended `PiScope` explicitly. Native frame-level readouts and
engine preparation do so. No API silently changes all simulators on a thread.
The experiment is opt-in, not approval of a permanent numerical migration.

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
  typecheck. Physical Windows x64 window/audio testing is still pending.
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

No unsafe code was added, no release/version bump, commit or push was performed.
There is no sound-quality/realism claim from the changed PCM.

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

The capture example runs fixed five-second profiles, writes only into ignored
`build/debug-delay/`, and additionally checks async PCM for the C profiles.
Files are named `legacy`, `corrected` (B), `C`, and `BC`. The transient browser
review page selects native renderer captures and prerecorded audio; it is not
the native simulator running in the browser. The live checkboxes and engine
restart must still be exercised on physical Windows before native validation
can be declared complete.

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

The test build increments the shell feature version to 0.3.0, without tagging
or publishing a release. The existing Windows artifact workflow builds the
executable, runs targeted numerical/UI tests, renderer/window/audio smoke
checks, and its three startup/throttle control scenarios, then packages assets,
script library, diagnostics, PDBs and usage instructions. Physical Windows
playback/graphics validation is still required even if hosted checks pass.

A recovered rustfmt 1.11.0 (from the separately pinned toolchain-cache commit
1aa885df2a1bea85380cff4a37520b22b21e6aa2, Rust 1.100.1 payload) formatted the
changed files locally. The compilation toolchain remains the repository's
1.100.0 pin; its hosted formatting gate remains authoritative.

## Windows feedback follow-up (not yet repackaged)

- Shell Q/W/E/R targets are now 5/25/50/100 percent; the historical app
  binding table remains unchanged for reference/parity callers.
- Throttle numbers use integer percent. Exhaust-flow and absolute manifold
  pressure numbers use a trailing 0.1 simulated-second time-weighted mean
  (right-endpoint samples, partial window at startup). Physics and raw traces
  remain untouched. The live preview now forwards Q and E as well as W/R.
- Space retains the last throttle target when no throttle preset is held and
  slows clutch engagement. It does not change throttle smoothing or act as a brake.
- User reported no noticeable sound difference: audible improvement remains
  unestablished. No sound elements were removed or changed in this follow-up.
- Dyno report remains unresolved. A bounded 960-frame EJ25 rolling-road probe
  completed through sixth gear with nonzero crank and wheel power; that does
  not reproduce or dismiss the physical Windows failure. Need switch/load/graph
  symptom and selected gear before claiming a fix. Neutral and an open clutch
  disconnect the engine from roller load/capture.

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
  peaks and tiny-number presentation. These changes are local and have not
  been physically Windows-tested or included in a refreshed Windows artifact.

### Light dyno run-sheet smoothing

Dyno sweep curves (crank torque, crank power and wheel power) now use a single
three-point 25/50/25 display-only pass. RPM coordinates and endpoints stay exact;
repeated RPM and reversal boundaries are not blended, and hold scatter is not
smoothed. Each run is processed independently. Captured points, raw peak values
and their associated RPM, physics and audio remain unchanged. Shell library
suite passes (140 tests), including smoothing/boundary preservation. Not yet in
a refreshed Windows artifact.

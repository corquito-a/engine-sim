# Implementation plan: CI, drivetrain breadth, and the shell

This turns [`next-steps.md`](next-steps.md) into work items: what changes, in which
file, how it is verified, and what "done" means. Order: CI first (it makes
everything after it checkable), then the drivetrain, then the shell's decidable
half.

Effort figures are working sessions on a 2-vCPU box, not calendar days; the
verification commands are the same ones a contributor would run.

## 0. Corrections found while planning

Five things in the options paper were wrong or undersold once the code was
re-read. They change the plan, so they come first.

| # | what I assumed | what is true | effect |
|---|---|---|---|
| C1 | the shell needs a *settings file* ported | `ApplicationSettings` is produced by the **script** (`set_application_settings` → `objects.rs`, already compared by the `SETTINGS` gate for all 40 scripts). There is no settings file in this repo; persistence, if any, lives in `delta-studio` (a submodule, not checked out). | 2a shrinks to `configure()`'s pure effects — `srgbiToLinear` colour conversion plus the unit strings — and the input table. Small, and no new format to invent. |
| C2 | driving all 20 engines costs 3–5 minutes | a frame is ~30 µs and 0.5 s of engine time is `frequency / 2` frames; summed over the corpus that is ~160 k frames ≈ **20 s** for both sides together | the all-20 sweep is cheap enough to be unconditional |
| C3 | a reduced field set is what makes breadth affordable | the cost is simulation, not the diff (764 k lines ≈ 30 MB is written and diffed in ~0.3 s) | field reduction is a *readability* option, not a prerequisite; buy breadth with the engine-time rule instead |
| C4 | `DRIVEN` traces a running engine | it runs 20 000 frames = 1.0 s at `main.mr`'s 20 kHz, and releases the starter at *exactly* 1.0 s — the last frame. The engine does fire (first `chamber_lit` at frame 4 649) and reaches 4 567 rpm, but it is overpowering a connected starter, never running free of one | `DRIVEN`'s recipe needs a starter release it can actually reach, not just a new frame count |
| C5 | the parity script would run in CI as-is | `run_script_parity.sh` prepends `PATH=/tmp/rust-toolchain/bin` unconditionally and takes no gate filter | two small edits before CI can use it (Phase 0) |

Everything else in `next-steps.md` stands.

**Item 4 (performance) is investigated separately**:
[`performance-investigation.md`](performance-investigation.md) (the profile) and
[`performance-options.md`](performance-options.md) (the contested menu). Five of
its findings have **landed** before Phase 1, because every phase
below runs the front end and the audio path many times:

* `55b0983` — the expansion memo is bucketed by a context chain hash. `radial_9`'s
  front end went from 4 115 ms to **747 ms**; the gate suite from **350 s to 280 s**.
* `80e79e7` — one chamber volume per timestep instead of nine reads.
* `0ea3870` — two samples per pass on the mono convolution path: **−14.3%** of a
  `main.mr` frame, **−28.9%** of a `trx520` frame.
* `fa70a7a` — two samples of *each* channel per pass on the stereo path: −11% to
  −15% of a stereo frame.
* `34089c2` — the graph's nodes bucketed by structure: `build_graph` 3.3× faster,
  −37% of the front end.

All five are bit-identical on every check available (the 13 oracle gates included)
and none touches a formula. **The cost table below was measured before them**, so
Phase 0's estimates are pessimistic by ~20% on anything that starts the front end;
re-measure rather than re-estimate when the phase is picked up. The rest of the
investigation's list (O5 `build_graph`, O2b the stereo layout) is measurement work,
not code, and can wait.

---

## Phase 0 — make the suite programmable (½ session)

**Goal:** the gate suite can be *asked a subset of questions*, and it runs
wherever a compiler and a device-free shell exist. Nothing in CI is possible
before this.

### Tasks

1. **`run_script_parity.sh`: gate filter.** Wrap each gate block in a function
   named for its label — `gate_ir`, `gate_run`, `gate_driven`, `gate_drive`,
   `gate_running`, `gate_graph`, `gate_values`, `gate_objects`, `gate_engine`,
   `gate_optimize`, `gate_wave`, `gate_engines`, `gate_execute` — and drive them
   from a list:
   ```bash
   ONLY="${ONLY:-}"                     # e.g. --only DRIVE,RUNNING
   want() { [ -z "$ONLY" ] || [[ ",$ONLY," == *",$1,"* ]]; }
   for gate in IR RUN DRIVEN DRIVE RUNNING GRAPH VALUES OBJECTS ENGINE OPTIMIZE WAVE ENGINES EXECUTE; do
       want "$gate" && "gate_${gate,,}"
   done
   ```
   Keep the printed lines byte-identical so existing logs stay comparable, and add
   `--list` printing the labels. **Acceptance:** `--only EXECUTE` runs one gate in
   under 2 s; a full run produces the same output as today.
2. **Toolchain discovery instead of assumption.** `[ -d /tmp/rust-toolchain/bin ] &&
   export PATH="/tmp/rust-toolchain/bin:$PATH"`, and the same for the reference
   prefix (`REF_SCRIPT` — already overridable). **Acceptance:** the script runs
   with a system toolchain in `PATH` and no `/tmp/rust-toolchain`.
3. **`rust/rust-toolchain.toml`** pinning `1.88.0` (the version every number in
   these documents was measured with). Harmless for the sandbox's hand-built
   toolchain, authoritative for rustup users and CI.
4. **`engine_frames <script> <seconds>` helper**, lifted from `RUNNING`'s inline
   `graph_dump --engine` + python decode, so `DRIVE`, `DRIVEN` and `RUNNING` all
   ask in seconds. (The decode is a hex-float; python3 is already a dependency of
   the harness, so it stays a one-liner.)
5. **`docs/testing-strategy.md`**: one paragraph on why the suite is partitionable
   (PRs run what they touch; `master` runs everything) — the same argument as
   "a measurement needs the same proof as a gate".

**Risk:** refactoring 13 sequential blocks into functions can silently change
`set -euo pipefail` behaviour (a failing gate inside a function still exits the
script — verify with an intentionally broken gate). Mitigation: after the
refactor, run the suite once and diff the output against a captured baseline.

---

## Phase 1 — CI (½ session)

**Goal:** two required checks, split by the question they answer, not by their
runtime.

### Tasks

1. **`.github/workflows/rust.yml`**, three jobs:
   - `tests` — `ubuntu-latest`, `actions/checkout@v4`,
     `Swatinem/rust-cache@v2`, `cargo test --release --all-targets`. No
     submodules, no `g++`.
   - `tests-windows` — same on `windows-latest`. This is a **discovery** step: no
     crate contains any platform-specific code (`grep -rn "cfg(target_os\|cfg(unix\|cfg(windows"`
     in `rust/crates` returns nothing), so it should pass; if it does not, the
     failure is worth knowing and the job lands as advisory with the failure
     quoted in the PR.
   - `parity` — `ubuntu-latest`, `git submodule update --init --recursive
     dependencies/submodules/piranha` (10 s, 2 MB), cache `/tmp/refscript` keyed on
     `git rev-parse HEAD:dependencies/submodules/piranha` + toolchain version,
     then `bash rust/tools/parity/run_script_parity.sh`. Required for merge.
2. **Publish measurements as job summaries**: the parity job writes the gate
   lines (`PASS: 20 engines, every checkpoint identical; 13 of them catch …`) into
   `$GITHUB_STEP_SUMMARY`, so the numbers are visible on the PR rather than in a
   log nobody opens.
3. **Nightly cold run** (`schedule: cron`) of `parity` with the caches disabled, so
   the staging path cannot rot behind a warm cache.
4. **Fixture visibility, not enforcement**: a step that prints `git diff --stat`
   for `tools/parity/**` and `crates/*/fixtures/**`. Enforcement is unnecessary
   because the live gates compare against the *oracle*, not the fixtures — a
   re-recorded fixture cannot make `parity` pass. Write that invariant down in
   `docs/testing-strategy.md`; it is the reason fixture-only CI was rejected.
5. **`measure_performance.sh` nightly, reporting only** (no threshold), so the
   real-time factor has a history; a wall clock on a shared runner is not a gate.
6. **README badge + a "how CI is split" paragraph** in `rust/README.md`.

**Verification:** open a throwaway PR with a deliberate one-line change to
`values.rs`; `tests` must go red in ~4 min, `parity` in ~10 min. Remove it.

**Acceptance:** `tests` and `parity` required and green on `master`; cold `parity`
≤ 12 min, warm ≤ 8 min; nightly green.

**Risk:** the Windows job could arrive red. Mitigation: it is scoped as discovery,
and the PR either fixes it or parks it explicitly — no silent `continue-on-error`.

---

## Phase 2 — drivetrain (1–2 sessions)

**Goal:** the drivetrain's *formulas* get a harness that can reach corners no
script reaches, and the *parameters* of all 20 assets get driven once each, for
about 20 s of suite time.

### 2.1 The recipe fix (first, because every other number depends on it)

- `DRIVE` and `DRIVEN` take **seconds**: `frames=$(engine_frames "$script" 2.0)`,
  and the starter is released at `0.25 × seconds` rather than 1.0 s (C4 makes this
  necessary: at 20 kHz a 1.0 s release is the last frame of the run).
- Update the three documents that quote the old numbers (`rust/README.md`,
  `docs/mr-interpreter-plan.md` §8.7/§8.8, `docs/testing-strategy.md`), and state
  the window in the gate's own output: `PASS: … , 2.00 s of engine time`.
- `tests/run_tests.rs` and `fixtures/main_engine.trace` are a *separate* 400-frame
  recording and are unaffected.

**Acceptance:** `DRIVEN` reports a starter release it reaches; the trace shows the
engine running free after it; both sides still identical.

### 2.2 Unit-level drivetrain parity (the new instrument)

Where the bugs will be: the classes, not the wiring.

- New oracle mode `drivetrain_reference.cpp` (mirrors `core_reference.cpp`'s
  shape): build `Vehicle`, `Transmission`, `Dyno`, `StarterMotor`,
  `TransmissionClutch` on `atg_scs`, drive a table of cases, print one row per
  step with the five fields that carry the drivetrain's behaviour
  (`crank_omega`, `wheel_omega`, `vehicle_speed`, `clutch_torque`, `dyno_torque`).
- New Rust example `drivetrain_trace.rs` emitting the same rows from
  `engine-sim-core`'s classes directly — no script, no engine.
- Cases (a table in both, generated from the same source of truth so they cannot
  drift): gear 1–6 and neutral and reverse × clutch pressure 0, 0.25, 0.5, 1.0 ×
  vehicle mass 500/1200/2500 kg × diff 2.7/3.9/4.8 × imposed crank speed
  0/500/3 000/7 000 rpm, plus the corners: locked clutch at zero speed, dyno hold
  at its min and max speed, and a shift while the clutch is engaged.
- Gate `DRIVETRAIN` in the suite (one comparison of the whole table, a few seconds)
  plus `tests/drivetrain_parity.rs` holding a recorded fixture so it also runs
  without the oracle.

**Landed**: `tools/parity/run_drivetrain_parity.sh` (the gate, in the `gates`
job), `tools/parity/drivetrain_reference.cpp` (the oracle half),
`crates/engine-sim-core/examples/drivetrain_dump.rs` and
`tests/drivetrain_cases.rs` (the table, shared with the test),
`tests/drivetrain_parity.rs` (the replay) and
`tools/parity/values/drivetrain.txt` (the record). 1 012 cases, 2 696 values,
bit-identical, replay 0 ms. The five-field trajectory sketched above is *not*
part of it: the table evaluates each formula at the inputs the solver hands it,
and the time-stepped cases are the follow-up noted in `docs/next-steps.md` §3.5.

**Acceptance:** ≥ 1 000 cases, bit-exact, under a second of wall clock, and it
fails when a single coefficient in `Transmission::apply` is perturbed by 1 ulp.

### 2.3 Drive all 20 assets, cheaply

- New gate `DRIVE_ALL`: for every wrapper, `frames = engine_frames <script> 0.5`,
  `PARITY_GEAR=1 PARITY_CLUTCH=1 PARITY_THROTTLE=1`, compare the full trace
  (C2/C3: ~20 s total, no field filtering needed).
- Keep the three deep 2 s drives exactly as they are — they are what would catch a
  field the sweep does not look at, and they are cheap.
- Report per engine like `RUNNING` does, so a single asset's failure names itself.

**Acceptance:** 20 assets driven, suite ≤ 7 min total, and a deliberately wrong
`diff_ratio` in one asset's wrapper fails only that asset.

---

## Phase 3 — the shell's decidable half (1 session)

**Goal:** everything about `EngineSimApplication` that is not drawing becomes a
gated crate.

### Tasks

1. **New crate `rust/crates/engine-sim-app`** (dependency-free, like the others):
   - `settings.rs` — `ApplicationSettings` exactly as the script writes it, plus
     `configure()`'s derived state: the eleven `srgbiToLinear` colours and the five
     unit strings (C1). `srgbiToLinear` is a 3-line formula; it becomes a unit
     test with values taken from the original.
   - `input.rs` — the key→action table read out of
     `src/engine_sim_application.cpp` (lines ~206–800): `1`–`5` units, `F1`–`F3`,
     `Tab`, `F`, `Insert`, `Escape`, `Return`, `Right` (pause/step), `Space`
     (fine control), `Z/X/C/V/B/N` (gears), `G` (dyno hold), `Q/W/E/R`
     (throttle/starter/ignition per the file). A pure state machine
     `InputState { pressed, held, released } → Action`.
   - `pacing.rs` — the latency controller as its own object: given a frame `dt` and
     the synthesizer's latency target, produce the step count the frame gets
     (the 1.1 / 0.9 steering the CLI already reproduces through
     `Simulator::start_frame`). One function, side-effect free, so it can be
     asserted rather than inferred. *(Landed in `engine-sim-core/src/pacing.rs`,
     not here: see "Landed so far (part 1)" for why.)*
2. **Oracle support** — extend `script_reference` with `--app-state`: run the
   script, then print `configure()`'s outputs (the eleven linear colours, five unit
   strings) so `graph_dump --app-state` can be compared. This is the gate that
   turns "the script wrote settings" into "the application would look like this".
3. **Characterisation tests** for the input table: it has no oracle (the mapping is
   in C++ code, not data), so the test pins the table with the source file and line
   for each row — a transcription test, in the spirit of the earlier
   `butterworth_coefficients_match_the_reference` test. State plainly in the test
   doc comment that this is *not* a parity gate.
4. **Wire the CLI through the new crate** (`--settings` uses `settings.rs`), so the
   shell's state has exactly one definition and the CLI is what proves it.

**Landed so far (part 1).**

* `rust/crates/engine-sim-app` — `settings.rs`: `Configuration::from_settings`,
  which is `configure()` minus the window call, as values: the eleven linear
  colours and the five unit strings. `srgbiToLinear` has to be ported rather than
  called — `ysColor` is in delta-studio, a submodule that is not vendored here —
  so `rust/tools/parity/shell_reference.cpp` transcribes the upstream code
  verbatim, and the port is a **table of 256 `f32` values**: eight bits per
  channel means `inverseGammaSrgb` is only ever asked for `k / 255.0f`, `k` in
  `0..=255`, and the table is the original's answer for every one of them. The
  tests pin the eleven colours of the default settings as raw bit patterns, hash
  all 256 entries, check monotonicity and both endpoints, and give all eleven
  fields distinct values so a copy-paste that reads the wrong member shows up as
  a wrong colour.
* **A finding, from the first CI run:** the formula version of that conversion
  does *not* reproduce the original, and the reason is not sRGB. The C++ ends in
  `::pow(u, 2.4f)`; this workspace's `f32` `powf` (`libm`) returns `0x3f6571ea`
  where the glibc `powf` the C++ calls returns `0x3f6571e9`, for the input that
  pink's red channel uses — one ulp, and enough to change a colour's last bit.
  Nothing in the audio path is affected: every `Maths::powf` there is `f64`, and
  `pow` has its own ported implementation with its own gate. It is **`f32`
  `powf` that has no such gate**, and `maths_bits` does not sample the inputs that
  disagree.
  `rust/crates/engine-sim-app/tests/powf_gap.rs` measures how big that is over the
  shell's domain: **23 of 256 inputs differ, every one by exactly one ulp** — nine
  percent of the curve at byte resolution, first at `k = 17`. The shell sidesteps
  it with the table, which is exact on every platform by construction.
* **That gap is closed.** `f32` `powf` is now the pure-Rust port of ARM
  optimized-routines `powf` (`rust/crates/engine-sim-maths/src/powf.rs`, tables
  generated by `rust/tools/parity/arm-powf/gen_powf_data.py`), the same algorithm
  `pow.rs` came from and the one glibc's `powf` descends from — on this machine
  the vendored C and glibc agree on all 256 of the shell's inputs. The gate is
  `rust/tools/parity/run_powf_parity.sh`: the vendored C at v26.07 against the
  port, 3 876 764 arguments (engine domain, random bit patterns, zeros,
  infinities, NaNs, subnormals, negative bases with odd and even integer
  exponents, the overflow and underflow thresholds themselves), bit for bit. It
  runs in CI, because it is the only place a compiler exists to run it.
  `tests/powf_gap.rs` now pins **0 of 256**. The shell keeps its table: the table
  is the original's answer, and this is one library against one compiler.
* `rust/crates/engine-sim-core/src/pacing.rs` — the latency controller as a
  function: `steps_for_frame(rounded_steps, synthesizer_latency, target)`, with
  the C++'s two casts (including `((0 - 1) * 0.9) as int == 0`, which is why a
  zero-step frame stays at zero). `Simulator::start_frame` calls it, so there is
  one definition, and `frame_steps` in every recorded core trace is the gate that
  the extraction changed nothing.

**Landed so far (part 2).**

* `rust/crates/engine-sim-app/src/input.rs` — the key→action table: 39 reads over
  38 keys, one row each, in source order, with the line it came from and whether
  the C++ reads it with `IsKeyDown` (held), `ProcessKeyDown` (the press edge) or
  `!IsKeyDown` (`Y`, which holds the clutch *engaged* and would be wrong as a
  release edge). `InputState { pressed, held, released }` and `Trigger::fires`
  are the state machine. The test is a **transcription test, not a parity gate**:
  it parses `src/engine_sim_application.cpp` and requires the table to be exactly
  the `(line, key, read)` triples in that file, so a change to either side fails
  it. There is no oracle for this mapping — it is C++ code, not data.
* **`--app-state` on three programs, one definition.** `script_reference
  --app-state` converts the script's settings with a transcription of
  delta-studio's `ysColor`, now shared with `shell_reference.cpp` as
  `rust/tools/parity/yds_color_transcript.h`; `graph_dump --app-state` and
  `engine-sim-cli --app-state` both call `Configuration::from_settings` and print
  `Configuration::app_state_lines`. The `APPSTATE` gate runs inside the existing
  per-script loop in `run_script_parity.sh`, over the same 40 scripts as
  OBJECTS/SETTINGS, and diffs the two.
* The plan called the CLI's flag `--settings`; it is `--app-state`, because what
  it prints is `configure()`'s derived state rather than the settings, and
  because all three programs now spell it the same way.

**Acceptance:** `APPSTATE` gate green for all 40 scripts; the input table test
covers every key the application reads; no new dependency (the two new edges,
`engine-sim-script → engine-sim-app` as a *dev* dependency and
`engine-sim-cli → engine-sim-app`, are workspace-internal).

---

## Phase 4 — a device, not a window (1–2 sessions)

**Goal:** something a person can run and hear, with the untestable part reduced to
one thin adapter.

### Constraints that shape it

- **This sandbox cannot fetch crates** (only GitHub and package registries for
  other ecosystems are reachable), so `cpal` is not available here, and there is
  no audio device in the build environment either. Anything device-shaped must be
  written against a trait, compiled behind a feature, and left deliberately
  unexercised — with that fact recorded, not glossed.

### Tasks

1. **`rust/crates/engine-sim-play`** (may depend on `engine-sim-cli`'s pieces):
   - `Sink` trait: `write(&[i16]) -> usize`, `latency_samples()`, `close()`.
   - `NullSink` — renders as fast as possible; the CI path.
   - `PacedSink` — a real-time clock (sleep-until-next-deadline) feeding `NullSink`;
     this is what makes `--pacing` meaningful in a device-free environment.
   - `AlsaSink` behind `--features alsa`: `extern "C"` declarations for
     `snd_pcm_open/writei/set_params` and `#[link(name = "asound")]`, ~150 lines,
     **untested here** — the plan ships it as opt-in and says so in its doc
     comment, rather than pretending.
   - Keyboard input: a `BTreeMap<char, Action>` driven by stdin (no `termios`
     crate; `stty` via `std::process::Command` where available, raw-mode documented).
2. **Gate `PLAY`**: `engine-sim-play --null-device --seconds 2 --wav out.wav` must
   produce a file byte-identical to `engine-sim-cli --seconds 2 --wav`: the same
   audio through a different front end, which proves the shell's path is the
   simulator and nothing else.
3. **`--pacing` reports**: frames rendered, wall time, real-time factor, dropped
   blocks. Reported, never asserted — the same rule as `measure_performance.sh`.
4. **README section** with a recording-free "how to run it" and the exact limits:
   Linux+ALSA tested or not, Windows absent, GUI absent.

**Landed.**

* **One runner, two front ends.** The bulk of `engine-sim-cli` moved into a library
  (`crates/engine-sim-cli/src/lib.rs`): `Options` and its parser, the engine setup
  (`build`), the frame loop (`simulate`), `Row`/`Run`, `summary`, the CSV writer and
  the wave file. `src/main.rs` is now only the command: parse, decide where the
  samples go, write the files. The loop writes to a trait — `AudioSink { write(&[i16])
  -> usize; latency_samples(); close() }`, which is the plan's `Sink` with one
  definition instead of two — and calls a `Controller` once per frame before
  `start_frame`, so a keyboard can reach the engine without the loop knowing what a
  keyboard is. Both were added for the player, and neither may change a sample: the
  `PLAY` gate is what says so.
* **`rust/crates/engine-sim-play`** — `--null-device` (`NullSink`, as fast as the
  loop will go), `--pacing` (`PacedSink`, sleep-until-deadline over the same sink)
  and `--device` (`AlsaSink`, `--features alsa`, hand-declared `extern "C"`: about
  150 lines including the hardware-parameter dance, `snd_pcm_writei` with
  `snd_pcm_recover` for an underrun, `snd_pcm_delay` for the reported latency, and
  `drain` + `close` on the way out). `ENGINE_SIM_ALSA_DEVICE` picks the device name.
* **The keyboard is `--keys`**: a `BTreeMap<char, Action>` fed by a thread reading
  stdin, with `stty -icanon -echo` (saved by `stty -g`, restored by a `Drop` type).
  The application's own letters — `a`, `s`, `q`, `w`, `e`, `r` — and its held keys
  *latched*, because a terminal gives bytes and bytes have no key-up. `--throttle`,
  `--starter`, `--gear` and `--shift` remain the exact way to set the same things.
* **The ALSA adapter is unverified and says so in its module doc.** It has been
  compiled — `cargo check -p engine-sim-play --features alsa` runs in CI's tests job
  — and never run, because no CI machine has a device. That is the whole of its
  claim, here and in the README.
* **The `PLAY` gate** (`rust/tools/parity/run_play_parity.sh`) renders three scripts
  (`assets/main.mr`, a bike, the nine-cylinder radial) for two seconds each, three
  ways — CLI, null device, paced — and requires `cmp` to agree, byte for byte.
  Pacing is gated too, because "a late block is counted and no sample is lost" is a
  claim only a file comparison can hold. The `pacing,` line must exist; its numbers
  (frames, wall seconds, engine seconds, real-time factor, late blocks, blocks,
  latency) are reported and never asserted.
* **Where to run it** — `rust/README.md` §"Playing it", with the limits stated: no
  Windows or macOS sink, no window, no gauges, and ALSA compiled but never heard.

**Acceptance:** `PLAY` gate green; `engine-sim-play --null-device --seconds 2 --wav`
byte-identical to `engine-sim-cli --wav`; the ALSA path documented as unverified.

---

## Phase 5 — decision point: pixels

Not scheduled. It starts only when Phases 1–4 are merged, and only with an answer
to one question: **is a new minimal front end acceptable, given it is not a port of
the original's UI?**

If yes: `winit` + `egui`, one screen — open a script, throttle, gear, rpm, speed,
start/stop — drawing only values that already come from gated sources, in its own
crate, tested as far as a headless environment allows (frame-graph construction,
state transitions, and a smoke test under `xvfb`).

If no: record the decision in `rust/README.md`'s status table (the ⬜ row becomes
"not ported, and why") and stop. Both are honest; drifting into a half-written
window is not.

**Answered (2026-11-23): yes, and the platform is fixed.** The software must run on
Windows x64 as a program with its own window — a browser is acceptable as a proof of
concept, not as the deliverable. That rules out `winit` + `egui` on the grounds this
tree has refused dependencies everywhere else: it would be a vendored tree of
twenty-odd crates on top of ~2–3 k lines of UI. What is being built instead is
`engine-sim-shell`: a software framebuffer and dashboard that render identically on
any target (so the drawing is testable in CI, where there is no display), and a
device layer of hand-declared `extern "system"` calls to `user32`/`gdi32` for the
window and `winmm` for the sound card — the same trade `engine-sim-play` made for
ALSA, with the difference that Windows always has those libraries. See
[`ui-options.md`](ui-options.md) §3.1, §3.3 and §5.

---

## Order, budget, and the rules that keep it honest

| phase | delivers | suite cost | effort |
|---|---|---|---|
| 0 | a suite that can be asked a subset | 0 | ½ |
| 1 | `tests` + `parity` required; nightly; performance history | 0 | ½ |
| 2 | `DRIVETRAIN` (≥ 1 000 cases), `DRIVE_ALL` (20 assets), a starter release that happens | +25 s | 1–2 |
| 3 | `APPSTATE` gate, input table, pacing object | +5 s | 1 |
| 4 | `engine-sim-play`, `PLAY` gate, a device adapter | +5 s | 1–2 |
| 5 | a window, or a recorded decision | — | ? |

**Rules**

1. One PR per phase, merged only with `tests` and `parity` green.
2. The suite must stay **≤ 7 minutes**. Anything that would push past it is
   partitioned (Phase 0) rather than dropped or hidden behind `--only` on master.
3. A gate added in a phase comes with its recorded fixture, so the Rust-only job
   can still see it.
4. Any re-recorded fixture is re-recorded from the **oracle**, in the same PR, with
   the diff visible.
5. Numbers in documents are corrected in the same PR that changes them — the
   `8 000 frames` episode cost a day and a half of confusion and is the reason this
   rule exists.

## Appendix: first session checklist

- [x] `run_script_parity.sh`: gate functions + `--only` + `--list`; output diffed
      against a captured baseline — byte-identical both sides, 8 m 38 s either
      way. `--only EXECUTE` is 0.5 s of gate inside 6.2 s of wall clock: the
      oracle is rebuilt on every invocation, deliberately, because a cached
      oracle is the one artefact whose staleness would silently change what the
      gates compare (`docs/performance-options.md` makes the same argument).
- [x] `run_script_parity.sh`: toolchain discovery instead of `/tmp` assumption —
      `tools/parity/toolchain.sh`, sourced by every harness, asks
      `bootstrap-toolchain.sh --env` for the prefix *and* the flags.
- [ ] `rust/rust-toolchain.toml` (1.88.0).
- [ ] `engine_frames` helper; `RUNNING` uses it (no behaviour change).
- [ ] `.github/workflows/rust.yml`: `tests`, `tests-windows` (advisory),
      `parity` (required), nightly cold, performance report.
- [ ] Throwaway PR proves the two checks go red for the right reasons; deleted.
- [ ] `rust/README.md` + `docs/testing-strategy.md` describe the split.

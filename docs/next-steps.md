# What is left, contested

Three pieces of work remain — enforcing the gates in CI, the application shell,
and drivetrain breadth. Each is presented as a set of options, each option
contested on its own terms, then a way forward proposed from what the contest
shows. "Outcome" is what you would *get*, not what you would hope for: an option
whose outcome is unverifiable is marked as such however attractive it looks.

Everything below is measured on this sandbox (2 vCPU, `rustc` 1.100.0, `g++ -O2`),
because the whole project's habit is to price things in gates and seconds rather
than in adjectives.

## 0. Where things stand

| fact | number |
|---|---|
| tests | **299** (`cargo test --release --all-targets --locked`, 52 binaries), **8 s** warm, **3 m 44 s** from a target dir holding no build of this tree (2026-11-23, pinned `1.100.0`, the sandbox that wrote this row) |
| parity gates | **14**, full suite **7 m 39 s** (459 s) back to back, 51 `PASS`, on the same sandbox and the same date as the row above (`RUNNING` alone is ~2.5 min, `DRIVE` ~30 s, `DRIVEN` ~30 s, `DRIVE_ALL` ~40 s, `ENGINES` ~40 s); in CI the job is **12 m 14 s** cold (PR #86, `ubuntu-latest`); `--only <GATE>` runs one — `EXECUTE` 6 s, `DRIVEN` 15 s |
| C++ oracle, from scratch | 10 s to clone `piranha`, **45 s** to stage both reference libraries, 5 s to link |
| one drivetrain-sized run | 2 133 ms on the port for 2 s of engine time / 1 616 501 checkpoints; the oracle is about the same again, plus the diff (it was 930 ms for 764 159 while the run was 20 000 frames, §3.4) |
| engine wrappers | 20, all with a `vehicle(...)` and a `transmission(...)` of their own |
| real time | 1.30 x average, slowest asset 1.02 x, setup 0.4–0.7 s (4.0 s for the nine-cylinder radial) — **on the machine that recorded it**. A 2.60 GHz Xeon, same code with the fat-LTO profile: **1.11 x average, slowest 0.88 x** (`radial_9`), setup 0.11–0.41 s after O1/O5a; without fat LTO the same box gives 1.06 x / 0.86 x. See [`toolchain-performance.md`](toolchain-performance.md). The original is 0.75 x average there, so the port still wins every asset, but the absolute figure is a property of the box |
| shell upstream | `engine_sim_application.cpp` 1 136 lines + `ui_*` 842 + `application_settings.h`; assessment §9 prices the Windows/Direct3D glue at ~35 k LOC, not portable |
| CI today | `.github/workflows/rust.yml`, two jobs split by question: `tests` (`cargo test --release --all-targets --locked`, ubuntu **and windows**, toolchain pinned by `rust/rust-toolchain.toml`) and `gates` (`run_script_parity.sh` plus the DSP and core traces, ubuntu). 299 tests pass on the pinned toolchain locally (8 s warm, 3 m 44 s cold, 2026-11-23); the Windows job is the first proof that the port builds where the original lives. `cmake.yml` (the upstream CMake workflow, which never ran in this fork) was removed in step 4 of item 4. Open: the Windows *parity* gate — probed, not landed, §1.4; `run_script_parity.sh` now takes `--only`/`--list`, so a PR can run the gates its diff touches |


Item 4 — faster with zero bit change — has its own file:
[`plan-item4.md`](plan-item4.md). Six ordered steps, a status table at the top,
and a checker (`rust/tools/plan/check_plan.py`, run by the `gates` job) that fails
a pull request which touches a step's code without touching the plan, and any
`done` row whose commit is not on the branch. The plan is the tracker; that script
is what stops it going stale.
---

## 1. Enforcing the gates

Every claim this project makes is produced by scripts that a human runs. That is
the single largest gap: 299 tests and 14 bit-exact gates are worth exactly what
their enforcement is worth, and today that is "whoever remembered".

### 1.1 One job, everything

`cargo test --release --all-targets` then `run_script_parity.sh`, on
`ubuntu-latest`.

- **Pro** — one file, nothing to keep in sync; a red build means a real break; the
  workflow is a faithful copy of the local ritual, so "works on my machine" and
  "works in CI" cannot disagree.
- **Con** — **12 m 14 s** per push for the `gates` job alone (PR #86: cold build,
  staging, 14 gates as the suite stood then; 15 since `DYNO`) and 2 m 43 s for `tests` on top of it. Every commit pays the C++ cost even when it touches nothing but a
  comment; the first thing a contributor sees fail is often *staging*, not their
  change.
- **Risk** — the oracle is the fragile part: it needs the MSVC-isms patched, a
  specific `g++` invocation and the submodules checked out. If it breaks for
  environmental reasons, the job goes red for everything and people learn to
  ignore it within a week.
- **Outcome** — everything enforced, at a latency that discourages pushing often,
  and with a failure signal that mixes "your change is wrong" with "CI needs
  fixing".

### 1.2 Split: fast tests on every push, gates in a second job

Job `rust` (`cargo test`, no submodules, no `g++`) and job `parity` (stage the
reference, run the suite), parallel, `parity` unblocked from `rust`.

- **Pro** — the common regression (a Rust test) is visible in ~4 min including
  build; the two jobs fail for different reasons and the name says which; the
  fast job also works on Windows and macOS, where the oracle does not.
- **Con** — two jobs to maintain, and a duplicated release build unless the target
  cache is shared; contributors must read two check rows.
- **Risk** — the slow job gets treated as optional. That is a social risk, not a
  technical one, and it is exactly how nightly-only gates die.
- **Outcome** — near-total enforcement with a usable signal, provided the slow job
  is required for merge rather than advisory.

### 1.3 Recorded-fixture CI only (no C++ at all)

The `tests/*.rs` files already hold every live gate's *recorded* expectation
(`main_engine.trace`, `.resolved`, `.graph`, `.values`, `.execute`, `.errors`).
Run those in CI and keep the live oracle comparison as a manual ritual.

- **Pro** — minutes, no submodules, no `g++`, no MSVC patches; runs on any OS; the
  recorded files catch a port that drifts *away* from a known-good answer.
- **Con** — it cannot catch a port that drifts *with* its fixtures: re-record from
  a broken build and the CI is green and wrong. It also stops testing the only
  thing that makes the bit-exact claims meaningful — agreement with the original.
- **Risk** — the classic self-fulfilling gate. Fixtures become the truth instead
  of a memory of the truth.
- **Outcome** — a cheap tripwire that is strictly weaker, and dangerous if it is
  mistaken for the real thing.

### 1.4 Nightly live gates, PR fast tests

`rust` tests on every push; the oracle suite on a schedule and on `master`.

- **Pro** — PR latency drops to minutes; the expensive answer still exists; a
  regression is caught within a day on `master`.
- **Con** — a PR can merge broken and be repaired later; on a single-maintainer
  repository "nightly" is a thing nobody opens.
- **Risk** — schedule-only jobs rot silently: the first time it goes red is months
  later, and by then the fix is archaeology.
- **Outcome** — appropriate for a team with a dashboard, weak here.

### 1.5 Cache the staged reference and the target directory (a modifier)

`actions/cache` keyed on the submodule SHA + `Cargo.lock`, restoring `/tmp/ref*`
and `rust/target`.

- **Pro** — cuts ~60 s of staging and most of the build on repeat runs; orthogonal
  to 1.1–1.4, so it can be added to any of them.
- **Con** — caches hide a broken cold path; a stale cache can mask a staging
  script that no longer works.
- **Risk** — cache invalidation subtleties and size limits; a poisoned cache is
  harder to diagnose than a slow build.
- **Outcome** — a real speedup that should always be paired with one uncached job
  (e.g. on `master`) so the cold path is still exercised.

### 1.6 No CI; a `pre-push` hook or a documented ritual

- **Pro** — zero infrastructure.
- **Con** — that is what exists now, and what exists now has produced three
  instrument bugs found by hand (`measuring the process instead of the loop`,
  `frames that are timesteps`, `pipefail` swallowing a match), all of which a
  mechanical re-run would have surfaced earlier.
- **Risk** — the project's premise is "verified by gates"; unenforced gates are a
  claim about the author's memory.
- **Outcome** — rejected.

### What the contest shows

The options are framed as *how long* the CI takes, but the real axis is **what
kind of question each job answers**:

- "does the Rust tree still satisfy its own tests?" — no oracle needed, any OS,
  cheap, and it catches most mistakes;
- "does the Rust tree still agree with the original, bit for bit?" — needs the
  oracle, one OS, expensive, and it is the only thing that justifies the word
  *exact*.

Every cheap option is cheap by dropping the second question. Every expensive
option pays for it on every push. The mistake to avoid is choosing one; they are
two jobs with two failure modes, and the cost belongs to the one that earns it.

### Better way forward

1. **Two jobs, split by question, not by time.** `rust` (tests, no submodules, no
   `g++`) on `ubuntu-latest` + matrix `windows-latest` — the first time the port is
   proven to build where the original lives. `parity` (submodules, staged
   reference, `run_script_parity.sh`) on `ubuntu-latest`, required for merge.
2. **Make the suite partitionable** before it grows again: `run_script_parity.sh
   --only DRIVE,RUNNING` so a PR can run the gates its diff touches, while
   `master` runs all fourteen. This is the change that keeps item 3 affordable —
   **landed**, `--only` and `--list` are both in the script.
3. **Cache the build, never the oracle result**: cache `rust/target` and the
   staged `libref*.a`, keyed on `Cargo.lock` and the piranha commit; keep one
   nightly *cold* run so the staging path cannot rot.
4. **Guard the fixtures.** A tiny job that fails if a PR touches
   `tools/parity/**/*.{trace,graph,values,execute,engine,errors}` without also
   touching the code that produces it, and prints the diff. That closes 1.3's
   self-fulfilling hazard even though we do not adopt 1.3.
5. **Pin the toolchain** in `rust-toolchain.toml` (1.88.0, the version everything
   above was measured with) so CI, sandbox and contributors agree.
6. `measure_performance.sh` stays out of CI by design — a wall-clock number on a
   shared runner is noise — but it becomes a nightly job that *reports* (no
   failure threshold) so the real-time factor has a history.

### 1.7 What the first CI run found

Three failures, and not one of them was in the Rust tree:

| job | failure | cause | status |
|---|---|---|---|
| `tests (windows-latest)` | `assets/main.mr: 1:23: unrecognized token` | the Windows checkout had CRLF line endings, and the scanner has no `\r` in its whitespace set — because the *reference's* flex rule is `[ \t\v\n\f]`, which has none either. The port was right and the checkout was wrong. | fixed: `.gitattributes` pins `eol=lf` |
| `tests (ubuntu-latest)` | `butterworth_coefficients_match_the_reference`: `a[0] 1090564728 != 1090564727` | the expected bits hard-code one *glibc version's* `tanf`. Ubuntu 24.04 and Debian 12 round it differently — demonstrated locally: on this box `tanf(x)` equals `(float)tan((double)x)` exactly, so the two agree here and disagree there. | open |
| `gates (ubuntu)` | `RUN`: "engine trace differs from the recorded fixture", `chamber_pressure 40f8bcdf3541db43` vs `…347175cc` | the same cause one level up: the recorded trace is a recording of one machine's libm, and the gas path calls `exp`/`ln`/`powf` 81 times | open |

The open two are the same question, and it is the question §4 of
[`toolchain-performance.md`](toolchain-performance.md) posed about Windows one
level down: **what does "bit-exact" mean when the bits depend on the C library?**
Three answers:

- **Pin the runner** to an image whose glibc matches the recording. Cheap, brittle
  (images retire), and it does nothing for Windows.
- **Compare live, not against stored bits.** The gates already build the C++
  reference on the runner; `RUN` should diff against that rather than against a
  fixture recorded elsewhere. The claim becomes "identical to the original, here",
  which is the same claim in a form that cannot pass by being stale — and the dsp
  unit test's hard-coded coefficients should become an independent transcription
  of the reference formula instead of a recording of one libm. **Recommended.**
- **Deterministic maths**: own `tan`/`exp`/`pow`, which makes results portable in
  every direction — and also makes the port differ from the (unmodified)
  original everywhere, so the oracle comparison has to move with it. This used to
  be priced as "expensive"; it is not. The engine makes **5 446–18 442 libm calls
  per second of audio**, which is 0.1% of the frame time, so a portable
  implementation costs at most a fraction of a percent
  ([`toolchain-performance.md`](toolchain-performance.md) §8). Because the Rust
  `libm` crate is a port of musl's C, the oracle can call the same sources and
  both sides stay bit-identical — the only option here that lets a Windows build
  claim the word "exact" too.

Until that is decided, the `gates` job cannot be required for merge on a runner
other than the one that recorded the fixtures, which is precisely the situation
the first run exposed.


Cost: half a day, mostly YAML. Value: everything else in this document stops
depending on a human.

---

### 1.4 The Windows parity gate, probed (2026-11-23)

The item still open at the top of this file. CI proves the port **builds** on
Windows and agrees there with the *recorded* fixtures; no original has ever been
compiled on Windows and compared with it. Nine probe runs on `windows-latest`
(MSYS2's g++ 16.2, one gas gate) did not produce a green one. The trail is the
finding, and each line is a linker message rather than a guess:

| change | what the linker said |
|---|---|
| MSYS2 g++ with the default (msvc) Rust toolchain | nothing: the first two runs could not post their logs (the job had no `pull-requests: write`) |
| Rust switched to `1.100.0-x86_64-pc-windows-gnu` | `undefined reference to WSAGetLastError`, `closesocket`, `WSARecv` — an msvc-ABI archive cannot be linked by mingw's ld at all, so the Rust side has to be the GNU flavour |
| `-lws2_32 -luserenv -lbcrypt -lntdll -ladvapi32` | `undefined reference to WaitOnAddress`, `WakeByAddressSingle`: those live in `libsynchronization.a`, not in mingw's `kernel32` |
| `-L <sysroot>/lib/rustlib/x86_64-pc-windows-gnu/lib/self-contained` | `crt2.o: undefined reference to _crt_atexit`: that directory also holds rustup's own startup object, which then links against MSYS2's msvcrt — a search path is a decision about everything on the line, not just the library wanted |
| rustup's import libraries named by full path | the last two runs failed before writing a log that survived the filter; the probe stopped there rather than spending more CI cycles |

`rustc --print native-static-libs --crate-type staticlib` is the answer the
compiler gives itself, and it is what the link line needed from the start:
`-lkernel32 -lntdll -luserenv -lws2_32 -ldbghelp -lsynchronization` on
`windows-gnu`, against `-lgcc_s -lutil -lrt -lpthread -lm -ldl -lc` on this
machine. A Windows gate is therefore *possible*, but it is a cross-toolchain
linking job — MSYS2's g++, rustup's import libraries by full path, a non-default
Rust target — and not a checkbox.

The probe was deleted rather than merged half-working, and
`rust/tools/parity/oracle_maths.sh` is unchanged: an untested Windows branch in
the link line is worse than a missing one, which is the same rule that deletes a
figure with no provenance.

What is not in doubt: the values the gates compare are hex bit patterns
(`trace.rs` writes `{:016x}`), so a Windows gate would compare the same integers,
and the Windows `tests` job already compares the port against the recorded
fixtures. What is missing is the *live* original on that platform, and the honest
statement today is "not yet", with the link line known.

## 2. The application shell

The last ⬜ row. What is missing is the window, the renderer, the UI, the audio
device and the input, i.e. `EngineSimApplication` and `delta-studio`.
`engine-sim-shell` is the first slice of 3.3 below: a software framebuffer and a
dashboard that render on any target, plus (behind `cfg(windows)`) a hand-declared
Win32 window and `winmm` sink, because the software has to run on Windows x64 as
its own window. [`ui-options.md`](ui-options.md) is the investigation of options
that are *not* 2.1 — a browser as the window over a native engine, a vendored `winit`
tree, hand-written window FFI, and a terminal upgrade — with the two premises of
this section re-measured: crates.io is unreachable but GitHub tags are not, and
this environment has no window system at all. What is
*already* ported and gated is the part people assume is the hard part: the frame
loop's policy (starter release, ignition enable, throttle, gear, clutch), the
latency controller that scales a frame by 1.1/0.9, and the whole audio chain.

### 2.1 Full windowed application in Rust

`winit` + `wgpu`/`glow` + `egui` + `cpal`, reproducing the original's layout.

- **Pro** — the actual deliverable; cross-platform; the only option that gives a
  user what the original gives them.
- **Con** — an estimated 2–3 k lines of portable logic plus an entirely new
  graphics stack; assessment §9 puts the Windows/D3D glue at ~35 k LOC that must
  be rewritten rather than translated, and none of it exists here.
- **Risk** — **unverifiable in this environment**: no display, no GPU, no audio
  device, no target to compare against. The project's entire method — a gate that
  compares against the original — has nothing to grip. A shell written blind is
  the first component in the port that would ship on "it compiles".
- **Outcome** — a large, plausible-looking, unverified surface; the one thing this
  project has consistently refused to do.

### 2.2 "The application minus the window"

Port the shell's *decidable* half: the settings file, the input→action mapping,
the audio block scheduler and latency steering, behind traits with a null backend.

- **Pro** — everything except drawing is decidable and gateable against the
  original: `application_settings` is a file format (byte-compare), the latency
  controller is a numeric sequence (compare the frame's step counts), the input
  mapping is a table (compare state transitions), the audio sink is a trait
  (`--null-device` in CI).
- **Con** — no window, so "the app" still is not runnable for a user; and the
  original's threading (audio thread, input thread) is deliberately not
  reproduced, so "identical" needs care: it is identical *in output*, not in
  scheduling.
- **Risk** — scope creep: "just one small window" is how this option becomes 2.1
  by accident.
- **Outcome** — M7's ⬜ becomes "the application's behaviour, minus its pixels",
  with gates, and the remainder is a well-defined, small job.

### 2.3 Declare the shell out of scope

Finish as a library + CLI + instrument suite; document that the shell is not
ported and why.

- **Pro** — zero new risk; everything shipped stays verified; the honest version
  of "we ported the simulator, not the application".
- **Con** — the port never runs as an application; the ⬜ row stays ⬜; the
  assessment's own framing ("same sound") is not delivered.
- **Risk** — a user expecting a product finds a toolbox; the decision is invisible
  unless written down loudly.
- **Outcome** — maximal verification, minimal product.

### 2.4 A thin shell: audio device + text/console control surface

`engine-sim-play` crate: output, keyboard/text input, the CLI's frame loop paced
by a clock, minimal readouts. *(As landed: the output is about 150 lines of
hand-declared `extern "C"` against ALSA rather than `cpal`, because the tree
cannot fetch crates -- every dependency here is workspace-internal -- and because
the alternative was a vendored `cpal` plus `alsa-sys`. The device sits behind the
same trait either way; see `docs/implementation-plan.md` Phase 4.)*

- **Pro** — a genuinely usable thing in ~300–500 lines: you can start an engine,
  open the throttle, shift, and hear it in real time; reuses everything already
  gated; the device is behind a trait so CI uses a null sink and compares the
  rendered block stream to `engine-sim-cli --wav`.
- **Con** — not the original UI: no gauges, no plots, no settings screen; a real
  audio binding breaks the "dependency-free" property, so it must be its own
  crate (and the hand-written one is Linux's only, which is why the player is).
- **Risk** — audio device availability/behaviour differs per platform (buffer
  underruns become a *sound* problem, not a numeric one); CI cannot test the
  device path, only the trait.
- **Outcome** — the first thing in this project a non-developer can run, gated
  everywhere except the last inch.

### 2.5 Web shell (wasm + WebAudio + canvas)

- **Pro** — runs anywhere, demoable in a browser (including in this preview
  environment), no platform audio code; wasm is IEEE-754, so the arithmetic stays
  identical.
- **Con** — the convolution is 10 000 taps per channel per sample, and the port
  already sits at 1.0–1.3 x real time natively; wasm typically costs another 2–5 x.
- **Risk** — it would very likely land *below* real time, which fails the one hard
  constraint the application has; and it would need its own parity gate to be
  believable.
- **Outcome** — an attractive demo that probably cannot hold a note.

### 2.6 Keep the C++ application, link the Rust core

Ship the existing app with `engine-sim-core` behind a small C ABI.

- **Pro** — users keep the UI they know; the Rust core is already proven; the FFI
  surface is small (`Simulator` + one script entry point).
- **Con** — two languages in one binary; not the stated goal; handle/lifetime
  design at the boundary (Rust `Vec`s, the script graph) invites UB that no gate
  would catch.
- **Risk** — an FFI bug is a crash class this project has never had.
- **Outcome** — a pragmatic product path, not a port.

### What the contest shows

2.1 and 2.5 both fail the same way: they are *unverifiable here*, so they trade
the project's only real asset (evidence) for surface area. 2.3 refuses to
disappoint anyone by refusing to try. 2.4 and 2.2 are the same insight from two
directions: **the shell's behaviour is port-able and gateable; the shell's
rendering is not.** And 2.6 shows the product question and the port question are
different questions.

The decomposition that makes this tractable is not "how much of the shell" but
**"which layer"**: policy (gateable today), device (gateable behind a trait),
pixels (not gateable here at all).

### Better way forward

Three phases, each with its own gate, stopping being a decision rather than an
accident:

- **2a — the shell's decisions.** Note (corrected after reading the code): there
  is no settings *file* to port — `ApplicationSettings` is written by the
  **script** (`set_application_settings`, already compared by the `SETTINGS` gate
  for all 40 scripts) and any persistence lives in `delta-studio`. What is missing
  is `configure()`'s derived state (eleven `srgbiToLinear` colours, five unit
  strings), the input→action table (`src/engine_sim_application.cpp`, lines
  ~206–800), and the latency controller as an object you can assert on (its output
  already appears in the traces as `frame_steps`). Portable, dependency-free, and
  it closes most of the row's *meaning*.
- **2b — a device, not a window.** `engine-sim-play`: an ALSA sink + keyboard, the
  CLI loop paced by a clock, `--null-device` for CI where the rendered stream must
  equal `engine-sim-cli`'s byte for byte. This is the deliverable a person can
  actually use, and the only unverified inch is the OS buffer -- which, as it
  turned out, is `< 200` lines and has never been run: see the acceptance row.
- **2c — pixels, only if wanted.** `winit` + `egui`, the *minimum* surface (open a
  script, throttle, gear, rpm/speed, start/stop) — explicitly **not** a port of
  the original's UI, and documented as a new front end rather than a ported one.
  Everything it displays already comes from a gated source.

What I would not do: attempt the original's UI as a port. Its 35 k LOC of
platform glue is the least verifiable, least portable, most environment-bound part
of the whole project, and reproducing it would put the project's first unverified
component in the place where users look first.

---

## 3. Drivetrain breadth

`DRIVE` drives three vehicles (the TRX520's, and the two hand-built fixtures'
fallbacks). All 20 engine assets publish their own `vehicle(...)` and
`transmission(...)`, and their *parameters* are already compared by the `OBJECTS`
gate for all 40 scripts. What is not compared is **behaviour**: that a given mass,
diff ratio, tyre radius and gear set actually move a car the way the original
does.

### 3.1 Extend `DRIVE` to all 20 engines — **landed**

**Landed** as `DRIVE_ALL` (plan §2.7): every engine driven through its own gearbox
for 0.5 s of engine time, comparing the values a drivetrain moves. 20 of 20
identical, 41 s in the suite, alongside the three deep two-second drives, which
stay exactly where they were.

It also caught a bug in the gate it was modelled on: `${DRIVE_GEAR:+...}` in a
command's assignment prefix is a word produced by expansion, not an assignment,
so `DRIVE` had only ever run in neutral while its comment said first gear. The
three drives now engage; all three still match.

- **Pro** — closes the hole directly and in the place people already run; ~2.3 s
  per engine measured, so +45–60 s.
- **Con** — 20 000 frames × ~40 fields is a 764 000-line trace (~30 MB) per side,
  so it is 60 MB written and diffed per engine, ~1.2 GB of transient IO per run.
- **Risk** — the suite is already 5 m 50 s and growing; every addition makes the
  human step more tempting to skip — which is item 1's problem.
- **Outcome** — coverage, bought with suite time that will keep scaling with the
  number of assets.

### 3.2 Separate `drive_all.sh` sweep, outside the gate suite

- **Pro** — keeps the suite fast; can afford longer runs (a real 2 s of engine
  time each).
- **Con** — unenforced by default, which is the exact failure mode item 1 exists
  to fix.
- **Risk** — rots; the first run after six months fails for unrelated reasons.
- **Outcome** — acceptable only once CI runs it on a schedule and someone reads
  the result.

### 3.3 Reduce what a sweep traces — **landed**

Compare a drivetrain field set (`crank_v_theta`, `filtered_speed`, `dyno_torque`,
`frame_steps`) instead of all ~40 fields.

- **Pro** — 6–7 x smaller traces, and a drivetrain failure is easier to read in 4
  columns than in 40. (Corrected: this is a *readability* win, not a cost win — a
  764 000-line trace is written and diffed in ~0.3 s, while the simulation behind
  it takes seconds. Breadth is bought with the engine-time rule, not with fewer
  fields.)
- **Con** — a field left out is a blind spot, and the audio fields are exactly
  what catches subtler divergence.
- **Risk** — someone later assumes the sweep covers everything `DRIVE` covers.
- **Outcome** — better signal per byte, at the price of a new mode in both runners
  and an explicit statement of what is *not* compared.

### 3.4 Fixed engine time instead of fixed frames — **landed**

`DRIVE`/`DRIVEN` used 20 000 *frames*, which is one simulation step each — 0.5 s on
the 40 kHz TRX520 and 1 s on the 20 kHz assets. Same trap `RUNNING` had. `DRIVEN`
had a second one: `main.mr` runs at 20 kHz, so its window was exactly 1.0 s and
the starter was released at 1.0 s — the last frame. Measured, it fired at frame
4 649 and reached 4 567 rpm, but always while *overpowering a connected starter*;
the gate had never traced an engine running free of one. The recipe needed a
release it could reach, not just a new frame count.

**Landed** (`8a7374f`, plan §2.6): both gates take seconds and ask the engine for
its own frequency, and the windows are two seconds, so the starter's release at
one second is inside the run — the second second of `DRIVEN` and of every `DRIVE`
is a free-running engine, which is the first time either gate has traced one.
Identical on both sides at the new length (1 616 501 checkpoints for `DRIVEN`,
3 056 459 for the bike's drive); the suite goes 270 s → 291 s on that sandbox.
(With `DRIVE`, `ENGINES` and the fourteenth gate it is 459 s today — §0 — so both
figures are history, not a current measurement.)

- **Pro** — makes "two seconds of driving" true for every engine; costs nothing
  (same total); removes an inconsistency that has already produced one wrong
  report.
- **Con** — no new *coverage* on its own; and the numbers in existing docs/records
  move.
- **Risk** — low; the traces are live, not recorded, so nothing needs re-recording.
- **Outcome** — the claim becomes true. Do it regardless of the other choices.

### 3.5 Unit-level drivetrain parity — **landed**

Drive `Vehicle`, `Transmission`, `Dyno`, `Starter` and the clutch constraints
directly with a table of inputs, both sides, no script and no engine.

**Landed**: `crates/engine-sim-core/tests/drivetrain_cases.rs` is the table,
`tools/parity/drivetrain_reference.cpp` computes it with the original's classes,
`tools/parity/run_drivetrain_parity.sh` compares the two and records
`tools/parity/values/drivetrain.txt`, and `tests/drivetrain_parity.rs` replays
that record inside `cargo test` on any machine — no `g++`, no oracle.

**1 012 cases, 2 696 values, all bit-identical**: vehicle speed, the linear-force
to virtual-torque ratio, distance accumulation, the gear-count energy rescaler on
both sides of zero and through both of `changeGear`'s guards, the clutch window
from zero pressure to wide open, the dynamometer's enabled × held × sign matrix,
its torque sign rule, the starter on both sides of zero and disconnected, and the
drag constraint — the last one carrying the air-density constant, so a wrong
molar mass or the wrong standard pressure shows up here rather than on a curve.
The replay costs **0 ms** and the whole table is arithmetic, so it runs in CI on
Linux *and* Windows.

It bites: a 1e-7 relative change to the force/torque ratio makes **295 of the
2 696** values disagree, naming the group, the case and both bit patterns.

What it does not do, and what would come next: it evaluates each formula at the
inputs the solver hands it, not a *trajectory*. The clutch's impulse under a
shift while engaged, and the dynamometer holding at either end of its speed
range, are time-stepped questions — `drivetrain_reference.cpp` would have to
drive a two-body `RigidBodySystem` for both sides to answer them.

One difference the table found on the way: the port's `Dynamometer` reads the
crank speed from `SystemState` while the original reads the body itself
(`dynamometer.cpp`). They agree at the top of a step, which is the only moment
the table can see; inside a Gauss-Seidel step the port would read a stale value
if the dynamometer were ever enabled. No script and no gate enables it, so the
difference is latent rather than live — recorded here, not fixed here.

- **Pro** — microseconds per case, so thousands of cases: gear × clutch × torque ×
  speed × mass, including the singular corners (zero speed, locked clutch,
  reverse); failures point at a formula rather than at a frame number.
- **Con** — it does not test the wiring from a script's object to the simulator,
  which is where two real bugs have already lived (`ADD_SLAVE_JOURNAL`, the
  exhaust index).
- **Risk** — duplicated coverage invites the assumption that one of them is
  redundant.
- **Outcome** — a sharp, cheap instrument that complements rather than replaces
  the script-level gate.

### 3.6 Sample six topologies

Drive six representative cars (single, twin, 60° V6, 90° V8, V12, radial 9).

- **Pro** — a third of the cost of 3.1; covers every layout in the corpus; the
  drivetrain code does not know how many cylinders exist.
- **Con** — "representative" is a judgement, and the *parameters* (mass, diff,
  ratios) vary per asset, not per layout.
- **Risk** — a bad vehicle in an unsampled asset goes unnoticed — though its
  numbers are already gated by `OBJECTS`.
- **Outcome** — reasonable cost/benefit, but it answers "does the code work" and
  not "does asset 14's car work".

### What the contest shows

The question "should all 20 be driven" hides two different ones: **are the
drivetrain's formulas right** (a property of ~600 lines of Rust, best tested in
isolation, thousands of cases, microseconds each) and **does this asset's car
behave** (a property of 20 parameter sets, best tested end-to-end, once each).
3.1 answers the second at the price of the first being answered 20 times over; 3.5
answers the first far better and the second not at all; 3.3 and 3.4 are what make
the second affordable.

### Better way forward

1. **3.4 first, as a correctness fix**: `DRIVE`/`DRIVEN` take a duration
   (`frames = simulation_frequency * seconds`), the same rule `RUNNING` now uses.
   Cheap, and it makes every subsequent number honest.
2. **Answer the formula question with 3.5**: a `drivetrain_parity` harness driving
   the classes directly through a table — including the corners a script will
   never reach (locked clutch at zero speed, reverse, dyno hold at both ends).
   This is where new *bugs* are likely; the script drives are for *wiring*.
3. **Answer the wiring question with 3.3 + 3.1, at 0.5 s per asset**: every engine
   driven through its own gearbox for half a second of engine time, comparing the
   drivetrain field set. ~0.3–1 s per engine, so all 20 for well under a minute,
   in the gate suite, alongside the three deep 2 s drives that keep the full field
   set.
4. Keep the three deep drives exactly as they are: they are the ones that would
   catch a field the sweep does not look at.

That dissolves the trade-off instead of picking a side of it: depth stays where
it is, breadth becomes cheap enough to be unconditional, and the formulas get a
harness with better reach than any script.

---

## 4. Order, and what I would not do

1. **CI (item 1)** — first, because it is the only change that makes every other
   claim checkable, and because items 2 and 3 both *add* gates. Half a day.
2. **Drivetrain (item 3)** — the correctness fix (3.4), then the unit harness
   (3.5), then the cheap all-20 sweep (3.3 + 3.1). A day or two.
3. **Shell 2a** (settings, input table, latency controller) — a day, all gated.
4. **Shell 2b** (`engine-sim-play`, null-device gate) — a day, and the first
   version a person can actually use.
5. **Decide 2c** (a window) only after 2b exists, and only as a new front end.

Not doing, with reasons recorded:
- porting the original's UI (~35 k LOC of unverifiable platform glue);
- a wasm demo (fails real time by construction, at 10 000 taps a sample);
- reusing 1.3's fixture-only CI as if it were the real gate;
- adding all-20 drives *without* the field reduction and the engine-time fix, which
  would buy coverage by making the suite slower than anyone will run.

## 5. Acceptance criteria

| piece | done when |
|---|---|
| CI | a PR shows `rust` (tests, Linux + Windows) and `parity` (all 15 gates, Linux); both required; a fixture-only change is flagged |
| drivetrain unit harness | ≥ 1 000 cases across gear/clutch/torque/speed, bit-exact, under a second, in `cargo test` — **met**: 1 012 cases, 2 696 values, 0 ms |
| drivetrain sweep | all 20 assets, 0.5 s of engine time each, drivetrain fields identical, under a minute, in the gate suite — **met** `DRIVE_ALL`: 20/20 identical, 41 s |
| `DRIVE`/`DRIVEN` | take seconds, not frames; the docs' numbers restate what the run is — **met** `8a7374f` |
| shell 2a | settings file byte-identical; step-count sequence identical for a fixed `dt` sequence; input table identical — **met**: part 1 is `engine-sim-app` with `configure()`'s derived state pinned to the C++ bits and the latency controller extracted into `engine-sim-core::pacing` (gated by `frame_steps` in every core trace); part 2 is `input.rs` (39 reads over 38 keys, pinned to the C++ line each came from) and the `APPSTATE` gate, which compares `script_reference --app-state` against `graph_dump --app-state` over all 40 scripts |
| shell 2b | `--null-device` output byte-identical to `engine-sim-cli --wav` — **met**: `PLAY` gate, three scripts × {cli, null, paced}, `cmp` clean; audible on Linux with a real device — **not verified**: the ALSA path is compiled (`cargo check --features alsa`) and has never been run, because no machine in this project's CI has had a speaker |
| shell 2c | a window that draws only values from gated sources; explicitly not a port of the original's UI |

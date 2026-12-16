# Item 4: faster, not different

Six steps. Every one of them owes the same three things, and the order below is
the order they can be paid in without any step having to be redone.

**The item's number, as recorded for item 4: the port renders 2.14 x real time
against the original's 1.14 x, 1.88 times as much audio per second, on all 21
assets, with no bit changed.** All six steps are done; the criterion this item
was opened for is met. §6.11 came after that and takes a further 12.9 % off the
port's frame — it measures both sides in its own pass, because an absolute
real-time factor is only comparable within one.

Last verified: 2026-12-06 at `3004472`

**This file is the tracker.** It is the only place the state of item 4 lives — no
issue tracker, no spreadsheet, no memory. The table below is the summary; the
sections further down are the specification each step has to meet.

| step | what | state | evidence |
|---|---|---|---|
| 1 | portable maths: one library, both sides | done | `e591928`; all script-parity gates green, displacement line resolved (below) |
| 1b | get step 1's 10 % back | done | `8b8e88b`: `pow` ported from ARM optimized-routines, 2.8x and bit-identical to the C; gate and unit tests in place |
| 2 | the measuring stick: audio parity + performance record | done | `8dfa0b4`: 39 renders, 39 baseline hashes, the perf TSV pair; one gap found (§2.3), the only one, since closed by the governor port; `8a7374f` turns the script gates' frame counts into durations (§2.6) |
| 3 | bounds checks and the linearised shift register | done | `fbc3ef2`: `f_pair_two` −17 % per tap at 5 636 taps, 39/39 renders unchanged; frame-level change inside the noise (§3.3) |
| 4 | SIMD across output samples | done | `9791fea` (merged as `0a216c0`): eight AVX2 lanes, one sample each — `f_multi8` 0.09 ns/tap against `f`'s 0.71 (7.9×), `port_over_orig` −17.4 % over 21 assets, 39/39 renders unchanged (§4.3); the offset-convention bug it first shipped with, and its fix, are §4.4 |
| 5 | threads across channels | done | `0384c54`: three phases per block (input, convolution, tail) — only the convolution is threaded, 4–6 % on the stereo assets and nothing on mono, which is what step 4's 8-wide kernel left in it (§5); `every_thread_count_renders_the_same_audio`, 260 tests, 39/39 renders unchanged; `9876088` also overlaps block *k* with frame *k + 1* on a worker (§5.5): byte-identical audio, 39/39 renders, −12.4/−6.3/−4.8 % |
| 6 | the gas path: skip what is inert (SIMD had no lanes) | done | `614ae81`: a shut valve's exchange returns before computing anything — 27–30 % of all exchanges, −2.2/−5.8/−5.6 % inline and −2.3/−4.6/−4.9 % overlapping, byte-identical WAVs, all four gates (§6.7); the SIMD premise was empty (§6.0) and arithmetic has no headroom (§6.6); `a140bd3` then decides the excess-velocity clamp with multiplies (§6.8). The audit counted every site in the path and found no inert rows in the constraint solve (§6.8); nine alternates were built and measured and three were kept — solver row slices, the dynamic-pressure sign before the division, the speed-of-sound clamp by multiply — −8.8/−10.7/−6.9 % together (§6.9); and the number at the top of this file is the one the item asked for |
> **2026-11-23** — `rust/Cargo.toml` moved for a reason step 1 does not own: the
> workspace gained a member, `engine-sim-shell` (`0ac8f89`), which draws the
> dashboard and will carry the Windows window. The maths library, its vendored
> `libm`, and every gate in this table are untouched by it.

States are exactly: `not started`, `in progress`, `in review`, `done`. A `done`
row must cite a commit that is on this branch — the checker verifies that the
commit exists and is an ancestor of HEAD, so `done` cannot be a claim about work
that was never merged.

### Separate opt-in rolling-road work

The current branch adds an opt-in rolling-road extension in `rolling_road.rs`
and hooks in `simulator.rs`; this is not a change to the six completed
performance steps or an upstream-parity claim. The unconfigured path retains
its solver body/row ordering and operations. Enabled rolling-road outputs
intentionally differ: a reflected roller/wheel load replaces the road-drag
row, not an additional crank brake. Default-mode parity and opt-in power
accounting require separate tests; no new speedup is claimed.

### Read-only camshaft-degree pressure telemetry

`simulator.rs` records read-only 360-bin camshaft-cycle manifold and exhaust
pressure traces after each `simulate_step_internal()` pass for the dashboard
telemetry card (`cam_intake_pressure_samples`, `cam_exhaust_pressure_samples`),
mapping cylinder-0 Overlap TDC (`360 deg` crank / `180 deg` cam) to the center
bin (`180`) so the dashboard renders `-180..+180 deg` centered on Overlap TDC.
All solver ordering, fluid sub-step arithmetic, RNG draws, and audio DSP
outputs remain untouched.

### Collector-to-atmosphere outlet flow telemetry

`parts.rs` and `simulator.rs` record interval-integrated directional molar
transfers (`forward_moles`, `reverse_moles`, derived `net_moles`) and
pre-transfer donor-condition actual-volume totals (`dV = dn * R * T_donor / P_donor`)
at the `collector_to_atmosphere` exhaust outlet (`ExhaustSystem::process` with
downstream-positive `-exhaust.flow`) as `OutletFlowMeasurement`, finalized at
`Simulator::end_frame` using `interval_completed_steps * get_timestep()` and
returning `ZeroSteps` (unavailable) when zero fluid steps completed or
`Disabled` when `set_outlet_flow_measurement_enabled(false)` is active.
`Simulator::get_total_exhaust_flow()`, chamber flow accessors, gas-solver math,
physics/fluid sub-step ordering, RNG draws, and PCM audio output remain bit-exact
unchanged (verified by opt-off invariance tests and unchanged `audio_sha` in
golden fingerprints).

### Landed before this plan

| what | where |
|---|---|
| O2c + O5a: the profile-guided shape of the hot loops | PR #49 |
| fat LTO, `codegen-units = 1`, pinned toolchain 1.100.0 | PR #50 |
| toolchain research, DSP gate fix, per-platform parity decision | PR #51 |
| the gates enforced in CI: CRLF acceptance, Windows path handling, this file | PR #52 |

### Touches that are not this item's

`rust/Cargo.toml` is owned by step 1, so a change to the workspace's member list
lands here even when no step moves. `crates/engine-sim-play` —
`docs/implementation-plan.md` Phase 4, the device rather than the window — was
added that way: a new member crate with two workspace-internal edges
(`engine-sim-cli`, `engine-sim-core`), no dependency of an existing crate changed,
no step's code touched, and every gate in this file re-run on the pull request.

Similarly, adding inline `#[cfg(test)]` unit tests to `chamber.rs` and
`simulator.rs` touches files owned by steps 5 and 6 without altering any
non-test simulation or gas/solver behavior; all runtime code paths, benchmarks,
and bit-exact parity gates remain unaffected.

Likewise, defensive boundary and zero-divisor guards in `dsp.rs`, `synth.rs`,
and `simulator.rs` (handling uninitialized zero-tap/zero-channel filters,
negative/non-finite delays, zero-length ring reads, zero exhaust pipe length,
and empty-engine controls/steps) touch files owned by steps 1, 3, 4, 5, and 6
only on invalid/empty inputs without changing any valid runtime simulation,
audio DSP output, benchmark, or bit-exact parity gate.

### How this file stays current

Three rules, and one of them is mechanical:

1. **A change that touches a step's code touches this file.** `dsp.rs`, `synth.rs`,
   `chamber.rs`, `gas.rs`, the audio gate and `Cargo.toml` are mapped to steps in
   `rust/tools/plan/check_plan.py`; a pull request that edits one and not the plan
   fails the `plan` CI job, naming the step it belongs to. Being told is better
   than remembering.
2. **Numbers carry provenance.** Every figure here names its commit, its date and
   the machine or method it came from. A number without provenance is deleted
   rather than trusted — an unlabelled benchmark is the most durable kind of wrong.
3. **`Last verified` moves whenever the table does**, and the date and commit are
   checked for existence. If you find yourself editing the table without moving
   that line, the line is the thing that is wrong.

## The contract every step signs

1. **An argument** for why no output bit can move, written before the code.
2. **A gate that would catch it** — the strip of the diff that would break the
   argument if someone changed it tomorrow.
3. **Before and after numbers**, same machine, same method, both recorded. The
   before numbers come from the commit the work starts on, not from memory.
4. **Identical audio**, sample for sample, across the engine sweep matrix (below)
   — not just "the tests pass". A change that is bit-identical in the filter but
   shifts one sample of the synthesizer is a failure, and the matrix is what
   notices.
5. **Docs updated in the same PR** that changes the numbers.

Gates that must be green at the end of each step, on both platforms:

- `tools/parity/run_script_parity.sh` — 13 gates, 0 FAIL
- `tools/parity/run_dsp_parity.sh`, `tools/parity/run_core_parity.sh`
- `cargo test --release --locked --all-targets` — 258 tests, 0 fail
- `tools/parity/run_audio_parity.sh` — 39 renders, 0 FAIL, and the baseline
  unchanged unless the pull request says why

## The audio sweep matrix

Thirteen engines, chosen for cylinder count, bank layout, and firing pattern, from
the assets already used by the gates and the timing table:

| engine | layout |
|---|---|
| `atg-video-1/01_honda_trx520.mr` | single |
| `atg-video-1/02_kohler_ch750.mr` | single |
| `atg-video-1/03_harley_davidson_shovelhead.mr` | V-twin |
| `atg-video-1/04_hayabusa.mr` | inline-4 |
| `atg-video-1/05_honda_vtec.mr` | inline-4, variable valve timing |
| `atg-video-1/06_subaru_ej25.mr` | flat-4, uneven firing |
| `atg-video-1/07_audi_i5.mr` | inline-5 |
| `atg-video-1/08_radial_5.mr` | radial-5 |
| `atg-video-2/01_subaru_ej25_eh.mr` | flat-4, even firing |
| `atg-video-2/04_60_degree_v6.mr` | V6 |
| `atg-video-2/08_ferrari_f136_v8.mr` | V8, flat-plane |
| `atg-video-2/09_radial_9.mr` | radial-9 |
| `atg-video-2/11_merlin_v12.mr` | V12 |

Three modes per engine, because they stress different things:

- **pull** — `--throttle 1 --seconds 2` from starter release. Rpm traverses the
  whole range, so every filter coefficient region and every part of the impulse
  response is visited, in motion.
- **ladder** — `--dyno <rpm> --seconds 0.5` at eight points from idle to limiter
  (per-engine values recorded in the manifest). Steady state at each point, so a
  difference cannot hide inside a transient.
- **decay** — throttle held open to the limiter, then shut to zero and left to
  coast back to idle. This is the overrun path: closed throttle, engine braking,
  the manifold's vacuum transient, rpm falling through every coefficient region in
  the opposite direction, and the compressor's release tail. A pull never visits
  it, and a filter bug that only shows up under negative load would sit there
  unnoticed.

The decay needs a throttle schedule, which neither side had: `--lift <s>` in
`engine-sim-cli`, and `PARITY_LIFT_SECONDS` in the two trace harnesses, release
the throttle to zero after `s` seconds of engine time. Same expression, same
seconds on both sides, so the release lands on the same frame.

39 renders per run, 130 runs of each side (the ladder is eight renders per
engine). The samples are compared as i16, hashed whole and per second, so a
failure points at a second of audio rather than at a file.

## 1. Portable maths: one library, both sides, one set of recorded bits

**Blocks everything.** The three red CI checks are one cause: recorded numbers
that depend on which C library computed them. Ubuntu's glibc and the runner's
differ; Windows' CRT differs from both.

Do: vendor the musl-derived `libm` sources (Rust port for the port, the original
C for the reference) so sine, cosine, exponential, power and the filter
coefficients come from one implementation on every platform. Re-record the
fixtures in the same PR, with the hash diff in the PR body as the evidence that
only the expected files moved.

Why it is first: it is the only step that legitimately changes bits, and it
changes them on both sides at once. After it, the matrix in step 2 records a
baseline that later steps must reproduce exactly. Before it, every later step
would be measured against a floor that is still moving.

Cost, already measured (`docs/toolchain-performance.md` §8): 5 446–18 442 maths
calls per second of audio, i.e. ~1.1 ms of ~970 ms = **0.1 %**, and under 1 %
even for a library ten times slower.

**What the change costs in audio, measured before doing it.** Four engines, one
second of wide-open pull, with every maths call nudged one ULP away from zero
(`LD_PRELOAD` shim, `sin`/`cos`/`tan`/`exp`/`log`/`pow`/…):

| engine | first sample that differs | samples differing | max │Δ│ (LSB) | SNR |
|---|---|---|---|---|
| `01_honda_trx520` single | 34 ms | 40 517 / 44 508 | 65 535 | 2.6 dB |
| `04_hayabusa` inline-4 | 12 ms | 34 862 / 44 508 | 13 772 | 17.4 dB |
| `08_ferrari_f136_v8` | 16 ms | 404 / 44 508 | 1 | 71.1 dB |
| `11_merlin_v12` | 123 ms | 11 486 / 44 508 | 589 | 7.9 dB |

The single's final rpm moves 4093 → 4119 with it. This is not library error —
the nudge is ~1e-16 relative — it is chaos: a ULP is enough to move a combustion
event by one sub-step, and the engine's phasing does the rest.

Two conclusions, both load-bearing:

- **Step 1 is a re-record, not a remaster.** "It still sounds the same" cannot be
  its acceptance test, and neither can any tolerance in LSBs: one engine kept
  every sample but 404 within a bit, another became a different performance. The
  test has to be *structural* — one algorithm, proven identical per call (compare
  the port's `sin`/`cos`/`exp`/`pow` against the C musl sources bit-for-bit over
  millions of arguments, both sides compiled with `-ffp-contract=off` so neither
  contracts an add into a multiply), and then the fixtures are re-recorded once.
- **The audio gate is sharp.** A one-ULP change is caught within 12–123 ms, long
  before a two-second render ends. Any accidental change in steps 3–6 fails in the
  first fraction of a second, so the gate does not depend on run length to be
  sensitive — it depends on the matrix for coverage.

Accept: ubuntu and windows CI green (the Windows `tests` job has already been
reduced to this one cause — paths and CRLF are fixed); all gates pass; the 39-render
audio matrix recorded and committed; the per-call maths comparison gate present and
passing; and the divergence table above reproduced into
`docs/toolchain-performance.md` §8 so the cost of the decision is on the record.

### Resolved: the displacement line

The ENGINE gate compares a 98-line header, and one of those lines is
`E,displacement` -- the only *computed* value in it (`0.002457101660827648`,
i.e. 2457.1 cc, written as IEEE-754 bits). The port said 2457 and the original
said 0, and this was carried here as an open decision between clamping the
original's discriminant and dropping the line from the gate.

**Neither was needed. The original was never asked.** `--engine` in
`script_reference` built the engine, executed the script and dumped the header
without calling `Engine::calculateDisplacement()`, which the application calls
once the objects exist (`engine_sim_application.cpp:480`). The field was
therefore still at its default and the dump reported a 0 no application would
ever show. The port's `--engine` builds a simulator first, so it reported the
computed value: same engine, described at two different moments.

The earlier explanation here -- that `placeRod`'s discriminant goes negative at
the dead centres and the scan silently fails -- **was wrong**, and measurement is
what killed it. With the call in place the original reports

```
cyl 0: ok=1000 fail=0  min_s=0.091106800000000016  max_s=0.17010680000000003
```

4000 placements across 1000 angles and 4 cylinders, none rejected, and
`max_s - min_s = 0.079 m`, the 79 mm stroke, exactly. Nothing knife-edge about the
discriminant for a bank through the crank centre; it only gets that way for
offset banks and master rods.

**The fix** is one line in the harness -- `engine->calculateDisplacement()` before
`dumpEngine` in `--engine` mode -- plus the fixture re-recorded, which is ours to
record. Nothing in the original's arithmetic changes, so there is no divergence to
declare, and the gate keeps all 98 lines instead of 97. With it, the original
prints `3f6420ea68d6a5a5`: the port's value, bit for bit, and the whole gate run
is green.

The unit test now pins the distinction rather than hiding it: the recorded
header has to match `dump_with_displacement(simulator.engine.displacement)` byte
for byte, and `dump()` -- the header before the application's call -- has to match
the same fixture with that one line zeroed. Nothing else may differ, so the next
person cannot accidentally make the gate agree by moving a second line.

**The next line Windows found.** Fixing this let the Windows job get past the
displacement line for the first time, and it immediately failed on the line after
the arithmetic: `E,exhaust0_impulse_response` renders with `\` on Windows and `/`
on Linux, because it is a path and that is what each filesystem calls the
separator. The fixture is recorded on Linux.

Under that was a real portability bug, also hidden until now: every dumped path
goes through `paths::display`, which makes it repository-relative by stripping the
working directory -- and on Windows `std::fs::canonicalize` returns an
extended-length path (`\\?\D:\...`) that the working directory does not carry,
so nothing stripped and `--resolved` printed `D:\a\engine-sim\...` into 701 rows.
`display` now strips the verbatim prefix first, with the Windows shapes tested
from any host.

Decision on the fixtures, the same shape as the CRLF one: **compare through a
normaliser**. The
recorded header claims *which file* an exhaust resolved, not which character
joined it, so `tests/support::normalise` maps `\` to `/` on both sides in every
test that compares a live dump against a fixture. The dump itself still prints
what the host says, so it stays a faithful echo of the original; only the
comparison is made portable.

**CI, on `7a8529d`:** `tests (ubuntu-latest)` pass, `tests (windows-latest)`
pass -- for the first time -- and `parity gates (ubuntu)` pass. The remaining red
job was `build`, the upstream project's CMake workflow inherited with the C++
tree: it failed at job setup in three seconds and never ran in this fork. It has
now been deleted (step 4) rather than chased -- the port builds its own C++ oracle
from source in the parity gates, so nothing there depended on it.

Not explained, and recorded as such: the `775 cc` one CI run reported for this
line. It came from an older revision of the recorded fixture and cannot arise
now that both sides compute, but no cause was found for it.

## 1b. Get step 1's 10 % back

Step 1 made the arithmetic portable and cost 10-15 % doing it
(`toolchain-performance.md` §10). The obvious way to take it back is to stop
asking the same question twice — so I measured how often the question repeats,
before writing any code.

**Memoising does not work.** Instrumented run, `pow` arguments recorded by value:

| engine | `pow` calls (0.2 s of audio) | distinct arguments | repeats |
|---|---|---|---|
| `09_radial_9` | 461 895 | 460 963 | 0.2 % |
| `11_merlin_v12` | 565 810 | 565 538 | 0.05 % |
| `01_honda_trx520` | 389 237 | 305 802 | 21 % |

The arguments are pressure ratios, turbulence ratios and temperatures: they move
every step, and they move by a little. A cache keyed on the argument would be a
lookup that misses, and a per-engine table has nothing to hold — different engines
do not need different values, the *same* engine needs different values every time.

What different engines would need, had it worked, is a table keyed on the
argument, not on the engine: several chambers, several fuels, no shared state.
That mechanism is sound; the repetition is missing.

**What is left: a faster `pow`, and it exists.** Same 4 M arguments, same
machine, same accumulated result (so the same answers):

| implementation | ns/call | accuracy | FMA needed | licence |
|---|---|---|---|---|
| musl port (before) | 54.4 | ~0.5 ULP | no | MIT |
| `exp2(y * log2 x)` | 10.1 | **85 ULP** | no | -- |
| glibc's `pow` | 13.2 | 0.52 ULP | no | LGPL (not usable) |
| **ARM optimized-routines** | **19.4** | **0.54 ULP** | **no** | **MIT / Apache-2.0** |

`ARM-software/optimized-routines`, `math/pow.c` is the implementation glibc
adopted: permissive, portable, with an explicit no-FMA path (0.511 ULP for the
exp part).

### Built: `pow` is ours now

`engine-sim-maths/src/pow.rs`, a literal port of the C, plus
`pow_data.rs` generated from the C tables by
`rust/tools/parity/arm-pow/gen_pow_data.py` -- 128 entries, never transcribed by
hand. The vendored C sits in `rust/tools/parity/arm-pow/` (v26.07, MIT/Apache,
nothing compiled into the product) for one reason: to be an independent
reference.

**The gate.** `rust/tools/parity/run_pow_parity.sh` builds that C with
`-ffp-contract=off`, feeds the same arguments through both, and diffs the bits:

| arguments | result |
|---|---|
| 1 125 900 (engine domain, random bit patterns, zeros, infinities, NaNs, subnormals, negative bases, bases within 1e-9 of 1) | identical |

That is the claim the port needs: not "accurate", but "the same function". The
`-ffp-contract=off` is load-bearing -- a fused multiply-add on one side only
would make the comparison meaningless.

**The guard.** `cargo test -p engine-sim-maths` pins a fingerprint of 20 000
results and asserts the distance from musl stays at 1 ULP, so an edit to the port
is caught without a C compiler.

### And `powf`, one width down

The f32 half of the same story, found by item 4's shell port rather than by
looking for it: `f32` `powf` was still musl's, the C++ called glibc's, and the
two disagreed on **23 of the 256 inputs** the sRGB conversion can produce
(`crates/engine-sim-app/tests/powf_gap.rs`). One ulp each, nine percent of the
curve at byte resolution.

`engine-sim-maths/src/powf.rs` is the same treatment: a literal port of
`arm-powf/powf.c` at v26.07, with `powf_data.rs` generated by
`arm-powf/gen_powf_data.py` from the C tables (32 log entries, 32 exp entries,
both polynomials — the generator fails rather than guesses if it cannot find
them). The configuration is not a choice: `TOINT_INTRINSICS` is 0 on x86-64 and
on AArch64 at plain `-O2`, so `POWF_SCALE_BITS` is 0 and every `* POWF_SCALE` in
the source is a multiply by 1.

**The gate.** `rust/tools/parity/run_powf_parity.sh`, 3 876 764 arguments,
bit-identical — and, unlike the f64 gate, wired into CI, because this is the
function the shell actually measured a difference in. `tests/powf_gap.rs` pins
the result: **0 of 256**.

### What it did to the engine

Nothing. `run_tests` (400 frames of the recorded trace, compared bit for bit) and
`engine_tests` and `corpus_tests` all pass unchanged: the 1 ULP difference never
lands on an argument this engine produces. The re-record this section expected to
need is not needed, and the recorded fixtures stay as they were.

### End to end

Two CLI builds from the same tree, differing only in which `pow` the maths crate
re-exports: same machine, 2 s of audio, alternating, best of three, loop time
only.

| asset | musl | port | change |
|---|---|---|---|
| `09_radial_9` | 3 460 ms | 2 969 ms | -14.2 % |
| `08_ferrari_f136_v8` | 3 270 ms | 3 074 ms | -6.0 % |
| `11_merlin_v12` | 3 344 ms | 2 978 ms | -10.9 % |
| `main` | 2 663 ms | 2 412 ms | -9.4 % |

Step 1 cost 10.1 / 10.2 / 14.9 % on the first three. It is paid back.

**Open:** the audio gate itself (13 engines x 3 modes through the staged C++
original) has not been re-run here. It compares two builds of the same archive,
and the 400-frame recorded trace already passes unchanged, so the expectation is
that it is unaffected -- but "expected" is not "measured", and it is the next run.

## 2. The measuring stick: audio parity + performance record

**Blocks steps 3–6.** Without it "the same audio" is a claim, not a check.

State: `rust/tools/parity/run_audio_parity.sh` (**executable as of
`check_agents_md.py`**: its own header says `./run_audio_parity.sh --keep` and the
bit was missing until something asked, so the header was a lie for as long as it
has been there; CI has always invoked it through `bash`, so no number moved) and
`audio_baseline.txt` (39 renders recorded and checked), `audio_hash.py` and `audio_baseline.py` behind
them, `--lift` on both harnesses, and `measure_performance.sh` writing a TSV per
commit — both harnesses now take the compiler from `tools/parity/toolchain.sh`,
which asks `bootstrap-toolchain.sh` for the prefix *and* the linker flags, so a
shell that never sourced `.toolchain/env.sh` gets the same compiler rather than a
link error. No number moved: the flags are the ones the wheel always needed. What
the gate found while being built is in §2.3.

### 2.1 What the plan expected, and what was already there

The plan said to extend `script_reference --run` to emit the synthesizer's
samples. It already does: `traceFrames` writes one `audio<i>` row per rendered
sample — the i16 widened to a double, so the RUN gate has been comparing audio
since before this plan existed. The gate reuses those rows. A separate `A,…` line
would have been a second spelling of the same bytes and one more thing to keep
in step.

Two things did have to be added:

- **`--lift <s>`.** The CLI takes it, `script_reference` and `script_trace` take
  `PARITY_LIFT_SECONDS`. The throttle is held where the command line put it until
  that engine time, then released to zero, and both sides evaluate the same
  `step * frame_seconds >= lift` to decide. The application sets two channels
  (the speed control and the plate's position), so the CLI releases both.
- **A frame is a sixtieth of a second.** The trace harnesses advance one
  simulation step per frame, which is what makes the fixtures exact and what the
  RUN and DRIVEN gates rely on — but at that pacing 2 s of engine time renders
  44 101 samples where the application renders 88 207, and `renderAudio` works on
  four-sample blocks instead of the ~735 it sees at playback. `PARITY_FRAME_SECONDS`
  sets the frame on both sides (default: unchanged), and the audio gate runs at
  the application's own 1/60 s. The step 4 kernels vectorise across *output
  samples*; a gate that never gives them a block would not be measuring them.

The ladder's eight speeds are the script's own: `dyno_min_speed` and
`dyno_max_speed` read out of the engine header, eight points between them.

### 2.2 The gate

| | |
|---|---|
| renders | 13 engines × {pull, decay, 8-point ladder} = **39** |
| runs | 130 per side (the ladder is eight renders per engine) |
| samples | 5 056 230 per side, over the matrix (13 × 8 s of engine time) |
| cost | 16 min 15 s to record (includes the oracle's build); 13 min to check |

Each render is compared three ways:

1. **port against the reference**, line for line — the whole trace, not only its
   audio. A change that moves the sound usually moves what led to it, and the
   first differing line says more than a hash.
2. **the port's samples against `audio_baseline.txt`**, one sha256 per render.
   This is the promise: the comparison that survives both sides changing
   together, and the one a step 3–6 change has to keep passing.
3. **per-second sha256s** (44 100-sample windows), so a failure names the second
   of audio that moved instead of saying that a two-second render differs.

The baseline is only rewritten by `--record`, and `--record` refuses to run
without `--reason "…"`; the reason and the commit are written into the file's
header. A refresh therefore arrives as a diff with a sentence attached to it.

Two of the thirteen never fire inside the pull's two seconds — the Merlin and
the radial-9 are heavier than the starter — so on those two `pull` and `decay`
record the *same* stream, and it is the ladder, where the dynamometer pins the
speed and the ignition brings the cylinder in, that exercises them. The baseline
shows it: identical sha256 for the two modes on those two, different on the other
eleven. The Kohler was a third until the governor port closed §2.3; it catches
now, and its `pull` and `decay` hashes are different like the other ten's.

### 2.3 The gap the gate found

**State:** closed. The port had no `__engine_sim__governor` class at all — no
graph spec, no evaluate arm, no throttle object built — so its Kohler ran with
the intake plate frozen where `Intake::initialize` left it while the reference
ran a real `Governor`. The port now builds the same object the reference does;
`KNOWN_PARITY_GAPS` in `run_audio_parity.sh` is empty, the baseline was
re-recorded with that reason in its header, and all three drives match row for
row. What follows is what the gap looked like while it was open, and the
diagnosis it suggested — which was wrong in a useful way: the harness channel
was reaching exactly the object it always reached, there was just no governor
on the other end of it.

The reference and the port disagree on one of the thirteen engines,
`atg-video-1/02_kohler_ch750`, in all three drives — and the shape of it says
where to look:

| run | first differing row | pacing |
|---|---|---|
| Kohler, pull, 2 s | frame 53 (`intake_pressure`) | 1/60 s frames |
| Kohler, pull, 2 s | frame 30 074 (`runner_pressure`) | one step per frame |
| Kohler, pull, 2 s, `PARITY_IGNITION=0` | **none: identical** | both |
| Kohler, pull, 2 s, starter never released, ignition on | differs | 1/60 s frames |
| the other twelve engines, all three drives | none: identical | both |

The mechanism is visible in the trace: on the Kohler the **reference lights
cylinder 0 at frame 15** and the engine runs up to 2 349 rpm, while the port's
`chamber_lit` stays zero for the whole two seconds and it reaches 1 419 rpm — the
port is motoring an engine the original is running. In the application's own path
the port does fire it (`engine-sim-cli … --throttle 1 --seconds 2` reaches
4 605 rpm), which is the shape of a bug in how the harness's single channel —
`setSpeedControl` alone, exactly what `traceFrames` drives — reaches the throttle
on this engine's linkage. That is the follow-up's first question.

Ignition off and the two sides are identical for two seconds; ignition on and
they part company within about a second of the first cylinder firing, at either
frame pacing. So the difference is in combustion — the one path the existing
gates only ever entered for half a second of cranking, and never with a firing
engine at the application's pacing. It is older than this gate and is **not**
fixed here: the gate lists the engine in `KNOWN_PARITY_GAPS`, still renders it,
still hashes it and still fails if its samples move, and fails the other way
too — if the engine starts matching the reference, the gate fails and says to
take the entry out. That is how this section ended: the governor port made the
two sides match, the gate failed in the second direction, and the entry came
out.

**Additional topology coverage:** `run_audio_parity.sh` also adds 60-frame
(1 s) `pull` checks via `TOPOLOGY_PULL_ENGINES` for the remaining 12 repository
assets (`02_subaru_ej25_uh`, `2jz`, `odd_fire_v6`, `06_even_fire_v6`, `gm_ls`,
`lfa_v10`, `ferrari_412_t2`, `audi_i5`, `bmw_M52B28`, `chevrolet_chev_truck_454`,
`chevrolet_engine_03_for_e1`, `kohler_kohler_ch750`), extending
`rust/tools/parity/audio_baseline.txt` to 51 baseline rows (142 runs / 5 640 098
samples, all 44 earlier rows unchanged), alongside Group 10 governor parity
traces in `run_drivetrain_parity.sh`.

### 2.4 The gate was tested against a build that is wrong

A gate nobody has seen fail is a guess. The synthesizer was perturbed by one
least-significant bit on **one sample**, 60 000 samples into the stream (~1.36 s),
and the gate was run on one engine:

```
   atg-video-1_06_subaru_ej25 pull (pull): 45 rows differ, the first:
FAIL: atg-video-1_06_subaru_ej25 differs from the reference in 2 of 3 drives
FAIL: atg-video-1_06_subaru_ej25 pull: audio differs in second 1 (samples 44100..88199)
FAIL: atg-video-1_06_subaru_ej25 decay: audio differs in second 1 (samples 44100..88199)
```

Both halves fire — the row-for-row comparison against the reference, and the
baseline comparison — and the second half names the second of audio, not just the
file. Reverted, the same run is clean again. An earlier accident made the same
point by chance: a stale oracle that had linked the platform's `sin` instead of
the archive differed from the port in the last bits of `crank_v_theta` at frame 0,
and the gate caught that too, which is why it now refuses a `script_reference` it
can prove is not linked against `engine-sim-maths`.

### 2.5 The performance record

`measure_performance.sh` now writes `tools/parity/perf/<git-sha>.tsv` — one row
per asset, with engine seconds, audio seconds, both loops, both real-time
factors and samples per second — plus a header naming the CPU and the commit
(`-dirty` appended if the tree was dirty when it ran). That file is the "before"
of every later step: the numbers are quoted from it, and each step's PR quotes
the row before and the row after.

Step 2 records two of them: `perf/51300e3.tsv` (the master this step starts from)
and `perf/8dfa0b4.tsv` (this step's commit). No engine code changed between
them, and that is what makes the pair useful — it measures the *noise*:

| | mean port RTF | port loop, `main.mr` | radial_9 | merlin_v12 |
|---|---|---|---|---|
| `51300e3` | 0.796 | 2 323 ms | 3 069 ms | 3 066 ms |
| `8dfa0b4` | 0.768 | 2 442 ms | 3 204 ms | 2 804 ms |

−3.5 % on the mean, up to ±9 % on one asset, with nothing changed. That is the
floor every before/after table in steps 3–6 has to clear before it means
anything: a change that lands inside ±9 % on a single asset of a single run has
not been measured, it has been sampled. Both runs: 21 assets, 2 s of audio each,
port ~0.76× real time against the original's ~0.64×, slowest asset 0.59×.

**`--wav /dev/null` fix (`measure_performance.sh`):** After `export.rs` rejected
non-regular file targets (`88f233b`), `measure_performance.sh`'s `--wav /dev/null`
flag caused `engine-sim-cli` to fail silently and emit `loop_ms=0` (`1ms` /
`2000.00 x real time`), while `worst_rtf=99` left the slowest asset unnamed and
the TSV header omitted the tenth `port_over_orig` column. Removing `--wav /dev/null`
(matching `script_reference --bench`), validating non-empty timing/sample
output, initializing `worst_rtf` dynamically, and adding `port_over_orig` to the
header restores accurate measurement on `2f71951` (`Intel(R) Xeon(R) Processor @
2.60GHz`, `PERF_REPEAT=3`, 26 assets × 2 s audio): **port 2.00× real time vs
original 0.75× (2.67× faster overall), slowest asset `07_audi_i5` at 1.66×**.

### 2.6 Durations, not frame counts

A frame is one simulation step, so a count of frames is not an amount of engine
time. `DRIVE` and `DRIVEN` asked for 20 000 of them, which was 1 s on the 20 kHz
assets and 0.5 s on the 40 kHz bike, and the gates' own comments said "two
seconds" either way. The worse half was the starter: `DRIVEN` releases it after
one second, which on a one-second window is the last frame, so the gate had only
ever traced an engine *overpowering a connected starter* and never one running
free of it.

Both gates now take seconds and ask the engine for its own frequency
(`frames_for` — the rule `RUNNING` already used after its fixed 8 000 frames
turned out to be 0.20 s on one engine and 1.14 s on another). The windows are two
seconds, so the release at one second sits inside the run:

| gate | before | after |
| --- | --- | --- |
| `DRIVEN`, `main.mr` (20 kHz) | 20 000 frames = 1 s, starter released on the last frame | 2 s, starter released at 1 s |
| `DRIVE`, the bike (40 kHz) | 20 000 frames = 0.5 s | 2 s |
| `DRIVE`, the two fixtures (20 kHz) | 20 000 frames = 1 s | 2 s |
| `RUNNING`, 20 engines | 0.5 s, computed inline | 0.5 s, same helper |

Identical on both sides at the new length: `DRIVEN` 1 616 501 checkpoints, the
bike's drive 3 056 459, the two fixtures 1 616 501 each, `RUNNING` unchanged. The
script suite goes 270 s → 291 s; one drive run on the port is 2 133 ms for
1 616 501 checkpoints (it was 930 ms for 764 159, on the same box).

The header of that script also carried the `OPTIMIZE` paragraph twice, called the
three `DRIVE` scripts "two", and reported eleven engines catching inside the
`RUNNING` window where the gate says thirteen (`mr-interpreter-plan.md` §8.8) —
all of it the same class of error as the frame counts, which is why the durations
were fixed first.

### 2.7 The all-engine sweep, and a gate that had never been in gear

The last piece of `docs/next-steps.md` §3 is the wide version of `DRIVE`: every
engine through its own gearbox for half a second of engine time. Two things came
out of it, and the first was already wrong before the sweep existed.

**`DRIVE` ran in neutral, and said it did not.** `drive_one` passed the gear and
the clutch as `${DRIVE_GEAR:+PARITY_GEAR=$DRIVE_GEAR}` in the command's
assignment prefix. A word produced by expansion is not an assignment word: with
the variables set, bash took `PARITY_GEAR=1` for the command name and the port
never started (`PARITY_GEAR=1: command not found`); with them unset, as they were
in this script, the expansion vanished and every drive ran with the transmission
in the neutral it starts in. Step 2's comment — first gear, clutch out, wide open
— described a run that had never happened, and the gear ratios never reached a
trace. `env` takes the assignments now, and the three deep drives do run in first
gear: all three still match the original (3 056 459, 1 616 501 and 1 616 501
checkpoints), so the transmission under load is verified for the first time
rather than assumed.

**The sweep.** `DRIVE_ALL` drives all twenty assets for 0.5 s of engine time each
and compares `crank_theta`, `crank_v_theta`, `crank_cycle_angle`, `dyno_torque`
and `frame_steps`. It needs `PARITY_FIELDS` on both sides (§3.3): a trace is
mostly audio — half a second of engine time is eleven thousand sample lines per
side — so the subset is what makes twenty of them affordable. Both tracers
already emitted every line through one `emit`, so the filter is one function in
`core_trace_common.h` and one in `trace.rs`; unset means every field, which is
every gate that existed before it.

| | checkpoints | note |
| --- | --- | --- |
| the sweep | 12 718 – 100 057 per engine | 20 engines, all identical |
| its cost | 41 s | the suite goes 291 s → 332 s |

## 3. Bounds checks and the linearised shift register

**State:** `done` (`fbc3ef2`). Cheapest of the four kernels; bookkeeping
only, no arithmetic reordered.

### 3.1 What changed

The convolution kept its history in a ring of `sample_count` and walked it with a
split loop: taps before the wrap read `register[offset + i]`, taps after it read
`register[i - (count - offset)]`. Every read was bounds-checked, the split was a
branch in the middle of the hot loop, and the offset update was a `%`.

The register is now stored **twice**, back to back. A sample is written at
`offset` and again at `offset + count`, so the `count` samples the next output
needs are one contiguous run, `register[offset..offset + count]`, and:

- every tap loop is `response.iter().zip(window)` — two slices whose lengths the
  bounds checker can see agree, so there is no check inside the loop;
- there is no second loop and no branch at the wrap;
- the offset update is `offset - 1`, wrapped by a comparison rather than a `%`;
- `f_two`'s `offset == 0` fallback disappears: `y` used to have to go to
  `count - 1`, which a ring can only express as "just before zero".

Cost: 4 bytes a tap, so 80 KB per filter at the 10 000-tap clip the engine
imposes, and the register's footprint doubles (two copies are live at once).

### 3.2 Why no output bit can move

Every tap `i` still contributes `h[i] * x[s-i]`, and each accumulator still adds
its terms ascending, starting where it started before: `f`'s single chain is
`taps()`; `f_two`'s and `f_pair_two`'s second-sample chains still take `h[0] * y`
first and then walk one tap behind (`response[1..].iter().zip(window)` stops
exactly one tap early); `f_pair`'s two chains still accumulate independently and
each still runs to its own end. Nothing is reassociated, nothing is widened,
nothing is fused into an FMA.

The `paired_*` unit tests assert bit equality against the single-sample path for
every wrap phase of every length 2..=40 and over the 5 636-tap response
`assets/main.mr` installs, down to `-0.0`. And at the top: `run_audio_parity.sh`
on this commit, all 39 renders —

```
PASS: every render matches the reference, row for row
PASS: 39 renders match the baseline, every sample
```

### 3.3 Measured

`pair_bench`, best of 6-8 runs of each build, builds alternating, this Xeon:

| taps | variant | before | after | change |
|---|---|---|---|---|
| 5 636 | `f` (one chain) | 0.710 | 0.700 | −1.4 % |
| 5 636 | `f_two` | 1.600 | 0.860 | −46 % |
| 5 636 | `f_pair` | 1.390 | 0.840 | −40 % |
| 5 636 | `f_pair_two` (the stereo path) | 0.870 | 0.720 | −17 % |
| 10 000 | `f_two` | 1.670 | 0.870 | −48 % |
| 10 000 | `f_pair` | 1.490 | 0.710 | −52 % |
| 10 000 | `f_pair_two` | 0.870 | 0.780 | −10 % |

`f`'s own chain does not move, which is the expected reading: it is one
dependent add per tap, so the register access was never what it was waiting for.
The interleaved variants are the ones that were paying for the checks and the
split, and at 10 000 taps `f_pair_two` was already fast enough that a tenth is
all the bookkeeping was worth.

**End to end the change is inside the noise, and that is a result too.** Two
independent before/after pairs, each side best of three runs per asset:

| | port total | original total (control) | ratio-of-ratios | mean `port_over_orig` |
|---|---|---|---|---|
| pair 1 | −9.3 % | −6.4 % | **−3.1 %** | — |
| pair 2 | +1.0 % | +0.5 % | **+0.5 %** | 0.8520 → 0.8574 |

The original is the same binary in both runs, so the second column is the
machine's drift during the session — six percent between two runs an hour apart.
Read against it, the port moved by −3.1 % and then by +0.5 %: the honest summary
is "not resolvable with this method", not "3 % faster". The filter loop says
10-17 % on `f_pair_two`; the frame says nothing at three repeats, because the
convolution is a fraction of it and the method's resolution is about ±5 %.

That is why `measure_performance.sh` grew two things in this step: `PERF_REPEAT`
(best of N — one run per asset swings ~10 %, wider than any change steps 3-6 is
expected to make) and the `port_over_orig` column (the port's loop over the
original's, measured next to each other, which cancels the drift). Steps 4-6
quote that column, and a change that moves it by less than a few percent is not
measured yet, whatever it does in a microbenchmark.

Accept: contract above, audio manifest byte-identical — met
(`paired_*` unit tests, 39/39 renders against both the reference and the
baseline).

## 4. SIMD across output samples

**State:** `done` (`9791fea`, merged as `0a216c0`; §4.4 is the fix). The main win: eight *output
samples* at a time, one per lane, the tap broadcast to all eight.

### 4.1 What changed

Step 3's doubled register is what makes this possible: the `count` samples the
next output needs are one contiguous run, so a tap is one value broadcast against
eight neighbouring outputs. Lane `j` is the output for sample `s + j`, and its
sum is

```text
out(s+j) = h[0]*x[j] + h[1]*x[j-1] + ... + h[j]*x[0]      the head
         + h[j+1]*w[0] + h[j+2]*w[1] + ...               ascending taps
```

`ConvolutionFilter::f_multi::<LANES>` is that loop in plain scalar Rust and runs
on any machine; `f_multi8` calls `f_multi8_avx2` when the response is at least
eight taps and `is_x86_feature_detected!("avx2")`, and `f_multi` otherwise. The
head is scalar (lane `j` has at most seven taps there), the main loop is
`_mm256_set1_ps(window[m])` against `_mm256_mul_ps`/`_mm256_add_ps`, and the
`LANES - 1` tails — the taps the shortest lane runs out of first — are added
after it, still per lane and still ascending. `push_multi` writes the eight new
samples into both copies of the register and advances the offset eight times.

In the synthesizer, `render_audio_eight` and `render_audio_eight_stereo` take the
`rand()` draws in the reference's order (sample by sample, channel by channel
within a sample), run `finish_sample` once per sample in order, and so advance
every stateful filter in the chain — jitter, DC, derivative, air noise, the
shared low pass, the leveler, the antialiaser — exactly as the one-sample path
does. Only the convolution is batched. `render_block` takes the eight-lane path
when the response is long enough for it and eight samples of the block are left;
the 2- and 1-sample paths still cover what remains.

Eight lanes, not 2/4/8: the width is a `const` parameter of `f_multi`, so a
narrower instantiation is a one-line change, but nothing needs one. Two lanes
would be `f_two` with extra steps, and this machine has AVX-512 as well as AVX2;
§1 of `docs/toolchain-performance.md` is why the wider register is not used —
`target-cpu` flags bought nothing on top of fat LTO and are not portable, and the
dispatch here is a run-time check, not a build default.

### 4.2 Why no output bit can move

Each lane accumulates its own taps, in `f`'s order, starting from zero, ending at
the same tap. The lanes are *different sums*, not one reassociated sum: the order
inside a lane never changes, whatever the width. That is exactly the line that
permits this and forbids two neighbours —

- **FMA** would round `h[k] * x` + accumulator once instead of twice, so the
  kernel uses `_mm256_mul_ps` followed by `_mm256_add_ps` and never
  `_mm256_fmadd_ps`. The target feature is `avx2`, not `avx2,fma`, and the
  multiply and the add stay separate intrinsics; the unit test below would catch
  a fused pair on the last bit.
- **partial sums** would change one lane's own order, so there are none: the head
  is added in order, then the main taps ascending, then the tails.

`multi_lane_kernels_are_bit_identical` runs eight successive samples through
`f_multi` and `f_multi8` on responses of 1, 2, 7, 8, 9, 13, 16, 40, 5 636 and
10 000 taps — the lengths that take the fallback, every wrap phase of the short
ones, and the two sizes the engine actually installs — and requires every lane to
be bit-equal to the value eight successive `f` calls return.

The wiring is where the risk actually is, because the chain around the
convolution is stateful and the draws are ordered. Three things hold it:

- the gate: `run_dsp_parity.sh`, 21 375 filter outputs bit-identical, and
  `run_audio_parity.sh`, 39 renders against the reference and the baseline, both
  green on this step's tree;
- an instrumented build, since reverted, confirmed the eight-lane path is
  actually taken for both shapes — `main.mr` is mono with one 5 636-tap response,
  the stereo `atg-video` engines carry two — so the gates were not passing on a
  path that never runs;
- `assets/main.mr` renders 44 100 samples a second in 735-sample frames: 91
  eight-sample batches and a 7-sample remainder per frame, so the batch path and
  the leftover path both run in every frame of every render.

### 4.3 Measured

`pair_bench`, best of six runs of one build, this Xeon, 44 100 samples:

| variant | 5 636 taps | 10 000 taps |
| --- | --- | --- |
| `f` (one chain) | 0.71 | 0.71 |
| `f_two` | 0.71 | 0.71 |
| `f_pair` | 0.71 | 0.71 |
| `f_pair_two` (the stereo path) | 0.65 | 0.64 |
| `f_multi8` (eight lanes) | **0.09** | **0.09** |

ns/tap. The scalar chain moves 1.41 G mac/s, the eight-lane kernel 11.2 G mac/s —
**7.9×**, against the 2.5–4× the plan expected, and 2 022-tap responses give the
same 0.09–0.10 ns/tap, so this is not a long-response effect.

Frame level, `PERF_REPEAT=3`, 21 assets, 2 s of audio each: the before run at
`70561d2`, the after run recorded from this commit as `perf/1a3d219.tsv`. The
`port_over_orig` column — the port's loop over the original's, measured next to
each other, which is what step 3 established as the only comparable number —
moves like this:

| asset | response | before | after | change |
| --- | --- | --- | --- | --- |
| `main.mr` | 1 × 5 636 | 0.986 | 0.824 | −16.4 % |
| `atg-video-1/01_honda_trx520` | 1 × 10 000 | 1.012 | 0.657 | −35.1 % |
| `atg-video-2/06_even_fire_v6` | 2 × 10 000 | 0.701 | 0.523 | −25.4 % |
| `atg-video-2/03_2jz` | 2 × 10 000 | 0.701 | 0.529 | −24.6 % |
| `atg-video-2/08_ferrari_f136_v8` | 2 × 10 000 | 0.725 | 0.588 | −18.9 % |
| `atg-video-2/11_merlin_v12` | 2 × 5 979 | 0.807 | 0.701 | −13.1 % |
| `atg-video-1/03_harley_davidson_shovelhead` | 2 × 5 979 | 0.823 | 0.693 | −15.8 % |
| `atg-video-1/04_hayabusa` | 2 × 2 022 | 0.910 | 0.884 | −2.9 % |

Over all 21: geometric mean 0.8234 → 0.6803, **−17.4 %** (arithmetic mean −16.7 %,
median −18.5 %). The original's own loop moved +0.4 % between the two runs, which
is the drift control the same pair provides; the change is more than forty
times it. The port renders 1.36× real time to the original's 0.91× on the after
run, and the slowest asset goes from 0.93× to 1.16×.

The spread is the response length, and it is the only thing that orders the
table. The four assets that gain 2.9–4.1 % install 1 893–2 022-tap anechoic
responses (`mild_exhaust_0`, `minimal_muffling_03`); the rest group by the length
of what they convolve — 2 × 5 979 taps −13…−18 %, 1 × 5 636 −16…−17 %,
2 × 6 907 −17 %, the 10 000-tap clips −19…−25 %, and the one mono 10 000-tap
engine at −35 %. That is the frame's arithmetic: the convolution is a share of
each loop and the change cuts the convolution, not the simulation, not the
leveler, not the antialiaser. Where the response is a tenth of a second of
history, the remaining chain is most of what is left.

Even so the gain is larger than the 10–15 % the plan predicted, for a plain
reason: the prediction put the filter at ~0.2 s of a ~0.97 s render, and the 8×
then applies to a fifth of the frame, not a tenth. The measured multiple is
itself twice the predicted one.

Accept: contract above, audio manifest byte-identical — met (unit test, 21 375 DSP
outputs, 39/39 renders), and the kernel shows 7.9× where the plan asked for
2.5–4×.

### 4.4 The bug the tests could not see

Step 4 as first written moved 91 612 of 198 595 audio rows on a 120-frame
`honda_trx520` pull, every one of them in `audio*` and every one 1–3 LSB. The
synthesizer's block is 441 samples, and the first differing sample was **440**:
`441 = 55 × 8 + 1`, so sample 440 is the first one the batching can touch at
all. That was the clue, and the cause was underneath it.

`f` writes the new sample at `shift_offset` and *then* steps to
`older(shift_offset)`, which is the reference's order — so the offset names a
write position, and the newest sample in the register sits at `shift_offset + 1`.
`push_multi` stepped first and wrote second, and `f_multi` read its history
window from `shift_offset`. Batch and single were therefore using two different
conventions, one position apart.

Each was exact on its own — that is why nothing caught it. `f_multi` against
eight `f` calls from the same starting state agrees to the last bit for as long
as the run stays inside one convention: 800 rounds × 8 lanes, on responses of 1,
2, 7, 8, 9, 13, 16, 40, 5 636 and 10 000 taps, never a differing bit. The
disagreement needs a *transition*, and the synthesizer makes one at the end of
every block: whole batches of eight, then the remainder one sample at a time.

The fix is two lines and no arithmetic: `push_multi` writes then steps, and
`f_multi`/`f_multi8_avx2` read the register from `shift_offset + 1`. The lanes,
the tap order, the head and the tails are untouched, so the kernel numbers in
§4.3 stand.

Two tests now hold it, and both fail on the old code:

- `batches_and_lone_samples_can_be_mixed` (`dsp.rs`) interleaves batches of
  eight with lone samples in both orders, on the response lengths above. On the
  old code it fails on the first lone-sample-into-batch transition.
- `every_batching_width_renders_the_same_audio` (`synth.rs`) renders the same
  40 blocks of 100 inputs at widths 8, 2 and 1 — 55 batches and a one-sample
  remainder per block — over a 10 000-tap response, mono and stereo, and
  requires the three to agree sample for sample. On the old code it reports
  `eight-wide and two-wide disagree at sample 440`.

The gates, all four, re-run on the fixed tree (`rustc 1.88.0`):
`run_dsp_parity.sh` 21 375 outputs, `run_core_parity.sh` 89 640 checkpoints over
2 000 steps, `run_script_parity.sh` every gate including DRIVEN (808 301
checkpoints of a running engine), and `run_audio_parity.sh` 130 runs /
5 056 230 samples with 39/39 renders matching the baseline and the one known
reference gap (`kohler_ch750`, §2.3) unchanged.

Worth recording because it cost a session: this was diagnosed for a while as
"1.88 codegen differs from the 1.100 the numbers were recorded on", because the
same source passed the gates under one toolchain and failed under the other.
It was not the toolchain. The source was wrong on both, and the earlier
passing run predates the batching.

Re-run at the pin (`rustc 1.100.0`, installed from PyPI — `docs/toolchain-performance.md`
§15), 2026-11-30, same four gates on the tree this section was merged as: the 13
script gates including DRIVEN's 808 301 checkpoints, `run_dsp_parity.sh` 21 375
outputs, `run_core_parity.sh` 89 640 checkpoints over 2 000 steps, and
`run_audio_parity.sh` 130 runs / 5 056 230 samples with 39/39 renders matching.
The counts are the 1.88 run's, bit for bit, on the compiler the project actually
pins — which is the point: the earlier sentence says the toolchain was not the
cause, and this is what that looks like when it is checked rather than assumed.
`kohler_ch750` remains the one known reference gap. The 1.100 build needs two
linking flags the npm toolchain does not (§15); linking options do not change
codegen, and 21 375 / 89 640 identical outputs are how that was confirmed.

## 5. Threads across channels

**State:** `done` (`0384c54`). The plan expected "up to 2×"; the measurement says
4–6 % on the stereo assets and nothing on mono. The reason is in §5.3, and it is
step 4's own success.

### 5.1 What was actually coupled

The block looked like one loop. It is three, because the chain around the
convolution is coupled in three different ways, and only one of them tolerates a
different order:

| phase | what it touches | reorderable? |
| --- | --- | --- |
| input | one shared `Rng` — two draws per sample, in channel order — and one air-noise low pass shared by both channels | no |
| convolution | one shift register per channel, and nothing else | yes, but only across channels |
| tail | one antialiaser and one leveler for the whole synthesizer | no |

`render_block_with_threads` is those three loops over a block of scratch, and the
split had to come first and on its own: the input filters and the convolution
filters are disjoint state, so generating a block of input ahead of the
convolution cannot move a bit — but that is a claim to be tested, not assumed,
and `every_batching_width_renders_the_same_audio` (8, 2 and 1 wide, mono and
stereo, remainder included) is what tested it before any thread existed.

Phase B's threads are safe for a reason worth writing down, because "it is
parallelisable" is not one: `filters[0]` and `filters[1]` are disjoint,
`block_inputs` is read-only there, the two halves of `block_conv` are disjoint,
and no sum crosses channels. The cross-channel sum belongs to phase C, in order,
after the join. The old stereo `f_pair_two` pass became one `f_multi8` per
channel: exact for the same reason `f_multi8` is — one lane, one sum, in `f`'s
order — and it lets each channel pick its own width instead of the pair taking
the smaller of the two.

### 5.2 The gate

- `every_thread_count_renders_the_same_audio` (`synth.rs`): 40 blocks of 100
  inputs over 10 000-tap responses, mono and stereo, at 1, 2 and 4 threads, every
  sample equal. Four is deliberate — a stereo synthesizer has two channels, so
  the extra two must change nothing at all.
- `every_batching_width_renders_the_same_audio` across the new phase boundary:
  widths 8, 2 and 1 still agree, which is a stronger statement after the split
  than before it, because a batch of eight now has to meet a separate tail loop.
- `run_audio_parity.sh`: 39/39 renders match the reference after the split.
- 260 tests, 0 failed.

### 5.3 Measured, and why it is not 2×

`engine-sim-cli --seconds 1`, best of five, alternating, one session. "1 thread"
is `taskset -c 0`, which is also how `available_parallelism()` is made to report a
single core, so the comparison is the same code with and without the second one:

| asset | 1 thread | 2 threads | |
| --- | --- | --- | --- |
| `atg-video-2_09_radial_9` (stereo) | 1.003 | **0.944** | −5.9 % |
| `atg-video-2_12_ferrari_412_t2` (stereo) | 0.743 | **0.712** | −4.2 % |
| `main.mr` (mono) | 0.781 | 0.776 | −0.6 %, noise |

The plan's "up to 2×" was a guess about phase B's share of a block, and it was
wrong because step 4 worked: eight-wide convolution made the convolution the
cheapest per-tap thing in the renderer — 0.09 ns/tap, ~0.8 ms per block rather
than ~8 — so halving it buys a few percent of a block.

### 5.4 Where the rest of the render actually goes

Threading phase B was the last thing in the *synthesizer* worth a thread, and the
reason is not that phase B is small inside the synthesizer — it is ~90 % of it —
but that the synthesizer is small inside the render. One thread, 2 s of audio,
instrumented build (`Instant` around each phase, reverted afterwards):

| share of wall time | `radial_9` (9 cyl) | `main.mr` (4 cyl) | `412_t2` (12 cyl) | `f136_v8` (8 cyl) |
| --- | --- | --- | --- | --- |
| fluid — 8 sub-steps per step | 45 % | 66 % | 46 % | 53 % |
| constraint solve | 42 % | 24 % | 43 % | 34 % |
| synthesizer, total | 9 % | 5 % | 8 % | 9 % |
| … of which convolution (phase B) | 8.7 % | 4.9 % | 7.0 % | 8.8 % |
| … of which input + tail (A + C) | 0.5 % | 0.4 % | 0.6 % | 0.5 % |
| engine update, vehicle, dyno, staging | 2 % | 3 % | 2 % | 2 % |

So the threadable share of the whole render was ~5–9 %, and step 5 took half of
it. What is left does not take a thread, for two different reasons:

- **the constraint solve is order-dependent.** It is one sequential pass over one
  shared impulse state, visiting constraints in a fixed order; reordering that
  visit changes the answer, which is item 4's premise. There are no independent
  islands here either — engine, dyno and vehicle are one coupled island through
  the crankshaft.
- **the fluid work is too fine to hand out.** It is ~50 µs per simulation step
  *before* it is split: 8 sub-steps of ~6 µs, each a pass over 2 exhaust systems,
  1 intake and 9–12 chambers that all read and write the same plenum and exhaust
  state, in that order. Per unit it is ~0.5 µs; a thread handed 0.5 µs of work
  spends more time on the handoff than on the work.

The only coarse independent units are the 2 exhaust systems (~3 µs per sub-step)
and the intake. A 2-way split of a 45 % share at that granularity, with a
persistent pool, has a paper ceiling near 20 % on 2 cores and little chance of
reaching it. That is why step 6 is SIMD and not threads.

**Correction.** An earlier version of this section said what remained was the
per-sample input chain and the tail, and handed them to step 6. The profile says
they are 0.5 % of the render — the smallest line in the table above. They are
also deliberately sequential (a shared `Rng`, one shared noise filter, one shared
antialiaser), so there is nothing there for a thread to take even if it were
worth taking.

That is the useful result. Threading across channels was the only structurally
free change left in the synthesizer, it is worth ~5 % on the assets that have two
channels, and it is done. The next lever is not another thread — it is the
per-sample chains, which is step 6's question in a different place.

### 5.5 The block on a worker

**State:** `done` (`9876088`). The reference runs `Synthesizer::renderAudio` on a
dedicated thread; the port rendered it inline, which is what made its output
reproducible. Both are now possible at once.

**What moves.** The synthesizer moves *whole*: swapped into the job at dispatch,
swapped back at collect, so exactly one thread owns it at any moment — no
aliasing, no `unsafe`, no lock held while rendering.

**What does not move, and why.**

| shared | risk | this |
| --- | --- | --- |
| the `rand()` stream | ignition draws from it too; the reference consumes it as "frame *k* ignitions, then block *k* audio" | the block's draws are taken on the frame thread in that order and handed over |
| the input ring buffer | written by the physics, read by the renderer | the frame's samples are staged and flushed at `collect_audio_block`, **before** `end_frame` |
| `get_latency`, `set_input_sample_rate` | `start_frame` runs while a block is abroad | latency mirrored at `end_frame`; the rate deferred to collect |

The flush position is the subtle one. `write_input` resamples against the ring
buffer's *write index*, so writing a frame's samples after `end_input_block` has
removed the previous block is a different arithmetic, not a different order. The
first version flushed at dispatch and every block length drifted (810 samples
became 1619); flushing at collect — the last moment the synthesizer is back before
`end_frame` consumes the block — is byte-identical.

`rendered_samples` is the run loop's counter rather than the audio it has read:
with a block in flight, a loop watching collected samples dispatches one block too
many.

**Gate.** Byte-identical WAVs on `radial_9`, `f136_v8` and `main.mr`;
`prepared_noise_renders_the_same_audio_as_the_stream` at unit level (261 tests);
all four gates on the overlapping path — script, dsp 21 375, core 89 640, audio
39/39 over 5 056 230 samples.

**Measured**, 2 s, best of five alternating, inline vs overlapping, one binary:

| asset | inline | overlapping | |
| --- | --- | --- | --- |
| `radial_9` (9 cyl, stereo) | 1.844 | **1.616** | −12.4 % |
| `f136_v8` (8 cyl, stereo) | 1.793 | **1.680** | −6.3 % |
| `main.mr` (4 cyl, mono) | 1.578 | **1.503** | −4.8 % |

That is most of what a two-stage pipeline can give, because the synthesizer is
5–9 % of a frame (§5.4) and a chain of two stages saturates at two cores: more
cores do not deepen it. What they do buy is that the synthesizer's own phase-B
threads (§5.2) stop competing with the simulation for the same core — which is why
they stay, even though on two cores they are worth nothing on top of the overlap
(measured: −0.9 %, i.e. noise).

The library defaults to inline, so every trace and gate recording made before this
commit still describes the default library behaviour; the CLI defaults to the
overlapping renderer and takes `--no-async-audio` for the other path.

The ordering came out of throwaway experiments on every remaining candidate
(fluid split, chamber split, persistent pool, pipeline); the numbers are in
`rust/tools/parity/perf/thread-experiments-2026-11-30.tsv`, uncommitted by
deliberate choice, as with the other perf records.

## 6. SIMD across chambers (gas dynamics)

**State:** `in progress` — 6a, the measurement, is done (below). No code has
changed yet.

### 6.0 What the step assumed, and the two corrections

The plan's picture was "eight chambers, one per lane". Neither half of that
survives contact with the code:

- `fluid_simulation_steps = 8` is eight sub-steps *in time*, not eight lanes.
- The 8–12 `CombustionChamber`s are not independent. They share one intake
  plenum and one or two exhaust systems, and `chamber.flow` visits them in a
  fixed order, each reading what the previous one wrote. That is the physics,
  not an artefact of the loop: a plenum's pressure falls as each cylinder draws
  on it, and a collector's pulse arrives at the next cylinder's primary. It is
  why a V8 sounds like one engine and not eight singles.

The measurement that goes with it: a two-thread chamber split ran 11–17 % faster
and changed 59–99 % of the samples. Vectorising the same split is that same
reordering in different clothes.

So the question narrows: with the visit order fixed, is there arithmetic *inside*
one chamber's flow that can be done 2–4 at a time — or not done twice at all?

### 6.1 What the gas path costs (6a)

**Method.** A sampling profiler in the style of the step-5 experiments: one
simulation step in 64 is instrumented, everything inside it records into a slot,
probes outside a sampled step cost one relaxed load. 2 s of engine time at 60 fps,
`--throttle 1`, `--no-async-audio` so the numbers are one thread's. The patch is
throwaway and is not in the tree; the run is in
`rust/tools/parity/perf/fluid-profile-2026-11-30.tsv`, uncommitted like the other
perf records.

**Share of one simulation step**, probe cost removed (four assets, cylinders in
brackets):

| slot | radial_9 (9) | f136_v8 (8) | merlin_v12 (12) | main.mr (4) |
| --- | --- | --- | --- | --- |
| constraint solve + wall forces | 26 | 22 | 20 | 14 |
| **fluid loop** (8 sub-steps) | **72** | **76** | **78** | **85** |
|  ├ `chamber.flow` | 66 | 68 | 73 | 73 |
|  │  ├ 4 exchanges + dissipate | 46 | 51 | 51 | 51 |
|  │  ├ 3 × `update_velocity` + dissipate | 4.3 | 4.8 | 5.1 | 4.7 |
|  │  ├ preamble: wall, blowby, `flow_env` | 5.4 | 1.2 | 5.8 | 5.5 |
|  │  └ burn / flame tail | <1 | <1 | <1 | <1 |
|  ├ `exhaust.process` | 3.2 | 4.1 | 2.5 | 3.8 |
|  └ `intake.process` | 2.6 | 2.9 | 2.2 | 5.6 |
| inside the exchanges: `GasSystem::flow` | 37 | 41 | 40 | 43 |
|  └ `flow_rate` | 14 | 15 | 15 | 17 |
|  │  └ `powf` | 4.4 | 3.7 | 4.7 | 4.8 |

This is §5.4's finding against a smaller denominator: §5.4 measured the fluid
against a *frame* (45–67 %), which also renders audio; here it is against a
simulation step. Same shape, larger share.

**Per call**, from the same run: `GasSystem::flow` 237 ns, 4.8–6.1 M calls per
2 s; `flow_rate` 90 ns, about a third of it; `powf` 30.8 ns. The last one is
checked twice: the profile agrees with a standalone microbenchmark once the
probe's own ~30 ns is removed, and the two were measured independently.

**Two facts that are not from the profiler.** `flow_rate` is called 1.21–1.23
times per exchange — the fifth comes from `flow_env`, the piston blowby in the
preamble — and 93 % of those calls take the unchoked branch, so nearly every
exchange pays a `pow`.

And the disassembly of the clean release binary:

| function | instructions | `divsd` | `sqrtsd` | `call` | 2-wide SSE |
| --- | --- | --- | --- | --- | --- |
| `GasSystem::flow` | 698 | **36** | **6** | 1 (`pow`) | 7 `mulpd`, 3 `addpd` |
| `GasSystem::update_velocity` | 356 | **23** | **4** | 0 | — |

That is the shape of the whole step: not call overhead, not memory, not
mispredicted branches to any great degree — a chain of dependent divisions and
square roots on `f64`, with one transcendental per exchange.

**Where the probes lie.** A probe is two `Instant::now()` calls, and inserting
one into the hot path also stops the inliner and the CSE pass from working across
it: the instrumented build's wall clock is 1.45× the clean one, and its `step`
slot 1.85×. So the fine-grained rows are upper bounds, and their *ordering* is
the finding rather than the percentage. The table's coarse rows (solver, fluid
loop, the three sub-loops) carry one probe per sub-step and are within a few
percent of the truth.

### 6.2 The lever the profile actually names

Not lanes. `update_velocity` calls `dynamic_pressure` four times with four
directions, and each call recomputes the same `1 / mass`, the same `pressure()`,
the same `approximate_density()` and the same square root — the state is
identical between them. The compiler does not merge them (4 `sqrtsd` and 23
`divsd` in a function that needs one square root and a handful of divisions say
so, probably because the four calls sit behind their own early-out branches).
`GasSystem::flow` has the same redundancy in smaller pieces: mass and its
reciprocal read several times per side, `bulk_kinetic_energy` recomputing what
`mass()` just answered.

Hoisting those is **exact**: the same expressions on the same inputs, evaluated
once instead of four times, in the same order. No bit can move, and the argument
for that is the source line rather than a trace.

The one thing that is *not* available is also now measurable: `pow` is 30.8 ns,
93 % of `flow_rate` calls need it, and it is 4–5 % of a step. There is no exact
shortcut — the exponent `1/hcr` is not a power of two, and `x^(1/hcr)` as
anything other than `pow` changes the last bit. It stays.

### 6.3 SIMD, if 6b leaves anything worth 4-wide

Then, and only then, the lanes: the four `p_sa` products in `update_velocity` are
independent before they accumulate, so four can be computed at once and added in
the original order. Same method as step 4 — straight-line scalars over
independent values, the compiler vectorises, a per-lane equality test proves the
batched path reproduces the scalar one. No intrinsics, `f64`, 2–4 lanes.

The ceiling is honest: `update_velocity` is 4–5 % of a step, so 6c is worth a
percent or two at best, and whatever it saves must survive the same gates.

### 6.4 The order of work

1. **6b-1** `update_velocity`: one square root, one `1/mass`, one pressure, one
   density, passed to the four directions. Measured slot 4.3–5.1 %. **Done as an
   experiment, reverted: bit-identical, and worth nothing measurable — §6.6.**
2. **6b-2** the preamble's `flow_env` (blowby): 5.4 % on `radial_9`, 1.2 % on
   `f136_v8`. The same shape as 6b-1, and §6.6 is the reason to expect the same
   answer; it stays in the plan only so that the expectation is written down.
3. **6b-3** the transfer stage of `GasSystem::flow`: 36 divisions per exchange.
   Only the repeated reads go; anything that needs the post-transfer state
   (`c_source`, `c_sink`) must stay where it is.
4. **6c** the 4-wide products, if 1–3 leave them worth doing.
5. **6d** report, or stop.

Each step: one commit, bit-identical WAVs on `radial_9`, `f136_v8` and `main.mr`,
the four gates, 261 tests, and the perf record before and after. If the whole of
6b and 6c does not clear ~5 % of a step, the step closes as *measured, not worth
it*, with the numbers — the same outcome discipline as the thread experiments.

### 6.5 What is out of scope here

The constraint solve is 14–26 % of a step, above everything in the fluid except
the exchanges themselves, and it is a different animal: an ordered relaxation
over coupled constraints. If 6b's audit pays, the same audit is worth running
there — as a step 7 proposal, not as a quiet extension of this one.

### 6.6 6b-1, measured: exact, and worth nothing

**State:** done as an experiment and reverted. Nothing from it is in the tree;
this section is what it said.

**What it was.** `update_velocity` asks `dynamicPressure` four times, once per
face, and each call recomputed the same `1 / mass`, the same `pressure()`, the
same `approximate_density()` and the same speed of sound. Hoisting those behind
one shared value, with the four face velocities spelled exactly as the reference
spells them, took the function from **356 instructions / 23 `divsd` / 4
`sqrtsd`** to **321 / 12 / 6**.

**Bit-exactness held, twice over.** A unit test —
`sharing_the_gas_state_across_the_four_faces_changes_no_bit` — transcribes the old
arithmetic verbatim and runs it against the new one over nine gas states (no
moles, no kinetic energy, at rest, flowing each way, both faces, hot, thin,
dense) × three degrees of freedom × four geometries, comparing momentum both ways
and `e_k` with `to_bits`: 108 cases, no bit moved. End to end: WAVs byte-identical
on `radial_9`, `f136_v8` and `main.mr` in both audio modes; script, dsp
21 375 filter outputs, core 89 640 checkpoints and audio's 130 runs /
5 056 230 samples / 39 baselines all green.

**And it bought nothing.** Nine alternating rounds, medians of wall clock, one
binary each:

| asset | inline before | after | overlapping before | after |
| --- | --- | --- | --- | --- |
| `radial_9` | 2 269 | 2 285 (+0.7 %) | 2 055 | 2 060 (+0.2 %) |
| `f136_v8` | 2 002 | 1 986 (−0.8 %) | 1 917 | 1 856 (−3.2 %) |
| `main.mr` | 1 750 | 1 702 (−2.7 %) | 1 635 | 1 625 (−0.6 %) |

The one large reading did not reproduce: `f136_v8` again, fifteen more rounds,
−0.7 % by median and −0.8 % by mean, with 90 ms between its own fastest and
slowest run. Across the six measurements the mean is −1.0 %, two of the six point
the other way, and the run-to-run spread is ±1.5 %. On this machine the change is
not distinguishable from noise.

**Why — and this is the part that governs what comes next.** The four faces'
division chains are *independent*, so the out-of-order engine was already
overlapping them: the function was latency-bound on one chain, not
throughput-bound on four. Removing three copies removed throughput that was
never the constraint, and the compiler spent two extra `sqrtsd` on the way (6 for
4 faces), so the latency chain did not shorten at all.

That is the same shape as 6c's only candidate — the four pressure-surface
products are independent work of exactly this kind, which a modern core already
overlaps. It also sharpens what 6b-3 would have to be: `GasSystem::flow`'s 36
divisions really are dependent (the state changes between groups), so latency
there is real — but every one of them is needed, and the ones that could be
argued about (`c_source`, `c_sink`) are taken *after* the transfer and are
therefore different values from the pre-transfer reads, not the same ones
repeated.

**The conclusion that this suggested was wrong**, and §6.7 is why. What 6b-1
really established is narrower and more useful: *arithmetic* in this model has no
headroom. Every division in the exchange is needed, and the ones that repeat are
already overlapped by the hardware. The search should have turned from making
the arithmetic cheaper to not doing it — which is what the next section does.

The method carries over to step 7 if it happens: read the disassembly, but
believe only the clock, and make the change exact before asking whether it is
fast.

### 6.7 The shut valve: the work that never needed doing

**State:** `done` (`614ae81`). −2.2 % to −5.8 % on three assets, bit-identical
everywhere.

**What it is.** `GasSystem::flow` is the exchange primitive the whole fluid model
is built from: four per cylinder per sub-step, eight sub-steps, 8–12 cylinders.
When a valve is shut, its flow coefficient is zero; `flow_rate` then returns zero
without reading anything, and every term the rest of the function computes is a
product with that zero. The exchange moves nothing — and the reference computes
it anyway. On the assets:

| asset | zero-coefficient exchanges | share of all exchanges |
| --- | --- | --- |
| `radial_9` | 1 364 552 of 4 813 440 | 28.3 % |
| `f136_v8` | 1 743 448 of 5 776 128 | 30.2 % |
| `main.mr` | 1 622 616 of 6 080 456 | 26.7 % |

Returning before the body, nine alternating rounds, medians of wall clock:

| asset | inline | overlapping |
| --- | --- | --- |
| `radial_9` | 2 204 → 2 156 (−2.2 %) | 2 034 → 1 988 (−2.3 %) |
| `f136_v8` | 2 003 → 1 886 (−5.8 %) | 1 819 → 1 735 (−4.6 %) |
| `main.mr` | 1 724 → 1 628 (−5.6 %) | 1 622 → 1 542 (−4.9 %) |

**The sign of the zero, and how the gates earned their keep.** The first version
returned from the top of the function with `0.0`. Every sample of audio was
unchanged; `run_core_parity.sh` was not. The trace records
`chamber_exhaust_flow` as `8000000000000000` — *negative* zero, when the second
system is the higher-pressure one — and 654 checkpoints moved. The guard
therefore sits after `direction` is decided, and returns `0.0 * direction`. This
is the sort of thing that "no bit can move" is for.

**The gate on the claim itself.** `a_shut_valve_is_a_no_op` extracts the body of
`flow` verbatim into the test (the extraction is mechanical, not retyped), runs
it against the guard over four pressure/temperature/momentum cases × two degrees
of freedom, and compares both systems field by field with `to_bits` and the
returned value with `to_bits` — including the case where `direction` is −1. In
the same loop it checks the opposite: with a non-zero coefficient the two paths
agree bit for bit, so the guard is only ever a shortcut.

**The second candidate, measured and rejected.** `flow_env` — the piston-blowby
exchange, once per cylinder per sub-step — has a zero coefficient for **100 %** of
its calls on `f136_v8` and none on the others, which looks like the same win at
one fifth the count. It is worth nothing: +0.4 % on `f136_v8`, −0.1 % to −0.3 %
elsewhere, against a ±1.5 % floor. The body it skips is a couple of divisions and
an early-out, not a transfer. Reverted, and the numbers are in the record because
the next person will have the same idea.

**What that leaves, measured.** Two more inert cases, both counted on the same
four assets: `update_velocity` on a gas whose momentum is exactly zero (0.3 % on
`f136_v8` and `main.mr`, 5.5–7.0 % on the radials and the Merlin) and
`dissipate_excess_velocity` on the same condition (0.3–8.8 %). Each call is worth
about 25 ns when it returns early, so both are bounded by roughly 1 %, and each
needs its own proof of the same kind. They are candidates, not promises.

**The general shape.** This step was named for SIMD and nothing in it was SIMD.
What paid was reading the model for work it declares inert: a shut valve, a
closed port, a coefficient of zero. `GasSystem::flow` was the biggest such site
because it is the hottest function in the port. The next-biggest is the
constraint solve at 14–26 % of a step, where the same question — *which
constraints are slack, and can a slack constraint be skipped bit-exactly?* — has
not been asked yet. That is a step of its own, and it starts with a measurement,
not with a refactor.

**Gates.** script, dsp 21 375, core 89 640, audio 130 runs / 5 056 230 samples /
39 baselines: all green, with `radial_9`, `f136_v8` and `main.mr` byte-identical
in both audio modes.

### 6.8 The audit: every calculation in the path, and whether it is needed

§6.7 found one site by asking a question of one function. This asks it of the
whole path, in a fixed order: **count** how often each site is asked to do
nothing, **size** the prize by deleting the work and timing the result, then
**prove** the skip bit-exact or leave it alone.

**The census.** One instrumented build, counters at every branch-able site, six
engines, two seconds each at 60 fps:

| site | calls per run | provably inert |
| --- | --- | --- |
| `GasSystem::flow` (all four exchanges) | 4.48–6.08 M | **26.7–32.5 %** shut valve |
| `GasSystem::flow_env` (blowby) | 0.64–1.35 M | 0 % on five engines, **100 %** on `f136_v8` |
| `dissipate_excess_velocity` | 4.48–7.09 M | **98.7–100 %** |
| `update_velocity` | 3.20–4.48 M | 0 rows empty; at-rest momentum 0.3–9.0 % |
| `dynamic_pressure` | 21.9–30.4 M | 45–60 % return at `v <= 0` — already handled |
| `c()` | 10.5–16.0 M | never returns early |
| `dissipate_velocity` | **0** | never called |
| `pressure_equilibrium_max_flow` | **0** | never called |
| chamber sub-steps with both valves shut | 0.64–1.35 M | **19.5–37 %** |
| `Intake::process`, `ExhaustSystem::process` | every sub-step | no inert case |
| synthesizer attenuation zero | never | — |
| constraint solve | 15–40 k sub-steps | no inert rows, see below |

**The prizes, measured.** Each row is a separate build, alternating A/B rounds,
medians:

| candidate | prize | verdict |
| --- | --- | --- |
| shut valve (§6.7) | −2.2 … −5.8 % | **landed** |
| `dissipate_excess_velocity` deleted outright | −1.1 … −4.1 % | upper bound |
| `dissipate_excess_velocity` exact fast path | −0.1 … −1.6 % | **landed** |
| `flow_env` guard | +0.4 % on the one engine it fires on | rejected |
| solver scratch buffers reused | **+0.9 … +1.9 %** (slower) | rejected |
| …and the zero-fill also skipped | **+2.3 … +6.2 %** (slower) | rejected |
| `update_velocity` at rest | bounded by the at-rest share | not worth a build |
| dead code (`dissipate_velocity`, `pressure_equilibrium_max_flow`) | 0 | noted, still present |

**`dissipate_excess_velocity`.** Four divisions and a square root per call, to
discover on 98.7–100 % of them that the gas is nowhere near the speed of sound.
The clamp needs `c^2 >= v^2`; substituting `p = 2*e_k/(dof*V)`,
`rho = AIR_MM*n/V` and `v = |momentum|/(AIR_MM*n)`, the volume cancels and the
test becomes

    2*e_k*hcr*AIR_MM*n  >=  dof*|momentum|^2

seven multiplies and a compare, no division and no square root. The margin on
the right-hand side is 1e-9, some 500 000 times the arithmetic's own error, and
it can only ever make the fast path *fail*: anything not proven falls through to
the reference body unchanged, so the skipped work cannot change a decision.
`the_excess_velocity_fast_path_agrees` runs 200 000 randomised states, half of
them deliberately within a few percent of Mach 1, and requires agreement on
every one. Gates and WAVs identical on the assets.

**The solver, and a lesson about "obvious" waste.** The constraint solve looked
like the richest target: it allocated a fresh sparse matrix and a fresh dense
`m x m` matrix on every sub-step (15–40 thousand times per two seconds, up to
36 KB each) and zero-filled both before overwriting every entry. Reusing the
buffers instead made it **slower by 0.9–1.9 %**, and skipping the zero-fill as
well made it **slower still by 2.3–6.2 %**. The likely mechanism is that the
fill is not waste: it pulls the buffer into cache before the multiplication
writes it, and removing it turns those writes into read-for-ownership misses.
What looked like pure overhead was doing useful prefetch. The change was
reverted; the numbers are here so nobody spends a week on it.

**What the audit leaves.** The fluid path is now mostly arithmetic that is
needed, and the two largest remaining sites are the ones that cannot be skipped
by this argument: `dynamic_pressure` (21.9–30.4 M calls, half of them already
returning at `v <= 0`) and `c()` (10.5–16.0 M calls with no early-out), both of
which feed values the solver consumes. The constraint solve has no inert rows:
every constraint participates in every Gauss–Seidel sweep, and the sweep already
terminates on convergence (`min_delta = 0.1`), between 1.5 and 9.9 iterations on
the assets. Skipping constraints would change the answer, which is the one thing
this item forbids.

### 6.9 Nine alternate solutions, measured

The audit named the sites. This turns each of them into a candidate, builds it as
its own binary, and times it against the same baseline — alternating rounds,
three assets, byte-identical WAVs checked **before** any number is believed.

One row is deliberately a no-op: the synthesizer's attenuation is never zero
while an engine runs, so its "skip" branch never fires. It is kept as a **noise
control**, and it is the most useful row in the table: it measures +2.5 / +0.1 /
+1.2 %, which is the floor. Per-asset noise is about ±2 % at nine rounds and up
to ±3 % at five.

| # | candidate | radial_9 | f136_v8 | merlin | verdict |
| --- | --- | --- | --- | --- | --- |
| 1 | solver: a row slice per sweep instead of an index multiply and a bounds check per element | −2.9 % | −4.1 % | −3.4 % | **kept** |
| 2 | `dynamic_pressure`: decide `v <= 0` before the division | −1.3 % | −2.4 % | +0.1 % | **kept** |
| 3 | speed of sound: clamp by multiplying, call `c()` only if the clamp can bind | −3.1 % | −1.1 % | −3.0 % | **kept** |
| 4 | solver: the diagonal reciprocal once per solve instead of per sweep | +0.7 % | −1.0 % | +2.4 % | discarded |
| 5 | `update_velocity`: return when the gas is at rest | −1.2 % | −0.6 % | +1.0 % | discarded |
| 6 | chamber geometry cached per timestep | +0.1 % | −0.3 % | +1.7 % | discarded |
| 7 | intake/exhaust constants cached by throttle, dead `current_afr` removed | +0.7 % | +2.3 % | +1.1 % | discarded |
| 8 | synthesizer attenuation (never fires) | +2.5 % | +0.1 % | +1.2 % | control |
| 9 | solver scratch buffers reused (§6.8: it was already slower) | +0.9 … +1.9 % | | | discarded |

**The three that were kept, together: −8.8 % / −10.7 % / −6.9 %** (nine rounds).
All four gates green and the WAVs identical on every engine tried.

**Why the losers lost.** Two of them (5 and 6) were bounded by construction —
they skip a few percent of calls of a function that is a couple of percent of
the frame, so the prize was under the floor before they were built. The other
two are more interesting: caching the intake's mixtures behind a throttle
comparison (7) and taking the solver's diagonal once (4) each add a branch or an
allocation to a path that runs tens of thousands of times per second, and the
arithmetic they save is smaller than that. The lesson from 6b-1 holds: in this
model, arithmetic that is already overlapped by the hardware is not where the
time is.

**Why the winners won.** Not because they compute less — the numbers are
identical, bit for bit — but because they *address* less. The solver's inner
loop was doing a multiply, an add and a bounds check to reach every element,
several hundred million times per run; a row slice turns that into one indexed
load. `dynamic_pressure` and `c()` are asked to decide things, and both were
doing the expensive part of the work before asking: a division before the sign
test, a square root before a clamp that almost never binds. Compute the decision
first, the value only if it is needed.

**A note on method.** The first build of candidate 1 differed from the baseline
on all three assets. It was not a rounding difference: the slice bound for the
`limits` matrix was written as `2 * stride` instead of `n * stride`, so the
render panicked part-way through and the WAV was truncated. Checking
bit-exactness before timing is what caught it; the timing of a broken binary
looks exactly like the timing of a fast one.

### 6.11 The transpose product: four times fewer comparisons, no bit moved

Item 4 closed with the fluid path. The solver's *other* product had not been
opened: `SparseMatrix::multiply_transpose`, called once per Gauss–Seidel sweep,
15–20 thousand times per two seconds of audio. Instrumented before anything was
written — calls, row pairs, empty blocks, matching block pairs, nanoseconds:

| asset | calls | block pairs compared | empty blocks | matching pairs per pair | time | share of frame |
| --- | --- | --- | --- | --- | --- | --- |
| radial_9 | 15 042 | 40 673 568 | 14.4 % | **0.25** | 314 ms | 17 % |
| f136_v8 | 20 056 | 44 303 704 | 14.9 % | **0.31** | 354 ms | 22 % |
| merlin_v12 | 14 061 | 63 119 829 | 13.4 % | **0.27** | 486 ms | 29 % |

The scan compared every pair of rows and tested the 2×2 block ids at each, and a
pair shares **0.25** bodies on average: about three quarters of it was
comparisons that could not produce a term. The empty blocks were the smaller
story — 14 % of blocks, ~5.5 % of one multiply, and their checks are inside the
same scan, so removing them cannot remove the scan. Seven candidates, each its
own binary, byte-identical WAVs checked before any number was believed:

| # | candidate | radial_9 | f136_v8 | merlin | verdict |
| --- | --- | --- | --- | --- | --- |
| 1 | reject a pair with one XOR over the four packed ids (SWAR zero-byte test) | −6.2 % | −7.3 % | −9.9 % | works, superseded |
| 2 | data slices and explicit 3-term sums — the "2-way unroll" idea | +0.4 % | 0.0 % | +1.0 % | discarded: loop control was never the cost |
| 3 | 1 + 2 together | −7.3 % | −7.4 % | −11.1 % | works, superseded |
| 4 | skip rows whose two blocks are both empty | −6.1 % | −6.1 % | −8.4 % | no better than 3 |
| 5 | a non-empty column list, iterated instead of `0..height` | −6.5 % | −5.6 % | −9.6 % | no better than 3 |
| 6 | **bucket `b_t`'s rows by body; visit only real matches** | **−12.1 %** | **−13.1 %** | **−14.5 %** | **kept** |
| 7 | 6, but write only the rows a body actually touched | +0.5 % | +0.9 % | +0.4 % vs 6 | discarded |

(Nine alternating rounds, medians, against the same baseline binary.)

**Why the block-level pruning lost.** It was the candidate that looked obvious,
and it is worth 0.04 % better than doing nothing: a rejected pair is five
instructions, and looking up an index to avoid it costs more than that. The
"2-way unroll" lost for the same reason from the other side — the loops it would
unroll are two iterations long and were not where the time went.

**Why the winner won.** Not by computing less — every number is identical — but
by *addressing* less. One pass per call builds a bucket per body id listing the
rows of `b_t` that hold it; each row of `self` then walks the buckets of the two
bodies it actually contains, which is about four rows instead of the whole
column. Per row: 52 comparisons become ~4 lookups, and the multiply-adds are the
same multiply-adds.

**No bit can move.** Every entry still accumulates `(k, l, m)` in that order
from an accumulator that starts at `0.0`; the only thing that changes is *which*
entries are visited, and an entry with no shared body keeps the `0.0` that
`initialize` wrote into it — the exact value the old scan stored there. All 21
assets render byte-identical WAVs; audio parity 39/39 renders and 130 runs
against the C++; core parity 89 640 checkpoints bit-identical; 26/26 unit tests.

The function itself: 314 → 58 ms, 354 → 72 ms, 486 → 81 ms, and 17–29 % of a
frame becomes 4–6 %. `measure_performance.sh` over 21 assets, both sides built
and run in the same pass:

| | median real-time factor | vs the original |
| --- | --- | --- |
| before | 1.59 x | 2.22 x |
| after | **1.80 x** | **2.51 x** |

The port is faster on 21 of 21 assets and the loop median goes 1257 → 1113 ms;
the original's own median moves 0.72 → 0.71 x in the same pass, which is the
control saying the pass was clean. These absolute factors are **not** comparable
with the 2.14 / 1.14 x recorded for item 4 — that pass ran on a faster machine
(the original itself read 1.14 x there), which is the whole reason each record
is a pass of its own.

**What is left.** `SparseMatrix::multiply` (sparse × dense) is the sibling that
looks similar and is not: it is written every entry by construction, and it
measures 6.7–7.7 ms, half a percent of a frame. Nothing to win. The only thing
in §6.11 still above the noise is the pair of 256-entry counting arrays built
per call, which could be sized to the largest body id in use.

### 6.12 Round two: the menu, and the ruler that has been lying

The profile at `392a927` says the frame is the simulation loop and nothing else:
91-96 % of it in one thread, and with the audio worker on — the shipped
configuration — the render costs 898 ms against 1001 ms for the same asset, so
the 4-9 % the render shows in a single-threaded profile is already being hidden.

Two of its numbers cannot both be true: 6a priced `flow_rate` at 90 ns and the
counters say it is called 301 times per step, which would make it 45 % of a step
while the whole exchange block measures 36.6 µs and `pow` alone is 9 µs. Every
ceiling that depends on the exchange's internal split moves by a factor of two
depending on the answer, so the round's first job is a ruler that does not
perturb what it measures — see
[`performance-round2-options.md`](performance-round2-options.md), which carries
the menu (measurement, exchanges, solve, build flags), the exactness graveyard,
and the rule for closing the round.

### 6.13 Round two: the ruler was wrong, so the target moved

The one thing round two was certain about was `pow`: 299 of 301 `flow_rate`
calls per step end in one, so it was 15 % of a step and the largest single item
in the port. A microbenchmark with no probe in it (`examples/hot_bench.rs`,
arguments replayed from 400 000 real calls) says otherwise.

| | 6a said | measured now | why the difference |
| --- | --- | --- | --- |
| `flow_rate` | 90 ns | **20.0 ns** | 6a put a clock pair *inside* the function it was timing; a probe is ~30 ns |
| `powf` | 30.8 ns | 18.4 ns | 6a's own note: its instrumented build ran 1.45x slower |
| `powf` share of the formula | 34 % | **92 %** | the formula is essentially the call |
| `powf` share of a step | 4.4 % | **~10 %** | 299 calls x 18.4 ns of a 60.3 us step |
| `GasSystem::flow` | 237 ns | **111.7 ns** | same probe effect, and this box is faster |

So `pow` is not 15 % of a step and the exchange bodies are not 40 % — it is the
other way round:

| piece of one step (radial_9, 60.3 us) | calls | us | share |
| --- | --- | --- | --- |
| exchanges entering `GasSystem::flow` | 229 | 25.6 | 42 % |
| ├ `flow_rate` (all of `pow`) | 229 | 4.6 | 7.6 % |
| └ **the body** at 111.7 − 20.0 | 229 | **21.0** | **35 %** |
| blowby `flow_env` | 72 | 8.5 | 14 % |
| `dissipate_excess_velocity` | 384 | 1.2 | 2 % |
| preamble (geometry, wall energy, peak) | 72 | 1.3 | 2 % |
| **the whole exchange block** | | **36.6** | **60.7 %** (measured) |

Two of those rows were also wrong before this measurement: `dissipate` is 384
calls per step, not 576, and it takes its slow path on radial_9 **zero times in
5 776 128 calls** — the 7-multiply fast path added in 6.9 is the only path that
runs, so it is 2 % of a step and not a target.

**What the body's 92 ns is made of**, from the same benchmark: two
`dynamic_pressure` (8.7 ns each), two `pressure` (2.4), four
`bulk_kinetic_energy` (2.4 each), two `clamped_fraction_velocity` (up to 6.3 each
when the clamp binds), `gain_n` with its three divisions, two reciprocal masses,
the momentum and energy updates, and ~28 ns that is branches, loads and the
calls the optimiser did not inline. Fifteen small operations, none dominant —
which is the answer to "where next": there is no single lever in there, only a
distribution.

**Consequence for the menu.** The exact hoists of
[`performance-round2-options.md`](performance-round2-options.md) §3 (per-gas
constants, one temperature instead of two, the duplicated division) are worth
1-3 ns of an 111.7 ns call — below the 3 % floor before they are written, and
now that is a measurement rather than a guess. What can still clear the floor has
to attack a whole block: the block-sparse sweep of the solve (C2), or the
`dynamic_pressure` pair, which is 19 % of the body and whose `pressure()` the
caller has already computed.

### 6.14 Round two closes: nineteen candidates, nothing above the floor

6.13 fixed the ruler and left two named targets: the `dynamic_pressure` pair and
the block-sparse sweep. Both were built and measured in this pass, along with
seventeen more candidates across every area of the tree -- exchanges, the solve,
layout, the maths crate, the build. The full table is §9 of
[`performance-round2-options.md`](performance-round2-options.md); the short form:

| candidate | area | radial_9 | merlin_v12 | main.mr |
| --- | --- | --- | --- | --- |
| `hoist_dynamic_pressure` | exchanges | −0.9 % | −0.1 % | +1.0 % |
| `pow_memo` (8192-slot table) | exchanges | +2.4 % | +2.3 % | +2.6 % |
| `reuse_solve_buffers` | solve | −1.0 % | +3.1 % | −0.3 % |
| `unchecked_sweep` | solve | +0.7 % | −2.0 % | +0.8 % |
| `gas_align64` / field reorder | layout | +1.0 % | +0.6 % | +0.7 % |
| `lto_thin` (vs the shipped fat LTO) | build | +1.4 % | +2.6 % | +1.7 % |
| `target_cpu=x86-64-v3` | build | −2.4 % | −0.7 % | −0.6 % |
| `pow_ceiling_probe` (**not exact, by design**) | probe | **−15.2 %** | **−15.3 %** | **−13.4 %** |

Three things came out of it that will outlast the round.

**The 3 % rule is now a measured number, not a habit.** Two builds with identical
flags are byte-identical binaries, and they measured −2.4 % and −0.1 % on
`radial_9`; the same `unchecked_sweep` patch measured +0.7 % and then −2.9 % an
hour later. Every candidate in the table sits inside that band. Eighteen of them
were exact and none of them is a speed-up.

**`pow` is 13-15 % of a whole render and it is finished.** The probe prices the
one function that cannot be touched, and the port's `pow` is already ARM's
optimized-routines algorithm -- the one glibc adopted, 0.54 ULP, 15-17 ns a call,
ported literally so every platform agrees bit for bit. A cheaper exact `pow` does
not exist; a cheaper one is a different function and therefore a different engine.
The memo table is the proof by experiment: `p_ratio` is a ratio of two
continuously moving pressures, so it never repeats, and the table was **2.3-2.6 %
slower on all three assets**.

**Everything else is a distribution, not a lever.** `align(64)` on `GasSystem` is
*slower*; `panic = "abort"` and the per-solve allocations change nothing;
`get_unchecked` in the sweep changes nothing (LLVM had already elided the
bounds checks); `#[inline]` on the 334-line `pow` makes `radial_9` 2.8 % worse.
The 28 ns of unaccounted body time is not false sharing and not a missing bounds
check.

**Consequence.** §8's exit rule applies -- no candidate clears 3 % on the median
asset -- so the second performance round closes here with its numbers and the
queue moves to shell 2a → 2b. The one thing the hunt leaves on the table is a
structure-of-arrays rewrite with a bit-exact 4-wide `pow`, capped by Amdahl at
1.74x and blocked on re-deriving a branch-heavy table-lookup algorithm lane for
lane; that is a project, and it needs a new decision rather than another round.

### 6.15 What passes through this plan without belonging to it

Two files that this document owns on behalf of steps 1 and 6 changed for shell
2a, and neither change is item 4's work:

* `rust/Cargo.toml` gained `crates/engine-sim-app` — the new crate, its tests and
  its gate belong to Phase 3 of [`implementation-plan.md`](implementation-plan.md)
  and to [`next-steps.md`](next-steps.md) §2, not to this document.
* `rust/crates/engine-sim-core/src/simulator.rs` had `startFrame`'s latency
  steering lifted into `pacing::steps_for_frame`, so the 1.1/0.9 rule has one
  definition and can be asserted. The extraction is proved harmless by the trace
  gate that already exists: `frame_steps` is compared for every step of every
  recorded drive, and those traces are unchanged.

* A later audit pass edited `crates/engine-sim-core/src/synth.rs` for
  bookkeeping, not for item 4. `Synth::render_block_with` was a wrapper with no
  caller anywhere, tests included, and its doc paragraph was the only place
  `width` was explained, so the paragraph moved to `render_block_with_threads`
  and the wrapper was deleted; `render_block_prepared` had no doc because
  `pending_block_length`'s summary line was stuck to the end of its paragraph,
  and the two are now separate. No arithmetic changed — the PLAY gate's three
  wave files hash to the same sha256s as before the branch (`cc290608…`,
  `42d2f3f6…`, `e0ad5785…`), and the pow gate re-ran bit-identical over
  3 750 900 arguments, which also covers the `opt_barrier_double` calls that
  pass added to `pow` for fidelity with the C.

Recorded here so the ownership check stays meaningful rather than being widened
until it says nothing.

## What is not on this list, and why

Rejected on exactness grounds, not revisited: FMA contraction, reassociation into
multiple partial sums or wider accumulators, `powf(x, k)` as repeated
multiplication, fewer than 8 fluid sub-steps, a shorter impulse response, `f32` in
the gas path, FFT/Winograd convolution.

Also out: `-C target-cpu=native` for release builds — the software ships on Linux
and Windows x64, so codegen cannot assume the machine that built it.

### Lifecycle follow-up (2026-11-23)

The audio ownership review preserves unread output across worker mode changes
without round-tripping an arbitrary backlog through the fixed synthesizer ring.
It also bounds sink accounting, makes successive runner durations relative to
entry, and drains all pending output before sink close. This changes lifecycle
bookkeeping, not steps 5/6's convolution or gas arithmetic. Seven device-free
core sequence regressions, worker teardown/fault probes and four CLI lifecycle
tests pass in three debug/release rounds. Workspace debug/release, full script
and audio parity (5,299,421 samples; 44 unchanged baselines), player parity and
keys PTY all pass. See `docs/audio-lifecycle-review.md` for reproduced failures,
method and limits; no physical-device or worker-panic recovery claim is made.

### Resampling input-boundary inspection (2026-11-23)

A correctness-only follow-up rejects nonfinite/nonpositive/full-ring interpolation
spans before Synthesizer::write_input can enter its inherited wrapping loop.
Simulator and front ends retain/report the failure instead of exporting a partial
run. No performance improvement or supported-rate numerical change is claimed.
Full audio parity passed: 135 runs, 5,299,421 samples and all 44 unchanged baseline
renders. DSP parity matched 21,375 outputs; core parity matched 89,640 checkpoints.
Debug/release workspace tests passed (release rerun after competing-build timeout).
Details and boundaries: docs/control-integration-review.md, low-rate follow-up.
This note does not alter the six-step performance table or its historical evidence.

### Frame-count representation inspection (2026-11-23)

Checked frame setup now rejects float-to-step-count saturation and pacing
addition/conversion overflow before entering a physics loop. Supported-range
arithmetic remains unchanged; this is not a practical work/time budget. Full
workspace debug/release tests passed; audio parity matched 135 runs, 5,299,421
samples and all 44 unchanged baselines. Core parity matched 89,640 checkpoints;
DSP matched 21,375 outputs. See docs/control-integration-review.md for the bounded
reproduction, caller-return contract and remaining limits. Historical performance
table and evidence are unchanged.

### Post-merge caller audit (2026-11-23)

The checked frame/resampler success returns now have must_use diagnostics, and
in-repository parity/test helpers assert their valid-fixture preconditions rather
than ignoring failure. Script trace regressions verify explicit rejection. Full
script parity and workspace debug/release all-targets passed; Windows guarded
code/tests host-typechecked. No numerical or performance change is claimed, no
baselines changed, and the six-step evidence/table is untouched. See
docs/post-merge-stabilization.md for the cumulative review scope and limitations.


### Opt-in numerical experiments and UI test-package follow-up

The merged baseline adds isolated B (exhaust-delay sample rate) and C
(core PI-only) experiments, staged apply/rebuild, a non-displacing Debug dropdown,
and measured display FPS. The legacy physics/audio path is the default; the
existing performance/parity completion claims above are not extended to the
experimental modes. Evidence and limitations: `docs/debug-audio-testing.md`.
Those debug/UI updates were packaged and released in `engine-sim-shell v0.3.0`
(`96ffa94`, `Shell release` run `49104051996`), and post-`v0.3.0` PR `#158`
(`757b2dc`) passed Windows/Linux CI and parity gates (run `49223562177`).
The existing solver/DSP operation order and golden tolerances are not retuned.

### Option C angular numerics adoption and temporary toggle removal (2026-11-23)

Following P0–P5 validation in `docs/angular-numerics-validation-plan.md`, Option C
(nearest binary64 `PI = 3.141592653589793`, coherent `RPM_COEFF = (2.0 * PI) / 60.0`,
and derived `DEG`) is adopted across C++ (`include/{constants,units}.h`), script
(`es/constants/{constants,units}.mr`), and Rust (`engine-sim-core/src/{constants,units}.rs`):

- The temporary `PiScope` / `corrected_pi` experiment toggle (C) is removed from
  `simulator.rs`, `audio.rs`, and the shell/preview surfaces, while keeping Experiment B
  (`corrected_exhaust_delay`) intact. No convolution/gas-solver ordering, fluid substep
  count, or filter tap count changed.
- Re-recorded `rust/tools/parity/audio_baseline.txt` (`--record --reason "Adopt Variant C exact double-precision PI and coherent RPM_COEFF across C++ and Rust (P1-P6)"`):
  all `51` renders / `142` runs / `5,640,098` audio samples match the updated C++ oracle
  row-for-row with zero gaps, and `core`, `drivetrain`, `dsp`, and all 16 `script`
  parity gates pass.
- Historical step 1–6 evidence SHAs and timing claims in the table above remain unchanged;
  native Windows x64 runtime execution and physical speaker listening remain open (P6).

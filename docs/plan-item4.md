# Item 4: faster, not different

Six steps. Every one of them owes the same three things, and the order below is
the order they can be paid in without any step having to be redone.

Last verified: 2026-11-28 at `e591928`

**This file is the tracker.** It is the only place the state of item 4 lives — no
issue tracker, no spreadsheet, no memory. The table below is the summary; the
sections further down are the specification each step has to meet.

| step | what | state | evidence |
|---|---|---|---|
| 1 | portable maths: one library, both sides | done | `e591928`; all script-parity gates green, displacement line resolved (below) |
| 1b | get step 1's 10 % back | in review | `pow` ported from ARM optimized-routines: 2.8x, bit-identical to the C; gate and unit tests in place |
| 2 | the measuring stick: audio parity + performance record | not started | — |
| 3 | bounds checks and the linearised shift register | not started | — |
| 4 | SIMD across output samples | not started | — |
| 5 | threads across channels | not started | — |
| 6 | SIMD across chambers | not started | — |

States are exactly: `not started`, `in progress`, `in review`, `done`. A `done`
row must cite a commit that is on this branch — the checker verifies that the
commit exists and is an ancestor of HEAD, so `done` cannot be a claim about work
that was never merged.

### Landed before this plan

| what | where |
|---|---|
| O2c + O5a: the profile-guided shape of the hot loops | PR #49 |
| fat LTO, `codegen-units = 1`, pinned toolchain 1.100.0 | PR #50 |
| toolchain research, DSP gate fix, per-platform parity decision | PR #51 |
| the gates enforced in CI: CRLF acceptance, Windows path handling, this file | PR #52 |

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
- `cargo test --release --locked --all-targets` — 192 tests, 0 fail
- `tools/parity/run_audio_parity.sh` (arrives in step 2)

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

Two modes per engine, because they stress different things:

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

The decay needs a throttle schedule, which the CLI does not have: add
`--lift <s>` (throttle to zero after `s` seconds) to `engine-sim-cli`, and the
same schedule to `script_reference --run`, so both sides are asked the same
question. This is issue 2's work, not a kernel's.

39 renders per run. Both the WAV bytes and a per-second sample hash are recorded,
so a failure points at a second of audio rather than at a file.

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
job is `build`, which is the upstream project's CMake workflow inherited with the
C++ tree: it fails at job setup in three seconds and has never run in this fork.
It is not part of this branch's work and should be deleted or replaced rather than
chased.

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

Do:

- extend `tools/parity/script_reference.cpp --run` to emit the synthesizer's
  samples (`A,<frame>,<index>,<i16>`), which it currently renders but discards
  outside `--bench`;
- add `tools/parity/run_audio_parity.sh` — the matrix above, both modes, compared
  three ways: port vs reference (exact i16), port vs the committed manifest
  (`tools/parity/audio_baseline.txt`, one sha256 per engine/mode), and per-second
  sample hashes so a failure names the second;
- add `--record` to regenerate the manifest, and make it refuse to run without an
  explicit `--reason "…"` so a baseline can never be refreshed casually;
- extend `tools/parity/measure_performance.sh` to emit a machine-readable table
  (engine, audio seconds, loop seconds, real-time factor, samples/s) and store the
  run under `tools/parity/perf/<git-sha>.tsv`.

The PR template gains two blocks: **before/after**, and **audio hashes unchanged**.

Accept: the harness runs clean on the current tree; the reference and the port
agree on all 39 renders; a deliberately perturbed build fails the gate (test the
gate, not just the code).

## 3. Bounds checks and the linearised shift register

Cheapest of the four kernels. Bookkeeping only: no arithmetic is reordered.

Do: give the convolution a doubled sample buffer so reads are contiguous rather
than wrapping, and replace the bounds-checked indexing in the inner loop with
iterator/`zip` forms over fixed-size chunks.

Why exact: the same products are added in the same order; only how the next
address is computed changes.

Expected: 5–15 % on the filter loop, and the loads that step 4 wants.

Measured today (`pair_bench`, 5 636 taps, 1.21 ns/tap):

| variant | ns/tap | G mac/s |
|---|---|---|
| `f` (current) | 1.21 | 0.83 |
| 4 independent chains | 1.21 | 3.31 |

Accept: contract above; audio manifest byte-identical.

## 4. SIMD across output samples

The main win. 2/4/8 lanes, one *output sample* per lane, broadcast tap.

Why exact: each lane sums its own taps in the same order. Nothing is
reassociated — the lanes are different sums, which is exactly the distinction
that rules out FMA and partial sums but permits this.

Expected: 2.5–4× on the filter; ~10–15 % end-to-end on audio-heavy assets (the
filter is ~0.2 s of a ~0.97 s render at 5 636 taps).

Accept: contract above; audio manifest byte-identical; the kernel bench shows the
predicted multiple or the PR explains the shortfall.

## 5. Threads across channels

Two channels, two workers. Independent chains, so still exact.

Risk is not arithmetic but scheduling: it is the first change that touches how a
pass is issued, so it lands after the kernels are settled. Thread count must not
influence results, and the gate must prove that at 1, 2, and 4 threads.

Expected: up to 2× on the synthesizer.

Accept: contract above; audio manifest byte-identical at every thread count.

## 6. SIMD across chambers (gas dynamics)

Last, though it is the biggest win for simulation-heavy assets. Eight chambers,
one per lane, eight sub-steps of coupled state each — the hardest exactness
argument on the list, and the one most likely to need more than one attempt.

Why exact: chambers are independent systems; the sub-steps within a chamber stay
ordered.

Expected: the gas path's version of step 4's multiple; measure before promising.

Accept: contract above; audio manifest byte-identical; `run_core_parity.sh`
checkpoints bit-identical at 2 000 and 20 000 steps.

## What is not on this list, and why

Rejected on exactness grounds, not revisited: FMA contraction, reassociation into
multiple partial sums or wider accumulators, `powf(x, k)` as repeated
multiplication, fewer than 8 fluid sub-steps, a shorter impulse response, `f32` in
the gas path, FFT/Winograd convolution.

Also out: `-C target-cpu=native` for release builds — the software ships on Linux
and Windows x64, so codegen cannot assume the machine that built it.

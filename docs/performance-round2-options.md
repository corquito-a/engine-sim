# Round two, contested: where else the time could come from

Round one of item 4 was a *narrowing* exercise: it found the fluid path, hoisted
what was redundant, and then measured nine alternates to keep three (§6.9 of
[`plan-item4.md`](plan-item4.md)). Round two starts from a profile that says the
frame is now almost entirely simulation, and asks a different question: **is there
anything left that is both exact and worth more than the noise, or is the port
close to its exactness ceiling?**

This document is the menu, not the answer. Each strategy carries what it would be
worth if it worked (from the profile's numbers), how it would be proved innocent,
and how it would be measured. Strategies that cannot win are kept with the reason,
because two of the six discarded in 6.9 were discarded on assumption first and had
to be rebuilt to be believed.

Standing rule, unchanged: **an optimisation that changes one output bit is a
fidelity bug, not a speed-up.** "Measured" means a number from this machine.

---

## 0. Scorecard

| # | strategy | target | ceiling (from the profile) | state |
|---|---|---|---|---|
| A1 | SIGPROF sampling profiler | the ruler itself | removes probe distortion; settles the 3× discrepancy in §1 | **feasible, verified** |
| A2 | microbenchmark harness for the five hot functions | the ruler | per-call costs to ±1 ns, no probe | not built |
| A3 | counting allocator | the ruler | tells whether malloc is on the hot path | not built |
| B1 | memoise `powf` (exact by construction) | exchanges | 15 % of a step × the duplicate rate | duplicate rate unmeasured |
| B2 | batch/dedupe the `powf` calls in a sub-step | exchanges | same, and it can only work if B1's rate is high | depends on B1 |
| B3 | branchless `flow_rate` (two data-dependent branches per call) | exchanges | unknown; the per-call cost is unexplained (§1) | depends on A1/A2 |
| B4 | hoist `2hcr/(hcr−1)` and `1/hcr` per gas | exchanges | ~1 division + 1 multiply of ~8 ops per call | not built |
| B5 | one temperature instead of two in `flow_rate` | exchanges | ~1 division + 1 multiply per call | not built |
| B6 | hoist the duplicated `bodies_volume / cylinder_height` | exchanges | 2 of ~36 divisions per exchange | not built, free |
| C1 | threshold-adaptive sparse sweep | solve | −4.2 % radial, 0 elsewhere (measured) | **measured, viable as adaptive** |
| C2 | block-sparse sweep (vectorisable) | solve | up to the 79 % of the solve the sweep holds | not built |
| C3 | `j_build` internals | solve | 8–18 % of the solve | unmeasured |
| C4 | per-solve allocations (`reg`, `m`) | solve | unknown; 6.9's reuse attempt lost | depends on A3 |
| D1 | PGO | whole program | 5–15 % is the literature's range | **blocked**: no `llvm-profdata` for 1.100 |
| D2 | `target-cpu` | whole program | +1–2 % alone, −3–8 % with fat LTO | already measured, closed |
| D3 | bump/arena allocator | whole program | only if A3 shows traffic | depends on A3 |
| D4 | threads | whole program | 0: the fluid is order-dependent | dead, see §6 |
| D5 | `panic = "abort"` | whole program | 1–3 % typically | not built; breaks `should_panic` tests as written |

---

## 1. What the profile already fixes, and the one number it does not

Measured on this box at `392a927` (medians of three runs, 2 s of audio):

* **With async audio on — the shipped configuration — the render is essentially
  free.** Same binary, same asset, `--timing` loop seconds:

  | asset | async (default) | `--no-async-audio` |
  |---|---|---|
  | radial_9 | **898 ms** | 1001 ms |
  | merlin_v12 | **973 ms** | 1033 ms |

  The difference is the ~93 ms of rendering that the worker absorbed. So
  **every audio-path candidate must be judged on the async number**, where it is
  worth about nothing; it was worth 4–9 % of a frame only in the single-threaded
  profile. That is the single most useful thing the profile says about the
  audio path, and it says it before anyone builds anything.

* **The frame is the simulation loop**: 91–96 % of it single-threaded, more with
  the render on the worker. Inside a step: gas exchanges 61–72 %, constraint
  solve 20–34 %, everything else under 3 %.

* **`powf` cannot be replaced.** 299 of 301 `flow_rate` calls per step take the
  unchoked branch and end in `powf(p_ratio, 1/hcr)`, with `hcr ∈ {5/3, 7/5, 5/4}`
  — no dyadic rational, so no exact substitute, and `exp2(y·log2(x))` is a
  different last bit. At 30.8 ns measured standalone this is ~9 µs of a 60 µs
  step: **15 % of a step, ~14 % of a frame, and irreducible.**

**The number that does not reconcile.** 6a measured `flow_rate` at 90 ns per
call. The counters say 301 calls per step on radial_9, which would make
`flow_rate` 27 µs — 45 % of a step — while the whole exchange block measures
36.6 µs and `powf` alone is already 9 µs. Either the per-call cost is nearer
40 ns now, or `flow_rate` really is three quarters of everything the fluid does.
Both cannot be true, and every ceiling in §3 moves by a factor of two depending
on which one is.

That is why the first three strategies in the scorecard are **measurement**
strategies. The last two rounds have now paid for probe distortion twice: 6a
inflated the build 1.45× and under-reported the shares of the functions it
probed most; this round's fine-grained slots produced 170 % and 206 % "shares of
a step" for the exchange block, which is impossible on its face.

---

## 2. First, fix the ruler

### A1 — a SIGPROF sampling profiler

**What it is.** `setitimer(ITIMER_PROF)` at 1 kHz plus a `SIGPROF` handler that
records the interrupted instruction pointer; the addresses are dumped at exit and
symbolised offline with `nm`/`addr2line` against the unstripped binary.

**Feasibility, checked rather than assumed.** There is no `perf`, no `valgrind`,
no `gdb`, no `strace` on this box — but `nm`, `objdump` and `addr2line` are all
present, and libc is reachable from Rust with a plain `extern "C"` block, so the
sampler needs no crate and no network. The handler only has to read
`ucontext.uc_mcontext.gregs[REG_RIP]`, which is a fixed offset on
x86_64-linux-gnu.

**What it buys.** No probes in the code → no distortion, and *inclusive* costs
that answer "how much of a step is `flow_rate`" directly instead of by
multiplication. It would settle §1's factor-of-three question in one run, and it
would replace the instrumented-build method that has now bitten twice.

**Risk.** The `ucontext` offsets are architecture-specific (fine here, documented
in the file); the symbolisation has to handle inlined frames, which `addr2line`
does but only with debug info from the same build; and a 1 kHz sampler over a
0.9 s run gives 900 samples, so ×10 on the run length (or a tighter timer) is
needed for the smaller slots. All three are bounded, none is new research.

### A2 — microbenchmarks for the five hot functions

`examples/pair_bench.rs` and `conv_bench.rs` already show the house pattern. Five
functions decide the round: `flow_rate`, `GasSystem::flow`, `update_velocity`,
`solve_iteration`, `multiply_transpose`. Run each in a tight loop over **realistic
input distributions** captured from a real run (not synthetic ones), and report ns
per call with a fixed clock. It costs an hour and it is the cheapest possible way
to falsify §1.

### A3 — count the allocations

A `GlobalAlloc` wrapper that counts `alloc`/`realloc` and buckets by size, behind
a throwaway feature. `Matrix::initialize` clears and resizes (so it does not
reallocate after the first pass, but it *does* rewrite every element), while
`solve_with_limits` builds a fresh `SparseMatrix` and `Matrix` **per solve** —
15–40 thousand times per second — and those first `resize`s do allocate. Whether
malloc is on the hot path is a yes/no question nobody has asked with a counter.

### A4 — the ceiling arithmetic

Add up what the frame is *obliged* to do: 299 `powf` (9.2 µs), ~300 square roots,
the divisions the exchanges need, the sweep's multiply-adds at its non-zero
density (582 of 2704 entries × 10.6 sweeps on radial_9). If that sum is 70 % of a
frame, the remaining headroom is 30 % and worth arguing about; if it is 90 %, the
round should close after one more candidate. This is the item that tells us when
to stop, and it needs A1 first.

---

## 3. The exchanges (61–72 % of a step)

### B1 / B2 — memoise `powf`, or batch and dedupe it

**Why it is legitimate.** A memo is exact *by construction*: identical input bits
go in, the identical output bits come out, because they are the same stored
answer. Nothing rounds differently; the cache either has the value or calls the
same function. This is the only route to a cheaper `pow` that survives the gate.

**What has to be true first.** The input `p_ratio` has to repeat *bit for bit*.
Engines are full of near-repeats (two cylinders a firing order apart, a steady
state under the dyno, cranking at constant speed), but near-repeats are worth
nothing. So the first experiment is a hash set of the `p_ratio` bit patterns per
sub-step, counting exact duplicates — no candidate until that number exists. If
the duplicate rate is under 5 %, the ceiling is 0.75 % of a frame and it is dead.

### B3 — branchless `flow_rate`

Two data-dependent branches per call (which side has the higher pressure; choked
or not) and 300 calls per step. On a mispredict-prone stream that is the only
explanation consistent with §1's cost per call being larger than its arithmetic.
Branches can be replaced with selects *without changing a value* — same operands,
same operations, just no control flow. Whether it pays is a measurement, not an
argument, and it needs A1 or A2 to say whether branches are the cost at all.

### B4 / B5 / B6 — the cheap exact hoists

* `2hcr/(hcr−1)` and `1/hcr` depend only on `degrees_of_freedom`, which takes two
  values in this model. They are recomputed per call, division included.
* `flow_rate` receives `t0` and `t1` but uses exactly one of them; the caller
  computes both temperatures (two divisions, two multiplies) every call.
* `Chamber::flow` computes `bodies_volume / cylinder_height` twice per call with
  identical operands — the definition of a legal hoist.

Individually these are one or two operations out of ~36; together they are the
kind of thing 6.9's kept candidates were made of (−1.3 to −4.1 % each). They are
safe, they are free to write, and they should go in **one** candidate build so
the nine rounds price them together.

### B7 — the transfer stage has never been isolated

6a's table put "exchanges + dissipate" at 46–51 % of a step and `GasSystem::flow`
at 37–43 %, which leaves the transfer body — `gain_n`, `lose_n`, the mixing, the
momentum and energy bookkeeping — as the residual. Nobody has measured it on its
own. A1 would name it in one run; A2 can price `gain_n`/`lose_n` directly.

---

## 4. The solve (20–34 % of a step)

### C1 — threshold-adaptive sparse sweep

Measured this round: skipping the 78 % of `m` that is exactly zero wins **−4.2 %**
on radial_9 (10.6 sweeps per solve) and *loses* 2–4 % on merlin_v12 and main.mr
(1.5 and 3.2 sweeps). Both paths are exact, so a heuristic may choose between
them freely: remember the previous solve's sweep count and take the list path
only when it exceeded ~4. Ceiling: −4 % on the multi-sweep assets, ~0 elsewhere,
for a branch and a `Cell<u32>`. The risk is that it is asset-shaped — a candidate
that helps one engine and not the median is hard to defend unless the median
improves too.

### C2 — a block-sparse sweep that still vectorises

The reason C1 lost is not the zeros, it is that an index list defeats the
compiler's vectorisation of the dense inner loops. The non-zeros of `m` are not
scattered: an entry is non-zero where two constraints share a *body*, and each
constraint touches one or two bodies, so the non-zeros come in 3×3-aligned
groups. A sweep over **blocks** (which pairs of bodies couple which pairs of
constraints) keeps 4-wide arithmetic inside the block while visiting a fraction
of the matrix. This is §6.11's win applied one level up, and it is the only
candidate in this document with a plausible double-digit ceiling on all three
assets — 79 % of the solve is in those loops on radial_9.

### C3 — `j_build`

8.5–18 % of the solve, 2.6–4.1 % of a step, and never opened. Three parts:
`Output::default()` per step, `constraints[j].calculate()` per constraint, and the
four matrix writes per force. A1 or two probes settle which.

### C4 — the per-solve allocations

`solve_with_limits` builds `SparseMatrix::new()` and `Matrix::default()` on every
call. 6.9's candidate 9 moved scratch buffers into the solver and measured
*slower* (+0.9…+1.9 %), so this is not a re-run of that — but the buffers here are
different ones, and A3 will say whether these two ever touch malloc after their
first pass. If they do not, this is dead and can be closed with a number.

---

## 5. Build and runtime

### D1 — PGO (profile-guided optimisation)

The build already runs fat LTO with `codegen-units = 1`. PGO typically adds 5–15 %
on branchy code by laying out the hot path straight and inlining what the
counters say. It is bit-exact as far as the arithmetic is concerned (PGO changes
layout and inlining, not operations, and Rust does not contract floating point),
and the gates would prove it either way.

**It is blocked, and this was checked rather than assumed:** `llvm-profdata` is
not in the `rustc-bin` wheel, PyPI has no package by that name, the npm mirror
has `@rustbin/llvm-tools` only at **1.88.0**, and instrument/use must be the same
compiler version. So PGO is testable only by building the whole port with 1.88 —
the deviation `toolchain-performance.md` documents — and then the numbers are
1.88's, not the pin's. Worth one session if the other options run dry; not worth
it first.

### D2 — `target-cpu`: closed by measurement

Already in `Cargo.toml`: `target-cpu=native` is worth 1–2 % alone and **3–8 %
slower** when combined with fat LTO, measured twice. Closed.

### D3 — bump/arena allocator

Only interesting if A3 finds allocation traffic on the step path. A bump
allocator cannot change any bit; it changes where memory comes from. Cheap to
write, cheap to test, and pointless to write before A3.

### D5 — `panic = "abort"`

Typically 1–3 % by removing landing pads. It collides with the test suite, which
uses `#[should_panic]`, so it would need a separate profile for tests — a build
change, not a code change. Worth one measurement.

---

## 6. Dead on exactness, with the reason (so they are not re-proposed)

| idea | why it cannot be exact |
|---|---|
| fewer fluid sub-steps | changes the gas state between exchanges; the audio is the state |
| larger solver timestep, fewer sweeps | the sweep's stopping rule is part of the answer |
| conjugate gradient / Cholesky / block elimination instead of Gauss–Seidel | converges to the same fixed point in *different iterates*; every intermediate rounds differently |
| warm-start the solve from the previous step | same: different iterates, different last bits |
| looser `min_delta` | stops one iterate earlier |
| `f32` anywhere in the gas path | not the same numbers |
| FMA contraction, reassociation, partial sums | not the same numbers |
| a faster `powf` (approximate, table+poly, `exp2·log2`) | different last bit; only glibc's own algorithm is exact, and re-implementing it cannot beat it |
| threads across cylinders inside a sub-step | the exchanges share the intake and exhaust lumps; the order is the model |
| threads across the sweeps | sequential by construction |
| SIMD across chambers | same dependency as the threads row |

Two of these are worth restating because they are the ones people reach for:
**the solver's iteration count and order are part of the output**, and **the gas
network is a sequence, not a set of independent cells**.

---

## 7. Two long shots, honestly labelled

**A bit-exact `pow` with a fast path.** If glibc's algorithm were ported, the
common-case path could in principle be specialised for `p_ratio ∈ (0, 1]` and
`hcr` from a two-element set… but any specialisation that is *not* the same
sequence of operations produces a different last bit, so the only exact port is
the algorithm itself, and glibc's is already tuned. Ceiling zero. Listed so it is
not proposed a third time.

**Pipelining two physics frames.** The audio already overlaps the simulation on a
worker. Physics frame *k+1* cannot start before frame *k* finishes, because it
reads frame *k*'s state. Dead by data dependency, not by measurement, which is
the one kind of dismissal this project allows itself.

---

## 8. The decision rule, and what I would do first

**Rule.** If no candidate clears 3 % on the median asset — the floor 6.9 measured
with its noise control — the round closes with its numbers and the work moves to
shell 2a → 2b, as planned. A round that ends in "measured, not worth it" is a
success in this project; 6.9 ended with six discards and three keeps.

**In order:**

1. **A2** — the microbenchmarks, to settle §1's factor of three. An hour's work,
   and it decides whether §3's ceilings are 15 % or 40 %.
2. **B4 + B5 + B6 as one build** — the exact hoists, priced together with nine
   rounds. If they clear the floor they are a commit; if not, they are a row in
   the record.
3. **C2** — the block-sparse sweep, because it is the only candidate with a
   double-digit ceiling left, and C1's measurement already showed the zeros are
   real.
4. **B1** — only the duplicate-rate measurement, not the cache. It is a hash set
   and 20 lines, and it either opens a 15 % target or closes it forever.
5. **A1** — if (1) leaves the question open or (3) shows something unexpected,
   build the sampler; it changes how every later round is measured.

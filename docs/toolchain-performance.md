# The toolchain, and what it is worth

*Measured 2026-11-23 on the port. The question: for a project that may not change
an output bit, which compiler, which profile, and which flags give the most
performance — and which only look like they do.*

Environment: Intel Xeon at 2.60 GHz (2 cores, 48 KiB L1d, 1.3 MiB L2, 54 MiB L3,
AVX-512F and FMA available). Timings are the CLI's own frame-loop time
(`--timing`), so setup is excluded; builds are **interleaved** across variants and
the best of five or six is reported, because single runs on this box swing ±8%.

Compiler versions here: `rustc 1.100.0` (LLVM 23.1.5) and `rustc 1.88.0`
(LLVM 20.1.5), both official x86_64-unknown-linux-gnu builds.

## 1. Profile and target flags

| build | main.mr (2 s) | radial_9 (1 s) | 412_t2 (1 s) | f136_v8 (1 s) |
|---|---|---|---|---|
| thin LTO (was committed) | 1.850 | 1.412 | 1.173 | 1.370 |
| **fat LTO (now committed)** | **1.756** | **1.167** | **0.989** | 1.137 |
| thin + `target-cpu=native` | 1.695 | 1.176 | 1.039 | **1.125** |
| thin + `target-cpu=x86-64-v3` | — | 1.182 | — | 1.134 |
| fat + `target-cpu=native` | 1.718 | 1.276 | 1.090 | 1.235 |
| fat + `target-cpu=x86-64-v3` | — | 1.198 | — | 1.161 |
| fat + `panic = "abort"` | — | 1.177 | — | 1.142 |

Three findings:

1. **Fat LTO was worth 14%** over thin on the compiler then in use, and is
   portable. `codegen-units = 1` was already set, so this was the last profile
   lever. It landed.
2. **`target-cpu` buys nothing on top.** Native and `x86-64-v3` each match fat LTO
   on their own, but *combining* them with fat LTO is 3–10% slower than either
   alone, reproducibly, in two rounds. Flags do not compose. Neither is portable,
   so neither is a build default.
3. **`panic = "abort"` buys nothing measurable** here.

## 2. The compiler itself

Same source, four builds, one session, interleaved, best of five:

| asset | 1.100 thin | 1.100 **fat** | 1.88 **thin** | 1.88 fat |
|---|---|---|---|---|
| radial_9 | 1.216 | 1.167 | **1.152** | 1.199 |
| ferrari_f136_v8 | 1.173 | 1.137 | **1.120** | 1.165 |
| ferrari_412_t2 | 0.904 | 0.850 | **0.828** | 0.864 |

- **The compiler is worth 1–3%, not 1.4×.** An earlier note claimed the same code
  was 1.4× slower under one compiler than another; that was never measured, and
  the two runs also differed in machine. Measured on one machine, 1.100 and 1.88
  are within a few percent, with **1.88 slightly ahead on all three assets**.
- **The LTO mode reverses between compilers.** Under 1.100, fat beats thin by
  ~4%; under 1.88, thin beats fat by ~3.5%. LTO is not a property you can decide
  once — it has to be re-measured whenever the compiler is pinned or changed.
  This is why `Cargo.toml` records the number it was chosen on, not just the value.

### 2.1 The reversal, re-measured on the pin (2026-11-30)

The table above decided the pin. Until this run it was the one claim in these
documents that could not be checked again from inside the sandbox: §15 said the
pinned compiler was not installable here, so every later session fell back to
1.88. It is installable (§15), so the half of the table that was unavailable was
measured again — same machine, both compilers, four builds, one session.

`engine-sim-cli <staged wrapper> --seconds 1 --fps 60 --wav /dev/null --quiet
--timing`, one second of audio (the convention of the columns above), best of
five, thin and fat alternating each round, one discarded warm-up per binary and
asset, machine otherwise idle.

| asset | 1.100 thin | 1.100 fat | fat vs thin | 1.88 thin | 1.88 fat | thin vs fat |
| --- | --- | --- | --- | --- | --- | --- |
| `radial_9` | 1.036 | **0.997** | −3.8 % | **0.969** | 1.014 | −4.4 % |
| `ferrari_f136_v8` | 0.994 | **0.950** | −4.4 % | **0.944** | 0.956 | −1.3 % |
| `ferrari_412_t2` | 0.788 | **0.742** | −5.8 % | **0.711** | 0.739 | −3.8 % |

- **The reversal reproduces.** Fat LTO wins on all three assets under 1.100
  (−3.8 to −5.8 %, mean −4.7 %) and loses on all three under 1.88 (−1.3 to
  −4.4 %, mean −3.2 %). The recorded run said −4.4 % and −4.0 %; the direction
  and the magnitude both hold, which is what the pin rests on.
- **One loose end, stated rather than smoothed:** `ferrari_f136_v8` under 1.88
  is −1.3 % here against −3.9 % recorded. A one-second render swings a few
  percent between runs, so that row is within the noise of the method above; the
  other five rows agree with the record more closely than they agree with each
  other across rounds.
- The absolute times are lower than §1's throughout (0.74–1.04 s against
  0.99–1.41 s). Same machine model, different session and a different background
  load; §1's comparison stays as recorded, and this one is a pair measured
  together, which is the only form in which a ratio travels.

- **The fastest combination is not the pin's.** Crossing the two axes, 1.88 with
  thin LTO beat 1.100 with fat on all three assets — 2.9 %, 4.3 % and 3.6 %
  over seven rounds of two seconds each, alternating, in the same session. It is
  the best of the four builds on every asset. This project does not use it, and
  the size of the gap is the reason rather than the principle: three percent on
  a one-second render is the spread between rounds, 1.88 exists here only as a
  frozen npm snapshot while 1.100.0 is what the traces and the LTO numbers were
  recorded on. Anyone later arguing the pin should move to 1.88 + thin should
  start from this paragraph, which says the argument is worth about 3 %.

The 1.100.0 binary for this needed two linker flags the npm toolchain does not —
see §15.

## 3. PGO

Profile-guided optimisation is the biggest remaining lever, and it is measurable:
**4.0–9.5% on top of thin LTO**, on a profile gathered from the whole 21-engine
corpus plus `main.mr`.

| asset | 1.100 fat | 1.88 thin | **1.88 thin + PGO** | vs 1.100 fat |
|---|---|---|---|---|
| radial_9 | 1.169 | 1.158 | **1.067** | −8.7% |
| ferrari_f136_v8 | 1.128 | 1.129 | **1.021** | −9.5% |
| ferrari_412_t2 | 0.848 | 0.831 | **0.772** | −9.0% |
| main.mr | 1.694 | 1.639 | **1.573** | −7.1% |

Two things learned the hard way, both worth writing down before anyone repeats
this:

- **The instrumented build must use the same LTO/codegen-units settings as the
  consuming build.** My first PGO attempt instrumented a fat-LTO build and
  consumed the profile in a thin-LTO one, which inlines differently; it came out
  **1–2% slower than no PGO at all**. Matching the two turned the same workload
  into the 4–9.5% above. A PGO result without that detail is not a result.
- **PGO changes where `tanf` is called from — and that is a gate problem, not a
  product problem.** See §5.

## 4. Windows x64

The product has to run on Linux and Windows x64, so this matters more than the
last percent on Linux.

- **Cross-building works up to the linker.** With `rust-std` and `rust-mingw` for
  `x86_64-pc-windows-gnu`, the whole workspace compiles to Windows object code
  (`engine-sim-core`, `engine-sim-script`, `engine-sim-cli`); it stops at
  `linker x86_64-w64-mingw32-gcc not found`. Nothing in the code objected to
  being compiled for Windows. The `x86_64-pc-windows-gnullvm` target plus
  `lld-link` is the way to finish the link without a MinGW gcc driver.
- **Nothing here can *run* a Windows binary** — no wine, no Windows. So Windows
  correctness has to be owned by CI (a `windows-latest` job with MSVC), and until
  it exists, the Windows build is unverified beyond "it compiles".
- **The two platforms will not produce identical bits, and that is a design
  question, not a bug.** The engine has 81 call sites on `f64`/`f32` methods that
  lower to the platform libm (`sin`, `cos`, `tan`, `exp`, `ln`, `powf`, …). glibc
  and the MSVC/UCRT implementations differ in the last bit for some inputs, so a
  Linux build and a Windows build of the same source will drift apart from the
  first frame. Two acceptable answers:
  1. **Per-platform parity** (the cheap one): both sides of the comparison — the
     port and the original — are built for the same platform, so they agree with
     each other on that platform, and the Linux and Windows artifacts differ.
     This is what the project has today by construction.
  2. **Cross-platform identity** (the expensive one): replace the libm calls with
     a deterministic implementation (the `libm` crate, or vendored polynomials).
     That changes every output bit on Linux too, so the oracle comparison has to
     move with it. Only worth it if a replay or an audio file has to be
     bit-identical across operating systems.
  **Decided: per-platform parity.** Each platform is verified against the original
  built for that platform; the Linux and Windows artifacts may differ from each
  other by the last few bits, and that is documented rather than fought. The
  consequence for CI, which is deliberately not hidden: the Windows job proves
  the port *builds* and passes its own tests where the original lives, while the
  bit-exact oracle comparison runs only on Linux. A Windows *parity* gate (Rust on
  Windows against the oracle on Windows, with the same CRT) is the next step if
  Windows releases ever need the word "exact" attached to them.

## 5. Exactness: what each of these does to the output

| check | lines / files | thin vs fat | 1.100 vs 1.88 | + PGO |
|---|---|---|---|---|
| `core_trace` (gas dynamics, f64 bits) | 89 640 | identical | identical | identical |
| `dsp_trace` (every filter, f64 bits) | 21 375 | identical | identical | **1 286 differ** |
| WAV renders, 3 assets | 3 | byte-identical | byte-identical | **byte-identical** |
| `run_dsp_parity.sh` vs the C++ reference | 21 375 | PASS | PASS | see below |

So PGO moved 1 286 of 21 375 trace lines and **not one audio byte**. The cause is
a genuine trap that the code already documents at `dsp.rs:933`:

> `black_box` keeps the cutoff runtime-valued: when LLVM can see a constant cutoff
> it folds `tan` at compile time, and its folded `tanf` differs from the `tanf`
> the reference calls at run time by an ulp.

The DSP harnesses pass `setCutoffFrequency(10000.0f, …)` as a **literal**, so the
build is entitled to fold `tan` — and PGO changes inlining enough to flip that
decision. The trace then encodes this compiler's folded `tanf` rather than the
run-time `tanf` production actually uses. Both `run_script_parity` and the audio
are unaffected because production cutoffs come from scripts at run time.

Fix, applied in the same commit as this document: make the cutoff opaque on **both**
sides of the comparison (`std::hint::black_box` in `dsp_trace.rs`, `volatile` in
`dsp_reference.cpp`) so the gate measures run-time maths, as production does.
Verified: the gate then passes at 21 375 bit-identical outputs, and the PGO build
produces the same trace as the untuned build. Without the fix, a PGO build — or
any future compiler that inlines differently — fails a gate that says nothing
about the product.

The general lesson: **a gate must not encode a constant-folding decision.** Any
`tan`/`sin`/`exp` whose argument can be constant-folded is a place where a
compiler upgrade can change "output bits" for no product reason.

## 6. How the tools were obtained (and what is still missing)

The usual routes are unreachable from this sandbox — `static.rust-lang.org`,
crates.io, Debian, GitHub release assets and every rustup mirror fail to connect.
Two hosts do work and turned out to be enough:

- **npm** carries whole Rust distributions, repackaged per component and target:
  `@rustbin/rustc-1.88.0-x86_64-unknown-linux-gnu`,
  `@rustbin/rust-std-*`, `@rustbin/cargo-*`, `@rustbin/llvm-tools-*` (which is
  where `llvm-profdata` with zlib came from), plus `rust-std` and `rust-mingw`
  for `x86_64-pc-windows-gnu`/`gnullvm`.
- **The `llvm-runtime*` npm packages** carry LLVM 22.1.8 and 23.1.x `clang`/`lld`/
  `llvm-profdata`/`llvm-objdump` for Linux; note their `llvm-profdata` is built
  *without* zlib.

Still missing, and what each unblocks:

| missing | unblocks | workaround today |
|---|---|---|
| `llvm-profdata` with zlib **for LLVM 23.1** | PGO on 1.100 (PGO is measured on 1.88 only) | `rustup component add llvm-tools` on a normal machine |
| `llvm-bolt` | BOLT on top of PGO (typically a further 2–8%) | none |
| any MinGW gcc driver / `gnullvm` rust-std for 1.100 | finishing a Windows link locally | CI's Windows job |
| wine | *running* a Windows binary locally | CI's Windows job |

## 7. What CI should do about it

This feeds Phase 1 (`docs/next-steps.md` §1) and adds five requirements:

1. **Pin the toolchain in the repository.** Done: `rust/rust-toolchain.toml`
   pins 1.100.0. Without it a developer and CI can silently disagree about the
   compiler — and §2 shows the compiler changes which LTO mode is better.
2. **Build the same way everywhere.** The release profile is the thing being
   benchmarked; no job should override it with extra `RUSTFLAGS` beyond a target.
3. **Never ship `target-cpu=native`.** Artifacts must run where they are sent.
4. **Record what produced a number.** Every figure in these documents should carry
   its rustc version, profile, CPU model and method — as the tables above do.
   A performance history without them is noise with a trend line.
5. **Two jobs for the two platforms, and a PGO job only if it can be reproduced.**
   Android-style matrices are overkill here; `ubuntu-latest` + `windows-latest`
   with the pinned toolchain is enough, and the Windows job is the *only* thing
   that can verify Windows at all (§4). If PGO is adopted, the job needs
   `llvm-tools` for the pinned compiler and must replay the corpus exactly, or the
   profile is not reproducible and the numbers are not comparable.

## 8. Maths libraries, and what determinism would cost

The question that prompted this: is there a library that is both faster and gives
the same numbers on every platform?

**The performance half is already answered, and the answer is no.** Counting the
libm calls the engine actually makes — an `LD_PRELOAD` shim that increments a
counter and returns a cheap value, on the pinned build, one second of audio each:

| asset | `sin`/`cos`/`tan`/`exp`/`log`/`pow` calls per second of audio |
|---|---|
| radial_9 | 18 442 |
| merlin_v12 | 13 549 |
| ferrari_f136_v8 | 9 733 |
| main.mr | 5 446 |

At a generous 60 ns per call — glibc's `sin` is nearer 20 ns — the busiest asset
spends about **1.1 ms of 970 ms, or 0.1%**, inside the maths library. A library
ten times slower than glibc would cost under 1%. There is nothing here for a
vectorising library to win: the time is in the multiply–add chains (gas dynamics,
convolution), and the transcendentals are per-frame parameters, not per-sample
work. That also explains why the `target-cpu=native` builds moved nothing (§1).

**The determinism half is real, cheap, and a different decision.** The bits differ
across platforms because each platform supplies its own implementation, and even
versions of the same implementation disagree (CI found Ubuntu 24.04 and Debian 12
rounding `tanf` a ulp apart). Options:

| option | same bits everywhere? | speed here | note |
|---|---|---|---|
| system libm (today) | no — not even across glibc versions | baseline | what the reference uses too |
| **`libm` crate** (musl's implementations in Rust) | **yes** — pure source, no ISA dispatch | −0.1 to −0.5% | archived into `compiler-builtins`; still published |
| SLEEF / SVML / LLVM vector library | no — the answer depends on which SIMD path the CPU takes | would be faster *if* the calls were hot | they are not |
| own polynomials | yes, if written without FMA sniffing | roughly `libm`'s cost | more code to gate |

The structural catch: changing only the *port* breaks parity with the original.
Determinism needs both sides on the same algorithms — and since the `libm` crate
is a port of musl's **C** sources, the C++ oracle can call those same sources
directly. Both sides would then produce identical bits on Linux, Windows, and any
future machine, which is a stronger promise than the per-platform one in §4 and
would make the two CI failures of `next-steps.md` §1.7 impossible rather than
worked around.

It is not free, but at 0.1–0.5% it is affordable, and it is the only option on
this list that turns "exact" into something a Windows build can also claim.
Whichever way it goes, pin the implementation and its flags: with a last-bit
contract, the library is part of the contract.

## 9. What a maths library costs in audio, not just in time

§8 priced the time: 5 446–18 442 calls per second of audio, ~0.1 % of a render. The
other half of the question is what the samples do when the library changes, so it
was measured directly, before committing to the swap.

Method: an `LD_PRELOAD` shim that returns `sin`, `cos`, `tan`, `exp`, `log`, `pow`
and friends one ULP further from zero than the real function — a bound rather than
a model, since two real implementations differ by an ULP or two and in both
directions. One second of wide-open pull per engine, 44 508 samples:

| engine | first sample that differs | samples differing | max │Δ│ (LSB) | SNR |
|---|---|---|---|---|
| `01_honda_trx520` single | 34 ms | 40 517 | 65 535 | 2.6 dB |
| `04_hayabusa` inline-4 | 12 ms | 34 862 | 13 772 | 17.4 dB |
| `08_ferrari_f136_v8` | 16 ms | 404 | 1 | 71.1 dB |
| `11_merlin_v12` | 123 ms | 11 486 | 589 | 7.9 dB |

The single's reported rpm moves 4093 → 4119 for the same input.

That spread is the point. A 1e-16 relative change is not an audible difference in
the arithmetic sense — it is enough to move a combustion event by one sub-step,
after which the engine's phasing amplifies it. One asset keeps all but 404 samples
within a single LSB; another is a different performance after 34 ms.

So: adopting one portable maths library is a **re-record**, and the acceptance
test for it is structural (the same algorithm, bit-identical per call, on both
sides) rather than perceptual. The consolation is that the same chaos makes the
audio gate extremely sharp: a one-ULP change is caught in the first 12–123 ms, so
no later optimisation can slip a changed bit past it, whatever the render length.

## 10. What the portable maths actually cost: 10-15 %, not 0.1 %

§8 estimated the price of one maths library from the number of calls per second
of audio and a 60 ns ceiling. That estimate was wrong by two orders of magnitude,
and the measurement that replaced it is the point of this section.

Four assets, one second of audio, best of three, same machine, the commit before
the swap against the commit after it:

| engine | before | after | change |
|---|---|---|---|
| `09_radial_9` | 1.619 s | 1.783 s | +10.1 % |
| `08_ferrari_f136_v8` | 1.305 s | 1.438 s | +10.2 % |
| `12_ferrari_412_t2` | 1.043 s | 1.149 s | +10.1 % |
| `11_merlin_v12` | 1.203 s | 1.382 s | +14.9 % |

Per call, the difference is small; per render, the calls are not:

| | glibc | `libm` (musl port) |
|---|---|---|
| `pow(x, 1.4)`, 20 M calls | 18.8 ns | 50.9 ns |

`pow` is 2.7x slower, and the gas dynamics call it in the inner loop — inside the
eight sub-steps, per chamber, per step — so it is millions of calls per second of
audio, not the 5 446-18 442 that an `LD_PRELOAD` counter reported. That counter
saw only the calls that went through the PLT; the rest were already static or
inlined into the caller after LTO. **The count was measured; the coverage was
assumed.** §8's arithmetic was right and its input was wrong.

Two things follow.

The decision to have one arithmetic on both platforms still holds — a recording
that depends on the machine is not a recording — but it is a 10-15 % decision,
not a 0.1 % one, and it should be priced as such in any later trade-off.

And it points straight at the next piece of work. Most of those `pow` calls are
the same expression on a value that does not change: `(2 / (hcr + 1))` raised to
a fixed exponent, where `hcr` is the gas mixture's ratio of specific heats. Hoist
those into the gas object once per state and the calls disappear without changing
a bit, because memoising a pure function of a fixed input returns the same
double — that is an optimisation of *when* it is computed, not of *what*.

### Why caching was the obvious answer and the wrong one

Before writing a cache, count the repeats. Instrumented `pow`, counting distinct
(base, exponent) pairs by value, over 0.2 s of audio:

| engine | calls | distinct | repeats |
|---|---|---|---|
| `09_radial_9` | 461 895 | 460 963 | 0.2 % |
| `11_merlin_v12` | 565 810 | 565 538 | 0.05 % |
| `01_honda_trx520` | 389 237 | 305 802 | 21 % |

At 2.3 M calls per second of audio, `pow` is where the 10 % lives — and the
arguments are pressure and temperature ratios that change on every call. There is
nothing to memoise. The measured repeat rate is the whole argument, and it cost
one instrumented run to get it.

### Could a faster `pow` get it back?

`examples/pow_probe.rs`, 4 M arguments over the engine's domain, same machine:

| candidate | ns/call | worst error | over 2 ULP |
|---|---|---|---|
| musl port (today) | 58.3 | -- | -- |
| `exp2(y * log2 x)` | 16.4 | 85 ULP | 73 % |
| do-nothing lower bound | 6.5 | wrong | 100 % |

The speed is there and the accuracy is not, for a structural reason: `log2` in
double is accurate to ~1e-16 *relative*, and multiplying by an exponent of 4 on a
base of 1e6 makes the absolute error in the exponent ~1e-15, which `exp2` turns
into tens of ULP. The fix is the standard one -- carry `log2` as (hi, lo) with a
`2^(j/32)` reduction table and a short polynomial -- and it should land near
20-30 ns at one or two ULP. That is 2-3x on `pow`, i.e. 5-9 % of a render, for a
new implementation plus a ULP gate and one more re-record.

### The faster library exists

Same 4 M arguments, same machine, same accumulated result:

| implementation | ns/call | accuracy | FMA | licence |
|---|---|---|---|---|
| musl port (today) | 58.3 | ~0.5 ULP | no | MIT |
| `exp2(y * log2 x)` | 16.4 | 85 ULP | no | -- |
| glibc `pow` | 13.2 | 0.52 ULP | no | LGPL |
| ARM optimized-routines | 15.4 | 0.54 ULP | no | MIT / Apache-2.0 |

`ARM-software/optimized-routines`' `math/scalar/ha/pow.c` is the code glibc
adopted: 3.8x faster than the musl port, permissive, and with an explicit no-FMA
path (0.511 ULP). Porting its ~380 lines and 128-entry table to Rust is the
route back to parity on speed without giving up portability or determinism.

CORE-MATH -- correctly rounded, MIT-ish -- was the other candidate and is
reachable through `fetch_page` even though the sandbox blocks `curl` to GitLab.
Its `pow` leans on `__builtin_fma`, which would mean requiring Haswell or newer,
so it loses on reach rather than accuracy.

## 11. The `pow` port

Step 1 traded 10-15 % for portability because the musl `pow` costs 54 ns against
glibc's 13. The fix was not to write one: it was to port the implementation glibc
itself adopted, from ARM software/optimized-routines (MIT/Apache, no FMA).

`engine-sim-maths/src/pow.rs` is a literal port; `pow_data.rs` is generated from
the C tables rather than transcribed. Both are checked by
`rust/tools/parity/run_pow_parity.sh`, which compiles the vendored C with
`-ffp-contract=off` and compares the two bit for bit:

| arguments | result |
|---|---|
| 1 125 900 across the engine's domain, random bit patterns, zeros, infinities, NaNs, subnormals, negative bases, and bases within 1e-9 of 1 | identical |

In isolation, same 4 M arguments (`examples/pow_probe.rs`):

| `pow` | ns/call | ULP from musl |
| --- | --- | --- |
| musl (before) | 54.4 | -- |
| ours (now) | 19.4 | 1 at worst |

2.8x on the function, and a cheaper one than the C, which measures 17.4 ns: the
difference is call overhead and the measurement's own bookkeeping, not the
algorithm.

What it did *not* do is move the engine: the 400-frame recorded trace, the engine
and the corpus gates all pass unchanged, so the fixtures did not need re-recording
after all.

### End to end

Two builds of the CLI from the same tree, the only difference being which `pow`
the maths crate re-exports -- musl's, and the port. Same machine, 2 s of audio at
60 fps, alternating, best of three, the frame loop's own wall time:

| asset | musl | port | change |
| --- | --- | --- | --- |
| `09_radial_9` | 3 460 ms | 2 969 ms | **-14.2 %** |
| `08_ferrari_f136_v8` | 3 270 ms | 3 074 ms | **-6.0 %** |
| `11_merlin_v12` | 3 344 ms | 2 978 ms | **-10.9 %** |
| `main` | 2 663 ms | 2 412 ms | **-9.4 %** |

Step 1 cost 10.1 % on `radial_9`, 10.2 % on `f136_v8`, 14.9 % on `merlin_v12`
(§10). It is now paid back, to within the noise of a shared machine: the port is
faster than the arithmetic it replaced, and 6-14 % faster than the portable
version that came out of step 1.

The audio gate exists now (§2 of the item 4 plan): 13 engines, three drives, 39
renders, the port against the staged C++ original and against a recorded
baseline of every sample. It agrees on 12 of the 13 engines and names the one it
does not (the Kohler — the port does not light its cylinder in the trace
harness), which is the same claim at a scale the fixtures never reached: two
seconds of a firing engine at the application's own frame pacing, not 400
simulation steps.

## 12. The record every later step quotes

`rust/tools/parity/measure_performance.sh` writes `rust/tools/parity/perf/<sha>.tsv`
now — one row per asset with the engine seconds, the audio seconds, both loops,
both real-time factors and samples per second, headed by the commit and the CPU.
The first file is `perf/51300e3.tsv`, recorded at the commit step 2 starts from;
the step-2 pull request adds `perf/<its own sha>.tsv` beside it, and the two
differ only by the noise of a shared machine, because step 2 changes no engine
code. Every step after this one quotes both files rather than a remembered
number.

What the numbers look like (`51300e3`, one run each, this Xeon under the loads of
the day — the absolute real-time factors are lower than §10's alternating
best-of-three, which is why the TSV names its CPU and its commit):

| asset | port loop | orig loop | port RTF | samples/s |
| --- | --- | --- | --- | --- |
| `main.mr` | 2 323 ms | 2 817 ms | 0.86 | 37 971 |
| `atg-video-2/09_radial_9` | 3 069 ms | 4 420 ms | 0.65 | 28 819 |
| `atg-video-2/08_ferrari_f136_v8` | 3 360 ms | 4 098 ms | 0.60 | 26 324 |

21 assets, 2 s of audio each; the port renders 0.77× real time to the original's
0.65× on this run, and every asset clears the 0.25× floor.

## 13. The linearised shift register (item 4, step 3)

The convolution kept its history in a ring and split every tap loop at the wrap,
so each tap paid a bounds check and the loop carried a branch. The register is
now stored twice and a sample is written to both copies, so the window is one
contiguous slice and every tap loop is a `zip` of two slices. Same products, same
order, same bits (`docs/plan-item4.md` §3.2) — and `pair_bench`, best of six to
eight runs of each build with the builds alternating:

| variant | 5 636 taps | 10 000 taps |
| --- | --- | --- |
| `f` (one chain) | 0.710 → 0.700 (−1.4 %) | 0.710 → 0.710 (0 %) |
| `f_two` | 1.600 → 0.860 (−46 %) | 1.670 → 0.870 (−48 %) |
| `f_pair` | 1.390 → 0.840 (−40 %) | 1.490 → 0.710 (−52 %) |
| `f_pair_two` | 0.870 → 0.720 (−17 %) | 0.870 → 0.780 (−10 %) |

ns/tap. `f` does not move because it is one dependent add per tap: it was never
waiting on the index arithmetic. The interleaved variants were.

At the frame level the same change is invisible, and the measurement is what says
so. Two independent before/after pairs, best of three runs per asset:

| | port | original (unchanged binary) | net |
| --- | --- | --- | --- |
| pair 1 | −9.3 % | −6.4 % | −3.1 % |
| pair 2 | +1.0 % | +0.5 % | +0.5 % |

The second column is the same binary measured next to the port, so it is the
session's own drift: six percent between two runs an hour apart. Divide it out
and the change is somewhere between −3 % and +1 % — below what three repeats can
resolve, because the convolution is a fraction of the frame.

Two things came out of that, and they belong to the harness rather than to the
kernel:

- `measure_performance.sh` takes `PERF_REPEAT` (best of N). One run per asset
  swings about 10 %, which is wider than any of steps 3-6 is expected to make.
- The TSV carries `port_over_orig`: the port's loop time over the original's on
  the same asset in the same run. Comparing that column across commits cancels
  the drift, because both sides were measured next to each other. Absolute loop
  times from different sessions do not compare, and a table that pretends
  otherwise is the most durable kind of wrong.

`perf/e44a516.tsv` is this step's before, `perf/fbc3ef2.tsv` its after.

## 14. Eight lanes (item 4, step 4)

Step 3 made the register contiguous; step 4 spends that on width. Eight output
samples per pass, one per AVX2 lane, one tap broadcast to all eight:

```text
out(s+j) = h[0]*x[j] + h[1]*x[j-1] + ... + h[j]*x[0]      the head
         + h[j+1]*w[0] + h[j+2]*w[1] + ...               ascending taps
```

Each lane is its own sum, taken in `f`'s order, so no output bit moves
(`docs/plan-item4.md` §4.2). The multiply and the add are separate intrinsics —
`avx2`, never `avx2,fma` — because a fused multiply-add rounds once where `f`
rounds twice. AVX-512 is on this machine and unused: §1 found `target-cpu` flags
buy nothing on top of fat LTO and are not portable, and the dispatch here is
`is_x86_feature_detected!` with a scalar fallback, not a build default.

`pair_bench`, best of six runs, this Xeon, 44 100 samples, ns/tap:

| variant | 5 636 taps | 10 000 taps |
| --- | --- | --- |
| `f` (one chain) | 0.71 | 0.71 |
| `f_pair_two` (the step-3 stereo path) | 0.65 | 0.64 |
| `f_multi8` | **0.09** | **0.09** |

1.41 G mac/s to 11.2 G mac/s: **7.9×**. 2 022-tap responses measure the same
0.09–0.10 ns/tap, so it is a kernel property and not a cache-size story.

At the frame level this one is finally resolvable, which is the difference from
§13. `PERF_REPEAT=3`, 21 assets, 2 s of audio each, `port_over_orig`:

| | before (at `70561d2`) | after (`perf/1a3d219.tsv`) |
| --- | --- | --- |
| geometric mean `port_over_orig` | 0.8234 | 0.6803 |
| arithmetic mean | 0.8316 | 0.6927 |
| median | 0.8065 | 0.6570 |
| port RTF, all assets | 1.13× | 1.36× |
| original RTF, all assets (control) | 0.91× | 0.91× |

−17.4 % on the geometric mean, with the original's own loop moving +0.4 % between
the two runs. Per asset the change runs from −2.9 % to −35.1 %, and the order is
the length of the response the asset installs: 1 893–2 022 taps give −3…−4 %,
5 636–5 979 give −13…−18 %, 6 907 gives −17 %, the 10 000-tap clips −19…−25 %,
and the one mono 10 000-tap engine −35 %. The convolution is a share of the frame
loop, and the rest of the per-sample chain and the simulation are untouched by
this step.

That also explains why the plan's 10–15 % estimate was low: it assumed the filter
was ~0.2 s of a ~0.97 s render and the filter itself only got 2.5–4×. It got
7.9×, on a share of the frame that was larger than the estimate.

### 14.1 The offset convention, and the three tests that were not enough

The first version of step 4 was exact in every test it had and wrong in the
synthesizer. `f` writes at `shift_offset` and then steps to `older(...)`, as the
reference does; `push_multi` stepped first and wrote second, and `f_multi` read
its window from `shift_offset` instead of `shift_offset + 1`. Batch and single
sample therefore used two conventions one register position apart.

No test that keeps one path to itself can see that. `f_multi` against eight `f`
calls, from the same starting state, agrees to the last bit over 800 rounds of
eight lanes at every response length tried. The divergence needs a transition,
and the synthesizer makes one at the end of every block — 441 samples is 55
batches of eight and one remainder, so sample 440 is the first that can move.
It moved by 1–3 LSB, from there to the end of every asset:
`docs/plan-item4.md` §4.4 has the numbers and the two tests that now hold it
(`batches_and_lone_samples_can_be_mixed`, and the synth's three-width render).

The kernel numbers above are unaffected: the fix changes where the window
starts, not what is summed. A/B on one tree, best of three runs of
`engine-sim-cli` per asset: `main.mr` 1 685 → 1 690 ms, `honda_trx520`
1 201 → 1 196, `2jz` 1 532 → 1 521, which is the same number three times.

A full `measure_performance.sh` run of the fixed tree on `rustc 1.88.0` is
recorded as `perf/70561d2-1.88.tsv` (its header says `70561d2-dirty` because it
ran before the fix was committed; it is the tree this commit lands). It puts the
port at **1.38× real time** — the same as the 1.377× recorded at `1a3d219` — but
its geometric mean `port_over_orig` is **0.7165** against 0.6803, because the
*original* ran at 1.00× that session and 0.95× this one. Same port, same speed,
ratio 5% apart. That is the noise the ratio is supposed to cancel and does not
once the two columns come from different sessions, which is why the §14 table
stays as recorded and why every number above is quoted as a pair.

## 15. Installing the pinned toolchain here

`rust/rust-toolchain.toml` pins the compiler, and `rust/tools/bootstrap-toolchain.sh`
installs it — no rustup, and not in `/tmp`:

```sh
rust/tools/bootstrap-toolchain.sh            # into .toolchain/rust, ~30 s
source .toolchain/env.sh                     # PATH, LD_LIBRARY_PATH, CARGO_HOME
```

The version is read from `rust-toolchain.toml`, so pinning and installing cannot
drift apart, and the prefix defaults to `.toolchain/rust` **inside the
checkout**: this environment resets anything outside the workspace folder
between sessions, and a toolchain outside it is a 510 MB reinstall before the
first `cargo test`. `.toolchain/` is in `.gitignore` (earlier revisions said
`.git/info/exclude`, which was only true of the clone that added it by hand), so
it is in the repository's tree but never in `git status` — 510 MB is not going
into a commit, and the ten-second install is the whole point of not doing so.
`CARGO_HOME` lives next to it for the same reason: the registry cache is the
other half of a rebuild.

Three things the script does that the first revision did not, all of them paid
for by a session that started without a toolchain:

- **`--check`** answers "did the reset take it with it?" without touching the
  network, and exits 1 when the pin is missing or is a different compiler. That
  makes the restore one line: `bootstrap-toolchain.sh --check ||
  bootstrap-toolchain.sh`.
- **it smoke-tests the result** by compiling and linking a `fn main() {}`. The
  PyPI wheels carry **no linker** — rustc 1.100 then defaults to the
  self-contained one, which is not in the wheel either — so `rustc hello.rs`
  fails with *"the self-contained linker was requested, but it wasn't found"*.
  When that is the case the script puts the system-linker flags into
  `env.sh`/`--env` (`-C link-self-contained=no -C link-arg=-fuse-ld=bfd`). They
  choose a linker and change no generated code, which is why every trace and WAV
  baseline in this repository still stands; the npm components ship `rust-lld`
  and get no flags at all, decided by looking for it in the installed tree.
- **it replaces a prefix rather than merging into it.** Installing 1.100.0 over a
  1.99.0 tree left the older `rust-lld` behind, and the install then looked like
  it had a linker it did not have — the smoke test caught it, the replace fixed
  it.

`static.rust-lang.org` is unreachable from here, so two mirrors are used, in
this order:

- **PyPI, `rustc-bin`.** Wheels that *are* a Rust distribution, one per target,
  unpacked as a normal prefix (`rust/bin/rustc`, `rust/lib/rustlib/…`). Their
  release numbers are the compiler's -- `1.100.0.post3` unpacks to
  `rustc 1.100.0 (0ef1bc386 2026-11-09)`, LLVM 23.1.5 -- so the pin installs
  exactly. The wheel carries rustc, cargo and rustdoc and nothing else: no
  `rustfmt`, no `clippy`, no `llvm-tools`. That is what §2's "the packaged
  toolchain available here does not ship `llvm-profdata`" was describing.
- **npm, `@rustbin/*`, as the fallback.** One package per component, each
  tarball shipping its own `install.sh`, which is what makes the merge a normal
  prefix. Cargo's package version is not the Rust version (`0.89.0` when rustc
  is `1.88.0`), so the script asks the registry for the tarball rather than
  building the name. That mirror is frozen at **1.88.0**, so it covers whatever
  PyPI does not carry -- and it is where §2's second compiler came from.

Earlier revisions of this section said the pin "cannot be installed from here"
and told the reader to run `RUST_VERSION=1.88.0` instead. That was wrong, and
wrong expensively: the route was one `pip install` away, and every session that
read this section ran gates on 1.88.0 instead of the pinned compiler. Everything
in this file that says "1.88" was measured on exactly that -- including the four
gates in `docs/plan-item4.md` §4.4, whose bit-exactness is the source's rather
than the compiler's.

The PyPI wheel does not link on its own, and the failure is not obvious. Its
sysroot ships no self-contained linker, while 1.100's `x86_64-unknown-linux-gnu`
asks for `lld`: a plain `cargo build` stops at *"the self-contained linker was
requested, but it wasn't found in the target's sysroot, or in rustc's sysroot"*.
Turning that off (`-C link-self-contained=no`) only moves the problem — `cc` is
then handed `-fuse-ld=lld`, and there is no `ld.lld` here. The combination that
works is to keep the system GNU linker:

```sh
export RUSTFLAGS="-C link-self-contained=no -C link-arg=-fuse-ld=bfd"
```

That is what the 1.100 numbers in §2.1 and the gates in `docs/plan-item4.md`
§4.4 were built with, and the gates report the same counts as the 1.88 builds
(21 375 / 89 640 / 39 of 39) — linking options do not change codegen, which is
also why they can be added without re-recording anything.

That line is not the whole story, because one channel does not inherit it.
`cargo test --release` with no arguments also runs doctests, and cargo compiles
those through `rustdoc`, which is given `RUSTDOCFLAGS` and never `RUSTFLAGS` --
its command line carries the profile's `-C lto=fat` and none of the two flags
above. The single doctest in the vendored `libm` (`libm_helper::Libm`, line 10)
then aborts with the same self-contained-linker error, and the run reports
**265 passed, 1 failed** where it should report 266 and none. Mirroring the
variable closes it:

```sh
export RUSTDOCFLAGS="$RUSTFLAGS"
```

Verified: **266 passed, 0 failed**, doctest included. Nothing else changes --
`cargo test --release --all-targets`, the command CI and `docs/next-steps.md`
§0 use, does not run doctests at all, which is why CI was green while a plain
`cargo test` on this sandbox was not.

Supplying a real `rust-lld` instead does not work, and it is worth recording
that it was tried: npm's `lld` copied to `lib/rustlib/x86_64-unknown-linux-gnu/
bin/rust-lld`, to `lib/rustlib/x86_64-unknown-linux-gnu/lib/self-contained/
rust-lld` or to `lib/rustlib/bin/rust-lld` still produces the same "wasn't
found in the target's sysroot, or in rustc's sysroot" message, so rustc is not
looking in any of the three and guessing further is not a good use of a
session. The flags are the route.

If a linker matching the toolchain's own LLVM is wanted, npm has one:
`llvm-runtime-lld-linux-x64` (7 MB) carries `ld.lld` 23.1.5. It needs
`libLLVM.so.23.1`, and the wheel already installed that file under a suffixed
name, so a symlink is enough:

```sh
mkdir -p /tmp/lld && ln -sf "$PWD/.toolchain/rust/lib/libLLVM.so.23.1-rust-1.100.0-stable" /tmp/lld/libLLVM.so.23.1
export PATH="$LLD_PACKAGE/bin:$PATH" LD_LIBRARY_PATH="/tmp/lld:$LD_LIBRARY_PATH"
export RUSTFLAGS="-C link-self-contained=no"
```

Verified: the workspace builds and the rendered audio is byte-identical to the
bfd-linked build (`cmp` on a 176 938-byte WAV). The bfd route stays the default
because it downloads nothing; this one is for when link time or fidelity to the
intended linker matters. Building lld from `llvm-project` is the third option
and is hours on two cores — `cmake` and `ninja` are not even installed here.

### 15.1 The oracle's maths check had to be provable

`oracle_maths_check` is what stops the C++ oracle from quietly calling glibc
while the port calls `engine-sim-maths`. It is three lines of `nm` and
`objdump`, and both of its halves have been wrong here:

- The first half piped into `grep -q` under `set -o pipefail`. `grep` exits at
  the first match and kills `nm` with SIGPIPE, so a binary that *contained* `sin`
  failed the check roughly nine runs in ten — the match was what made it fail.
  Both listings go to a file now and are searched there.
- The second half then stopped reporting anything, which is the quieter failure:
  a binary calling `tan@plt` passed.

`rust/tools/parity/oracle_maths_selftest.sh` builds three binaries — one with no
archive at all, one that defines its own `sin` and calls the platform's `tan`,
and one linked against the archive with the flags every harness uses — and fails
unless the check rejects the first two and accepts the third. It runs in about a
second once the archive is built.

### 15.2 A table of zeroes is not a measurement

`measure_performance.sh` built its two binaries with `cargo build -p
engine-sim-cli -p engine-sim-script --examples`, and `--examples` selects the
example targets *only*: `engine-sim-cli` was never built. The script then ran a
binary that was not there, parsed no timing line out of the silence, and
reported every asset at **2000× real time** — passing, because the only failure
mode it had was being too slow. It looked like the best run on record.

It is `--bins --examples` now, and the script fails if either binary is missing.
Both of the harness bugs in this section have the same shape: a check that
reports success because it never ran. The toolchain side has the same lesson at
§15: a reset that takes `.toolchain/` and the target directory but leaves
cargo's fingerprints makes `cargo build` say "Finished" in 100 ms and produce
nothing — `cargo clean -p <crate>` first.

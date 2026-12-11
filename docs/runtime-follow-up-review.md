# Runtime follow-up review: setup, inspection and WAV input

## Scope and delivery

Continuation of `runtime-publication-review.md`, performed in the requested order:
(1) simulator ownership/failure paths, (2) public inspection APIs, (3) malformed
WAV input, followed by combined regression and parity rounds. Changes are
committed locally only: no push, PR or GitHub Actions run was requested or used.
This is targeted evidence, **not a claim that the repository has no bugs**.

## 1. Build/simulator ownership

### Confirmed failures

- A graph with a disconnected cylinder intake or exhaust could publish an engine,
  then panic in core assembly after simulator setup had consumed it. The regression
  uses the real Kohler engine graph and disconnects runtime inputs through the
  public graph API; it is not a claim that the source compiler accepts an omitted
  required argument. Before the fix, the intake case panicked with `cylinder head
  must have an intake`. Setup now checks the head/local-cylinder/intake/exhaust
  connections while borrowing the pending publication. Repeated rejection leaves
  diagnostics unchanged and the engine available to `build` for inspection.
- An extreme, finite exhaust length supplied in script source overflowed
  `DelayFilter`'s `samples + 32` calculation after ownership transfer. A bounded
  debug regression reproduced `attempt to add with overflow` without allocating
  the oversized buffer. Setup now rejects negative/non-finite lengths and sample
  counts outside the delay filter's integer representation before transfer.
  Unit tests include infinities, NaN, signed zero and representational boundaries.

### Additional rounds

A matrix covers build-to-build, build-to-simulator, simulator-to-build and
simulator-to-simulator calls on two publication fixtures, with three retries per
case. A two-response engine covers successful loading of one file followed by a
missing second file, repeated failure, repair and successful one-shot setup.
The existing file-repair test now also covers zero channels, a truncated container
and a frame count unsupported by the raw `i16` consumer before successful repair.

Remaining limitation: representable allocations may still exhaust memory. These
checks do not provide arbitrary panic recovery or validate every physical engine
parameter. The core `Simulator::new` API is still an infallible, ownership-taking
constructor with structural preconditions; this review hardens the script wrapper.

## 2. Inspection APIs

### Confirmed failures

`Graph::value_of`, an optional value query, panicked on absent port IDs and dangling
input connections. It now returns `None` for invalid ports/owners, including
recursive input queries. The private object-reference lookup used by fuel
inspection likewise checks ports, owners and forwarding interface IDs rather
than indexing blindly. Regression tests reproduce the old value-query panics and
exercise dangling parameter ports/owners for typed inspection.

### Additional rounds

- Every wrong-class node and out-of-range IDs queried through function/fuel
  inspection, before and after execution: no generated caches or error pollution.
- All optional EngineContext object getters on absent IDs, plus empty collection
  and selection getters. Cylinder/journal index lookups deliberately retain their
  documented zero fallback; an initial test expecting minus one was corrected,
  not treated as an implementation bug.
- Every port queried after dangling-owner mutation; all inputs replaced with
  invalid connections; a self-referential value query bounded by the depth guard.
- Valid value/function/fuel controls remain successful.

Raw indexed `Graph::node`/`port` accessors still require valid IDs. Arbitrarily
mutating a graph and executing it is not made universally safe by these changes.

## 3. WAV structural validation

### Confirmed failures and policy

The parser accepted zero-channel/zero-derived-width formats and could return fewer
samples than its declared frame count (e.g. one-byte block alignment), or return
no samples for a nonempty data segment with no full frame. Regressions failed
before the fix; the deterministic mutation campaign independently exposed the
zero-derived-width case. Successful decoding now guarantees positive channels,
derived sample width and frame count, and `frames == samples.len()`.

Chunk payloads were clamped to physical EOF and the declared RIFF boundary was
ignored. The parser now respects that boundary and rejects truncated containers,
headers, payloads and padding instead of silently accepting shortened data.
Trailing bytes outside a complete RIFF container are ignored, not parsed as
chunks. Every byte truncation of a small valid file, maximum declared chunk sizes,
partial headers, missing odd-chunk padding and data outside the container are
covered.

Source review of Delta Studio's Windows WAV reader found division by channel count
and a read error for short payloads. Windows `mmio` was not executed here. These
checks are an explicit malformed-input safety policy, not a bit-for-bit
malformed-file compatibility claim. Valid-input compatibility is established by
the existing reference gates. The reference's unusual raw/interleaved `i16`
interpretation, frame count and derived-width calculation remain unchanged for
accepted files; this is not a general audio-format decoder or strict validation
of every WAV metadata field.

### Additional rounds

- Existing header-byte mutations and width boundaries, with data large enough to
  contain a frame at the largest supported test alignment.
- Four fixed xorshift seeds, 12,000 bounded cases each (48,000 per campaign),
  combining byte mutations, truncation and container-length rewriting. Successful
  results assert the decoded invariants; rejected input must not panic.
- All ten shipped impulse responses decode and satisfy those invariants.
- Malformed-file repair/retry tested end-to-end through simulator setup.

Reading still loads a whole file into memory. No arbitrary file-size limit,
allocation-failure recovery, coverage-guided fuzzing, sanitizer campaign, 32-bit
execution or Windows execution is claimed.

## Final local validation

After the last fixes, no further failures were found in these rounds:

1. Three combined debug rounds of script unit tests and inspection/publication
   integration tests (including the 48,000-case mutation campaign each round).
2. Workspace `cargo test --locked --offline --all-targets` in debug and release.
3. Release examples/binaries and full script parity: all gates pass, including
   10 WAVs sample-identical and 27 engine cases checkpoint-identical to reference.
4. Audio parity: 135 runs, 5,299,421 samples, 44 baseline renders unchanged;
   player/CLI parity: 9 runs; keyboard input and terminal restoration gates pass.
5. Three final combined release rounds: **123 unit + 6 inspection + 10 publication
   tests passed in each**, including the mutation campaign each time.
6. Changed-file formatting with available rustfmt 1.99; diff checks,
   AGENTS.md checks (61 inline claims), and staged plan checks. Compilation and
   tests use the pinned Rust 1.100 toolchain. The 1.100 formatter package was not
   available locally; no CI formatting result is claimed for this change.

An initial audio-gate invocation began before release examples were ready and
exited at its prerequisite check. After examples and binaries were built, the
full audio/player/keyboard sequence passed; no baseline was rewritten.

The final rounds found no additional bugs **within this tested scope**. The
limitations above remain; passing tests are not proof of global correctness.

## Additional testing after `14f15f3`

New edge cases, not just reruns of the original corpus, found two more issues:

1. **Long generated impulse response:** the public `build::impulse_response`
   helper overflowed signed multiplication on a 300,000-sample request. The debug
   regression reproduced `attempt to multiply with overflow`, with a bounded
   allocation below 1 MB. Reduce the index modulo 4001 before multiplication and
   modulo 256 before calculating the envelope; the intermediates now fit even on
   32-bit hosts. The test checks every sample against an independent wide-integer
   formula and checks the ordinary 512-sample prefix. This preserves the reference
   fallback but is not a C++ compatibility claim beyond its signed-overflow range.
   Memory availability still bounds allocations; this is not OOM recovery.
2. **Stale inspection output:** an output-cache entry for an absent owner could
   bypass the new optional-query validity check and return a value. The regression
   failed before the fix. Validate node existence before consulting cached
   execution outputs, so an invalid owner consistently returns `None`. This
   concerns callers mutating the public graph, not normal compiled execution.

Additional tests cover **576 valid WAV layouts**: one to four channels, one to
8 frames, unknown chunks before/between/after the known chunks, and six even/odd
chunk sizes. All preserve the intended first-`frames` raw/interleaved sample
semantics. Optional value inspection also covers unary forwarding chains at
lengths 1, 128, 256, 257 and 300: valid shorter chains retain their values and
queries beyond the existing depth budget return `None`.

After the fixes, three debug and three release rounds each passed **125 unit,
8 inspection and 10 publication tests**, including the existing 48,000-case WAV
mutation campaign. Workspace all-target tests passed in both profiles. Release
examples and binaries, changed-file formatting (available rustfmt 1.99), full
script parity, audio parity (44 baseline renders; 5,299,421 samples across the
matrix), player/CLI parity, keyboard/terminal restoration, documentation checks,
diff checks and staged plan checks pass. No new failures were found in those
final rounds; the scope/limitations above still apply. No push, PR, Actions run
or baseline rewrite was performed.

## First-step and initial-clock testing after `30b7005`

A script publishing `engine e()` without a crankshaft could successfully transfer
ownership through the simulator wrapper, then panic on its first simulation step.
A temporary probe executed exactly one step and reproduced an out-of-bounds
access using an uninitialized body index (`usize::MAX`). No frame loop was used.
The permanent regression instead requires simulator setup to reject the engine
before transfer. Three retries preserve the diagnostic header and leave the
publication available for ordinary build/inspection. Publishing/building the
engine itself remains allowed; only simulator setup requires a crankshaft.

Initial simulation clocks were another unchecked prerequisite: setup accepted
zero, negative and non-finite frequencies. A regression expecting a setup error
for zero failed before the change. The script wrapper now requires a positive,
finite frequency whose reciprocal is also positive and finite. Script-level
cases cover zero, negative, infinity and NaN (the latter two generated by floating
arithmetic); unit cases additionally cover signed zero, the smallest positive
subnormal (reciprocal overflow), and valid representational extremes. Setup
rejection is repeatable, does not set an execution error, preserves diagnostics,
and leaves ownership available through `build`.

These are explicit safe-wrapper preconditions, not reference parity claims for
invalid engine configurations. The core constructor is unchanged. Extremely
large but representable frequencies can still require impractical work: the check
is not a simulation work budget, memory guarantee or general validation of all
physical parameters. Nor does it guarantee that arbitrary later direct mutation
of a simulator's public fields is safe.

After these changes, three debug and three release combined rounds each passed
**126 unit + 8 inspection + 12 publication tests**, including the existing bounded
WAV mutation campaign. Workspace all-target tests pass in both profiles. Release
examples/binaries, full script parity, audio parity (135 runs; 44 baseline renders
unchanged), player/CLI parity and keyboard/terminal restoration all pass again.
Changed-file formatting uses available rustfmt 1.99, compilation/testing uses the
pinned Rust 1.100, and diff, documentation and staged plan checks pass. No further
failures were found within these rounds' scope. No push, PR, GitHub Actions run or
baseline rewrite was performed.

## Snapshot and filesystem testing after `8c10a7a`

This pass added coverage without finding another production-code defect:

- A real Kohler publication is followed by deliberately invalid live source
  mutations: engine name/frequency/lists, bank cylinders/head, exhaust length and
  impulse-response linkage, and response filename/volume. Simulator setup still
  uses the published snapshot, retains the expected name/crank count/frequency,
  loads its original response, and completes exactly one simulation step. The
  diagnostic header remains unchanged. After removing the original WAV, a second
  setup attempt still reports consumption rather than attempting another read.
- The existing file-repair regression now puts a directory at the required WAV
  path. Three setup attempts return path-qualified errors without consuming the
  engine, changing diagnostics or recording an execution error. Removing that
  directory and proceeding through malformed-file repairs to a valid file still
  allows setup.
- A channel/alignment cross-product exercises **8,385 cases** (channels 0 through
  64; alignment 0 through 128), checking acceptance against the existing raw-i16
  consumer rules and checking the exact sample prefix, frame count and derived
  bit width for accepted files. This intentionally does not impose new format
  policies or claim malformed-file parity with Windows mmio.
- Direct file reads cover directory, absent, empty and NUL-containing paths.
  Repeated directory/absent-path errors include the path, do not create files,
  and do not panic. OS-specific error wording is not pinned.

Three combined debug and three release rounds each pass **128 unit + 8 inspection
+ 13 publication tests**, including the previous mutation and valid-layout
campaigns. Workspace all-target tests pass in both profiles. Release examples and
binaries, full script parity, full audio parity (44 baseline renders unchanged),
player/CLI parity and keyboard/terminal-restoration gates pass again. Changed-file
formatting (available rustfmt 1.99), documentation, diff and staged plan checks
pass. These are test-only changes; no runtime behavior or baseline was changed.
No further bugs were found within this pass's tested scope. All previously stated
limitations remain. No push, PR or GitHub Actions run was performed.

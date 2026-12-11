# Script execution and generated-curve review

> The initial findings below are historical. The validation and configurable
> sample budget described in **Implemented policy and budget** supersede the
> previously open harmonic-input and script sample-write policy questions.

## Scope

Follow-up to `runtime-follow-up-review.md`: bounded harmonic-cam generation,
curve materialization, failure ordering and retry behavior. This pass does not
establish a new policy for physically invalid profiles or cap generation work.
No push, PR or GitHub Actions run was used.

## Confirmed indexing bug and narrow fix

Inserting a NaN x-coordinate as the first point in a Function panicked in Rust at
`function.rs` with `index out of bounds: the len is 0 but the index is 0`.
`closest_sample(NaN)` deliberately returns zero even on an empty curve;
`add_sample` incorrectly interpreted that as an existing sample index. A core
regression failed before the fix. The same case is reachable through script
`curve.add_sample(0.0 / 0.0, 2.0)` followed by `Program::function` materialization.

The fix tests actual emptiness for the first insertion, rather than relying on
the closest-sample sentinel. Existing closest-sample NaN behavior remains intact.
Core and script tests verify insertion and subsequent materialization without
panicking. Accepting this point is **not** an endorsement of NaN coordinates as
physically valid; its domain can still contain NaN. The C++ source shares the
sentinel/index assumption and can read uninitialized storage for this case; no
C++ malformed/NaN-input compatibility claim is made or used as an oracle here.

## New bounded coverage

`generated_curve_tests.rs` covers:

- Step counts -3, 0, 1, 4, 5, 6, 7, 16, 100 and 2048; no unbounded generation
  requests are executed. Count is zero for nonpositive counts and otherwise
  `2 * steps - 1`. Three executions of a Program do not duplicate points.
- Positive finite profiles: ordered symmetric domains, positive finite filter
  radii, and finite triangle/Gaussian queries at five domain positions.
- Zero duration, zero/insufficient lift, zero/negative gamma and runtime NaN
  duration, with eight steps each. These tests characterize legacy behavior;
  they do not assert physical validity or require future code to preserve it
  if an explicit rejection policy is adopted.
- A valid generation followed by an engine-construction error and a later
  generation. The earlier point count remains fixed, the later generation does
  not run, retries return the original error and ownership transfer is blocked.
- Four finite profiles (6, 7, 16 and 100 steps) against paired `.objects` dumps
  under `tests/fixtures/harmonic_curves`: bit-exact domain/range/order checks and
  17 triangle probes per curve.

Reference recordings were made locally from the repository's C++ scripting
oracle using the shared maths-linking harness (not an independent formula):

```
WORK=/tmp/curve-review-oracle bash rust/tools/parity/build_script_reference.sh
rust/target/release/examples/ir_dump <fixture.mr> es > /tmp/curve-review-oracle/curve.ir
/tmp/curve-review-oracle/script_reference --objects <fixture.mr> /tmp/curve-review-oracle/curve.ir
```

Each dump/IR invocation was bounded by a timeout (5/10 seconds), output captured,
and each result checked to contain fewer than 100 lines. Tests ignore graph node
IDs and compare the curve records. No invalid-input reference probe that could
run indefinitely was attempted. These reference fixtures are separate from the
full parity script; `cargo test` runs their comparisons.

## Open policy and resource risks

The probes confirm degenerate numeric results still exist: five steps yield an
infinite filter radius; zero/insufficient lift, some negative gamma values and
NaN duration yield NaN radii. Zero duration can produce a zero-radius profile.
Execution currently accepts these cases. The shape may be meaningless even when
materialization is structurally safe. No blanket non-finite-input guarantee is
claimed for all core curve/filter APIs.

Generation still loops over the script's requested positive i32 step count.
Large requests may consume excessive time/memory, and sorted materialization can
incur repeated vector insertions. The tests deliberately stop at 2048 steps;
they do not prove large workloads practical. This remains an unresolved resource
policy, not a fixed issue. A follow-up should choose an explicit rejection policy
for invalid inputs/derived values and a documented, preferably configurable
sample/work budget before changing legacy semantics. No arbitrary hidden cap was
added here.

## Validation

After the fix, three debug and three release rounds each passed the seven core
Function tests, five generated-curve tests, eight inspection tests and thirteen
publication tests. Workspace all-target tests pass in debug/release. Release
examples and binaries build. Full script parity, audio parity (44 baseline
renders unchanged), player/CLI parity and keyboard/terminal restoration pass.
Changed-file formatting uses available rustfmt 1.99; compilation/tests use pinned
Rust 1.100. Documentation, diff and staged plan checks pass before commit.

No further failures appeared in these rounds, but the explicitly identified
numeric-validation/work-budget risks remain open. This is not a general
bug-free, panic-recovery or security certification.

## Implemented policy and budget

Harmonic actions now return a terminal execution error instead of accepting:

- Non-finite or non-positive duration.
- Non-finite/non-positive gamma, or gamma with a non-finite reciprocal.
- Non-finite lift or lift at/below the core's numeric `50 * THOU` threshold.
- Step counts at/below five.
- Unrepresentable derived geometry: zero/non-finite angle, frequency, extent or
  filter spacing, overflowing Gaussian support/domain span, or non-finite
  generated coordinates/heights. Normal evaluation order is unchanged.

The lift comparison uses the core's numeric constant, without a fuzzy epsilon.
Script unit arithmetic may differ from that threshold by an ULP; tests use a
round-tripped core threshold for exact equality. This is floating-point policy,
not an assertion that all physically equivalent spellings have identical bits.

All points are staged before applying a harmonic action. A returned validation,
budget or staging/reservation error leaves its prior sample values, filter-radius
setting and quota usage unchanged. Earlier successful actions are retained; later
actions do not run. Normal terminal-error handling blocks retry/resumption and
ownership transfer. This is action-level handling of returned errors, not a
transaction over all Program state or arbitrary panic/allocation-abort recovery.

`program::DEFAULT_SAMPLE_BUDGET` is **10,000 sample writes per Program**. It is a
conservative default independent of the number of target functions: ordinary
`add_sample` costs one, and harmonic generation costs `2 * steps - 1`. Quota
checks use checked arithmetic before generation loops/allocations, preventing a
large i32 step count from bypassing the limit. Failed writes do not spend quota;
successful writes spend it even if their target is never published. Disabled or
unconnected/no-op actions do not spend it. Publication, cache generation,
inspection, successful execute retries and failed execute retries do not reset
or consume additional quota. Ordinary add_sample retains its earlier numeric
semantics (including NaN); harmonic validation is not a blanket finite-only
policy for arbitrary raw curves.

Library configuration, before initialization or execution:

```rust
let mut program = Program::new(graph);
program.set_sample_budget(20_000)?;
program.execute()?;
assert!(program.sample_writes() <= program.sample_budget());
```

Zero is allowed and forbids sample writes. Once initialized, configuration
changes return an error without changing the existing limit; changing the limit
cannot revive a failed execution. Existing CLI consumers use the default; this
change adds a library API, not new command-line flags. Raising the limit permits
more work, including repeated sorted insertions during curve materialization.
The quota bounds script sample writes, not compilation work, every core API,
all memory allocations, all transcendental-function costs or total process time.
Callers can still impose process-level time/memory limits.

### Policy validation

Tests now expect rejection rather than pinning the old degenerate behavior.
Cases cover zero/negative/NaN/infinite inputs, exact lift threshold, tiny gamma
with reciprocal overflow, huge/tiny finite durations causing derived overflow,
steps at/below five, unchanged prior points/filter radius, stable retry errors,
and blocked transfer. Budget tests cover zero/exact/one-over boundaries, shared
quota across ordinary and harmonic actions and multiple targets, overrides,
configuration locking, disabled actions, and publication/inspection not resetting
or spending quota. A private unit test checks the largest i32 harmonic request's
count against the default quota, and usize counter overflow, **without executing
an enormous generation loop**. The override integration case stops at 10,001
points; other generation controls remain bounded.

Three debug and three release rounds each pass **129 unit + 9 generated-curve
+ 8 inspection + 13 publication tests**. Workspace all-target tests in both
profiles, release examples/binaries, four recorded finite harmonic references,
full script parity (27 engine cases and 10 WAVs), audio parity (44 baseline
renders unchanged), player/CLI parity and keyboard/terminal-restoration gates
pass. No reference or audio baseline was rewritten. Formatting uses available
rustfmt 1.99, compilation uses pinned Rust 1.100; diff, documentation and staged
plan checks pass before commit. No PR, push or Actions run is used.

The sandbox refresh retained prior local source files but lost their unpublished
Git commit objects. The branch index was recovered from the last merged base
without overwriting those files. The new local commit preserves those earlier
local-only fixes/tests as well as this policy, rather than discarding their work.

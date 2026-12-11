# Simulation lifecycle and audio shutdown review

Reviewed 2026-11-23 on Linux, pinned Rust 1.100.0. Device-free tests use the
TRX520 fixture and unit impulse responses; no physical audio device is required.

## Reproduced and fixed

- Enabling the audio worker hid unread inline output until another render.
  Preserve it in a simulator-owned FIFO before switching readers.
- Disabling the worker copied its arbitrary-length pending queue into the fixed
  synthesizer ring. A bounded 300-block probe lost 44,100 of 52,921 samples.
  Retain collected output outside the ring, in order ahead of newer output.
- Successive `simulate` calls compared their duration with lifetime rendered
  samples, so a second call did not advance. Targets are now relative to entry.
  Physics/audio state continues, while telemetry and schedule time restart;
  build settings are not automatically reapplied.
- A sink returning more than offered overflowed runner accounting. Clamp its
  returned count to the offered slice, matching the player's Recorder policy.
- Finalization read only 8,192 queued samples before closing. A zero-duration
  run with 20,000 queued samples reproduced the incomplete drain. Drain until
  empty before close; sink refusal consumes the offered block and cannot spin.

## Coverage and evidence

`engine-sim-core/tests/audio_lifecycle.rs` has seven bounded tests: unread inline
output, a backlog larger than the ring, repeated/idempotent toggles including
in-flight jobs, empty and partial reads across successive transitions, idle
switches, rendering without input/IR, and frame-boundary switching with matching
physics state, sample bytes and RNG continuation. Core worker tests additionally
check idle/in-flight drop and injected worker failure with five-second completion
waits, alongside the existing multi-block equivalence test.

`engine-sim-cli/tests/lifecycle_tests.rs` has four tests, each covering inline and
worker modes: three successive runs, zero-duration/refusing-sink shutdown,
overclaiming sinks, and complete draining before close.

All tests passed in three debug and three release lifecycle rounds (14 tests per
round, including the existing worker equivalence test). Full workspace
`cargo test --locked --offline --all-targets` passed in debug and release.
Full script parity passed; audio parity matched 5,299,421 samples across its
matrix and all 44 recorded render baselines. Null/paced player parity passed
(nine runs); keys PTY checks passed ordinary and Ctrl-C terminal restoration.
No baselines changed. Gate logs are `/tmp/lifecycle-*` in the review workspace.
The first audio gate launch rejected an old oracle's maths linkage; a fresh
WORK directory with the pinned environment passed. The first keys launch lacked
cargo on PATH; the toolchain-environment retry passed.

## Limits and contracts

There is no general simulator stop/restart API: stopping means ending the frame
loop, collecting the last dispatched block, draining output, and closing the
sink. Disabling async waits for an in-flight render; it does not cancel it.
Worker drop closes the job channel and joins after finite rendering completes.
The rendered-result channel is unbounded, so dropping without collecting does
not deadlock on a full result queue. Discarding the simulator discards its output.

The injected worker panic test checks failure detection and teardown, not
recovery: collection still panics on worker failure and the moved synthesizer is
not restored. `simulate` is not a panic-recovery boundary and does not promise
sink close if a callback/worker panics. No fallible sink API or transactional
worker recovery was introduced. Renderer dispatch still requires collection
before another dispatch and input/IR setup must respect worker ownership.
Output buffering remains potentially unbounded if callers never consume it;
this change prevents mode switches from silently truncating an existing queue,
not a process-memory guarantee. Fixed-ring overwrite semantics within ordinary
inline synthesis are unchanged. Physical ALSA teardown remains untested here.

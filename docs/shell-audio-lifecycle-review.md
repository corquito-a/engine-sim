# Shell audio lifecycle review

2026-11-23, Linux sandbox, pinned Rust 1.100.0. No window or audio device was
opened. Source-only snapshot refresh was reconciled with the pushed branch
history before editing; all prior pushed work was preserved.

## Reproduced issues

The Windows waveOut sink is now compiled in library unit tests on every target,
with only its C boundary replaced by a thread-local fake. Production linking
remains Windows-only. Probes against the original sink reproduced:

- Partial prepare failure closed the device without unpreparing earlier headers.
  Opening now establishes an owning sink immediately; its Drop cleans up each
  successfully prepared header on any later prepare failure.
- Repeated close called reset/close with handle zero. Close is now a no-op after
  ownership is cleared, and writes after close return zero without device calls.
- Normal close reset queued buffers immediately, discarding the tail. It now
  polls for completion before reset, with a two-second polling deadline. On
  deadline it resets outstanding buffers, so a stalled device can still cause
  intentional tail loss. The deadline bounds polling, not time inside C calls.
- Failure of reset/unprepare was previously ignored while buffer memory was
  freed. If those operations fail, driver-visible allocations and the handle
  are now intentionally retained rather than risk a use-after-free. The sink is
  logically closed and cannot be used again. This is bounded per failed sink,
  not a resource-leak-free recovery mechanism.

Zero/overflowing sample rates are rejected before opening; byte-rate arithmetic
is checked. The normal application's 44,100 Hz behavior is unchanged.

## Shell loop

The shell does not use the CLI runner, so it needs its own final output drain.
A shared device-free helper now drains all queued output and clamps accepted
counts to samples offered. The window loop uses it both per-frame and at final
collection. A 20,000-sample backlog under the old one-read policy reproduced only
8,192 samples consumed. The new tests verify complete exact-order output in
inline/worker modes and finite draining with absent/refusing/overclaiming sinks.
The real waveOut implementation already returns bounded counts; the clamp is
defensive coverage, not a reproduced malicious-device count failure.

The large backlog test models queue states exposed by Simulator; the ordinary
window loop usually renders less than one scratch buffer per frame. It is not
a claim that a stock interactive run accumulated that backlog on real hardware.

## Coverage and results

Eight fake waveOut lifecycle tests cover all prepare failure positions, open
failure, repeated close/closed writes, accepted-prefix reporting after write
failure, graceful tail completion, stalled-close timeout fallback, reset/unprepare
failure retention and invalid rates. Two existing layout/volatile-flag tests now
also run without Windows. The fake models completion during polling without
writing through shared Rust references or spawning racing driver threads.
Two output-helper tests cover the queue/accounting matrix above.

Three debug and three release rounds of all shell tests passed: 45 library tests,
six binary tests, eight integration tests and one doctest per round. Workspace
--locked --offline --all-targets passed in debug/release after restoring missing
submodules (the initial pass failed only because piranha/test/test_rules.cpp was
absent). A source-backed-up version of check-windows-code.sh's transformations
also typechecked the Windows-only window loop, real FFI and tests in release on
this host, restoring original files in a finally block. The gate script was
updated to recognize the new test-enabled waveOut module guard.

Full script parity passed. Audio parity matched 5,299,421 samples and all 44
unchanged baseline renders. Player parity passed nine CLI/null/paced runs; keys
PTY passed controls, ordinary/error restoration and both Ctrl-C rendering modes.
Logs are /tmp/shell-* in this review sandbox. No baseline/dependency updates,
physical-device tests, PRs or GitHub Actions were involved.

## Boundaries

Actual winmm linking/playback, Windows window shutdown and driver timing still
require Windows validation. Host typechecking and fake calls do not prove ABI or
driver behavior. Flag observation retains the existing volatile-read/acquire-fence
approach; this pass makes no new claim of formal cross-driver synchronization.
Device write pacing can still wait indefinitely for a buffer; C calls can block,
and a close deadline is not process-wide cancellation. The two-second drain
policy assumes the shell's normal 44,100 Hz rate and small queue, not arbitrary
low-rate streams. The sink trait cannot propagate close errors, and a failing
waveOutClose after successful unprepare may still leave an OS handle allocated.
Latency accounting remains bookkeeping until buffer reuse, not a live driver
position query. PPM screenshot/export behavior was not changed in this review.

## Integration re-review (2026-11-23)

A second source/contract review found a significant gap in the first fake-device
model: headers were prepared with dwBufferLength = 0, then submitted with a larger
nonzero length. The Microsoft SDK remarks for waveOutPrepareHeader require the
buffer length to be set before preparation and constrain subsequent length
changes to the prepared capacity. The fake now remembers that capacity and
rejects oversized/unprepared writes. Under that stronger fake, the first
three-sample write reproduced a zero accepted count before the fix. Headers now
prepare the full 4,096-sample allocation; each write is at most that capacity.
A new test sends a short initial block, followed by more than six buffers of
output, verifying exact sample bytes through short/full buffer reuse.

The other finding is a Rust aliasing concern established by inspection, not a
reproduced runtime crash: polling took &WaveHdr while WinMM can update that header
asynchronously. Volatile access does not make memory behind an ordinary immutable
reference mutable. Headers now use stable Box<UnsafeCell<WaveHdr>> allocations.
Prepare/write/unprepare use raw pointers from UnsafeCell, and polling uses a raw
field address, without forming an immutable reference to the driver-mutated
header. A write updates only buffer_length after completion has been observed;
it no longer manually modifies driver-owned completion flags. This removes that
reference assumption, not a proof of WinMM synchronization or a replacement for
completion polling. The WAVEHDR/WAVEFORMATEX ABI-layout tests are unchanged.

A new bounded integration test follows the window loop's order for eight frames:
physics, collect previous render, drain, end frame, dispatch next render, and
final collection/drain/close. It compares worker output through the real shell
drain helper and fake WinMM against inline collected output. Exact PCM bytes,
rendered/read/accepted counts, RNG continuation, zero reset-discarded buffers,
complete unpreparation and one close all match. Fake unprepare/close now also
track prepared-header release, rather than only record invocation counts.

After these changes, three debug and three release shell rounds pass: 47 library,
six binary, eight integration tests and one doctest per round (62 total).
Workspace debug/release tests pass. Windows-only code and tests typecheck on this
host with guarded sources temporarily enabled and restored. Full script parity,
audio parity (5,299,421 samples, all 44 baselines unchanged), player parity and
keys PTY pass. Logs are /tmp/integration-* in this sandbox. Snapshot refresh had
lost the earlier unpushed commit object; the sources from the first review were
preserved and are included with this follow-up's local recovery commit.

SDK reference inspected via GitHub's contents API:
https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/mmeapi/nf-mmeapi-waveoutprepareheader.md
and the corresponding nf-mmeapi-waveoutwrite.md. These references identify the
external contract checked; fake tests alone cannot validate actual driver behavior.
Remaining limits above still apply: real Windows playback, write-time driver
stalls, close-call blocking, deliberate memory retention on failed cleanup and
latency bookkeeping are not newly claimed solved.

## Queue-state and stalled-write follow-up (2026-11-23)

Continued inspection reproduced two previously documented limits as concrete
regressions and tightened the implementation:

- After a three-sample buffer completed, latency_samples still reported three
  until slot reuse. InFlight::depth_where now filters the accepted slot counts
  by the header's current pending/completed flags, without mutating ownership.
  Released/unaccepted slots do not invoke the device predicate. A regression
  verifies completed buffers disappear from repeated latency queries without a
  new write; a bookkeeping test covers partial completion and nonmutation.
- A full stalled queue made write poll forever. A fake-device watchdog reproduced
  the old loop after 32 polls without allowing an unbounded test. Writes now
  share a two-second polling deadline across their buffer waits. On expiration,
  the current call returns its accepted prefix, leaving occupied slots and their
  memory untouched. A deterministic zero-budget test accepts four buffers,
  refuses the tail and a second stalled attempt without resubmission, then
  resumes after completion and verifies exact PCM bytes and clean final close.

This supersedes the earlier observations that queue reporting waited for reuse
and that free-buffer polling was unbounded. Latency remains a whole-buffer upper
bound: it does not subtract already-played samples within a pending buffer.
Header observations are sequential snapshots, not a single atomic driver query.
A repeated sequence of stalled writes can still slow the window substantially.
The polling budget does not interrupt a WinMM call, provide prompt user-input
cancellation, or impose a total deadline on drain_audio across multiple writes.
The existing short-write/drop-tail policy and two-second close wait remain.

Validation after these changes: three debug and three release rounds, 50 shell
library tests + six binary + eight integration + one doctest per round (65 total);
workspace all-targets tests in debug/release; Windows-only code/test host
typechecking; full script/audio parity (5,299,421 samples, 44 unchanged baselines),
player parity and keys PTY all pass. Commands were bounded and logged under
/tmp/queue-* in this sandbox. No dependencies, baselines, hardware, Actions or PRs
were used. Snapshot refresh again removed the prior unpublished commit object;
the follow-up commit preserves all earlier shell sources alongside this review.

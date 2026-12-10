# Runtime/publication targeted code review

## Scope

Reviewed the recent execution, toggle/modifier, immediate engine publication, generation-context, diagnostic and ownership-transfer code. This is not an exhaustive repository or security audit.

## Confirmed issues and fixes

### 1. Failed execution could resume past the failure — high impact for library callers

A bounded Rust probe of `throws.mr` returned `Err("Planned error")` on the first `execute`, then `Ok(())` on the second call while appending the supposedly unreachable `never written` output. `runtime_error()` still reported failure.

Cause: error propagation leaves node/port recursion guards set. Re-entry interpreted those guards as successful in-progress evaluation, skipped the failed node, and continued with later actions.

Fixed in PR #139: separately latch execution failure, return the original error on retries without further actions, and consistently record propagated errors. Also prevent `build`/`simulator` from transferring an earlier valid publication after a later execution failure. This is an explicit safe Rust API policy; no C++ retry-parity claim is made.

Regression coverage includes planned errors, division errors, construction failures, repeated calls with unchanged output/sample counts, and a valid publication followed by a failing publication.

### 2. Typed inspection accessors accepted unrelated nodes — medium impact for library callers

`Program::function(engine_node)` returned a fabricated empty function and populated the generated-function cache, contradicting its documented `None` behavior for non-functions. `Program::fuel(engine_node)` returned `None` but set the misleading runtime error `fuel has no turbulence curve`. Out-of-range function node IDs could panic through indexed graph access.

Fix: validate node existence and the actual builtin class before reading parameters or touching caches. Invalid requests return `None` without changing runtime error state. Valid function/fuel requests remain supported. Regression tests cover unrelated nodes, invalid IDs, cache cleanliness and valid controls.

### 3. Malformed WAV arithmetic could panic or wrap — external-input robustness

A regression using a mono WAV with `block_align = u16::MAX` reproduced a debug-build multiplication overflow while deriving bits per sample. Optimized builds could wrap that `u16` calculation instead. The parser now rejects an unrepresentable sample width with a returned error. This deliberately hardens malformed input; it is not a claim of C++ malformed-file parity.

Chunk traversal also uses checked offset/padding arithmetic, including the loop-header check, to avoid `usize` overflow on 32-bit hosts; the format-size check no longer adds to a potentially large offset. Existing truncated-chunk and zero-channel semantics are unchanged. Tests cover sample-width boundaries, division before multiplication, bounded single-byte mutations and maximal declared chunk lengths. The 32-bit arithmetic paths are source-reviewed, not executed on a 32-bit host in this pass.

Validation: the regression failed with a multiplication-overflow panic before the fix; all nine WAV tests, workspace all-target tests, release example build and full script-parity suite pass after it. Changed-file formatting, diff and plan checks also pass before commit. CI must be green before merge.

## Publication review checks

- Construction happens synchronously during `set_engine`.
- Per-publication generation discards live function/fuel caches and generation indices.
- The live source context is restored on ordinary construction success/error paths and unwinding through the construction/diagnostic boundary.
- Last-successful publication selection is explicit.
- Constructed engine ownership and diagnostic headers are separate, so diagnostics survive transfer and later source writes.
- Existing ten reference-recorded publication scenarios still pass, with real engine assertions rather than only header comparisons.

These checks do not prove all possible object graphs or panic paths correct.

## Remaining risks / follow-ups (not claimed fixed)

1. **Publication cache-copy overhead (resolved in follow-up):** `for_publication` now copies source descriptions explicitly and starts generated caches/indices empty, instead of cloning caches and clearing them. An isolated optimized-build probe (200 copies, one cached 100,000-point function, otherwise empty source descriptions) measured approximately 21.9 ms before versus 20.5 microseconds after. This demonstrates the avoided work, not an end-to-end application speedup. Source-description copying still costs memory/time. Unit tests verify fresh caches/indices, retained source relationships and selection, and independent mutation of the copied descriptions. An exhaustive struct initializer forces new fields to choose their copying behavior.
2. **WAV setup failure recovery (resolved in follow-up):** simulator setup now reads and validates all needed impulse-response files before transferring the engine. Missing or malformed files can be repaired and setup retried on the same Program. Buffers are retained through setup, so files are not read again after transfer. Successful setup still consumes the publication once; arbitrary panics or allocation failures are not made recoverable. A regression test reproduces missing-file failure, repeated failure, malformed-file failure, repair, and successful retry with a real engine.
3. **Publication unwind restoration (resolved narrowly in follow-up):** construction and diagnostic snapshotting now share a private temporary-context boundary. It catches unwinding only to restore the live context, latch terminal execution failure, and resume the original panic payload. An embedder catching that panic cannot resume execution or transfer an earlier publication through build/simulator. Fault-injection tests reproduce the old context leak and verify restored source descriptions, selected engine, live function cache, stable previous diagnostic header, original payload, and blocked retries/transfers. Normal success and returned-error restoration are also tested. This is not transactional rollback of other Program state, a naturally panicking engine fixture, or a C++ panic-parity claim. Panics outside this boundary, aborting panics, allocation failure and destructor double-panics are not covered. Creating the isolated source copy still happens before the boundary swaps state; if that step panics, the live context has not been replaced.
4. **Separate C++ optimizer defects remain:** earlier probes found an unused nested-output crash and differing disabled-modifier behavior under optional optimization. Normal execution fixtures document the relevant behavior; these reference defects are not fixed here.
5. **Broader validation still useful:** full script parity covers current fixtures/assets, not every script, platform, invalid graph or input size. No new performance benchmark, fuzzing campaign, sanitizer run or exhaustive concurrency review was performed in this pass.

## Validation

For both fix sets: workspace tests, release example build, full script-parity suite, formatting, diff checks and plan checks. PR #139 passed all four CI checks before merge. The accessor fix has also passed local validation; CI results for it are recorded on the associated PR. Both fixes require green CI before merge.

### Publication-unwind follow-up validation

A fault injected into the extracted temporary-context boundary failed before the fix: the selected live engine was replaced by the mutated isolated target. After the fix, the focused tests, workspace all-target tests, release example build and full script-parity suite pass. Changed-file formatting uses locally available rustfmt 1.99; pinned formatting is verified by CI before merge. Diff and staged plan checks pass before commit. No general panic-recovery guarantee is made.

## Subsequent three-area review

See [runtime-follow-up-review.md](runtime-follow-up-review.md) for the next local
review: simulator preflight structure/delay validation, optional value/object
inspection bounds checks, stricter WAV container/frame validation, repeated debug
and release rounds, and full script/audio/player/keyboard parity. In particular,
that follow-up supersedes the earlier WAV note that zero-channel and truncated
chunk behavior were unchanged. Work is committed locally without a PR/Actions run
at the user's request; no global bug-free or arbitrary panic-recovery claim is made.

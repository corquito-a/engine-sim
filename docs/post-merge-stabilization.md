# PR 145 post-merge stabilization

2026-11-23. User reported PR 145 merged and approved the caller audit, final
script parity, and cumulative diff/documentation review. No new PR or push was
requested for this follow-up. Work remains on the assigned session branch.

## Checked API caller audit

All repository Rust calls to Synthesizer::write_input and Simulator::start_frame
were enumerated. Production simulator ingestion checks both inline and deferred
writes and records rejection. Shared runner and native window frame setup check
the frame result. Front ends check run completion before audio/CSV exports;
player cancellation restores the terminal before diagnostics or file operations.

One audit gap was found: parity examples and the script trace helper ignored
success booleans and could return misleading partial traces after rejection.
Harnesses/tests now assert success for valid fixtures. The script trace helper
explicitly rejects frame setup failure and retained audio-input rejection. Its
API remains a String-returning parity helper: invalid setup panics visibly rather
than becoming a new fallible tracing API. Tests exercise both oversized frame
setup and low-rate rejection with diagnostic-specific assertions.

Both core APIs now carry must_use diagnostics. The final debug/release workspace
builds and Windows-code host check reported no ignored-result warning for them.
This audits in-repository callers; downstream consumers must also handle the
returns. Assertions in examples/test harnesses are intentional, not a replacement
for application error propagation.

## Final script parity and regression gates

- Full run_script_parity.sh: PASS on the audited code, including its reference
  simulation/drive gates, not only syntax fixtures.
- Full workspace cargo test --locked --offline --all-targets: PASS debug/release.
- New trace failure regressions: PASS.
- Windows guarded sources/tests: release host typecheck PASS; originals restored
  after the temporary host-check transformation.
- Formatting, whitespace, AGENTS and plan checks: PASS before commit.

Logs: /tmp/stabilization-*. Earlier full audio/DSP/core evidence remains in
control-integration-review.md. Full audio matrix was not repeated for this
assertion/must_use-only follow-up; final script simulation parity covers the
changed trace writer's successful path. No baselines were refreshed.

## Cumulative review scope and residual limits

The merged PR inventory contains 56 paths. Scope review and a targeted failure-
path re-read covered publication/preflight ownership, inline/deferred audio input,
frame completion, terminal restoration before exports, complete temporary-file
publication and headless errors. No dependency/lockfile or audio-baseline changes
were present. The harmonic-curve .objects fixtures are intentional script probes,
not updated audio recordings. Inspection/recovery documents remain historical
records: earlier local IDs may not exist after sandbox refresh, and validation
claims apply to the revisions and limits they describe.

The additional issue found by this pass was the caller-audit gap above; this is
not a claim that every line or arbitrary public-state mutation is proven safe.
Existing boundaries remain: unsupported low-rate spans are rejected, not
synthesized; large representable work counts can still be impractical; blocking
OS calls are not bounded by frame guards; exports are not multi-file transactions
or a durability guarantee; real Windows/device behavior and 32-bit compilation
remain unverified. No performance claim, dependency update or baseline change
was introduced. Do not treat host typechecking as Windows runtime validation.

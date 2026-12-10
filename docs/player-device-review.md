# Player device and error-path shutdown review

Reviewed 2026-11-23, Linux, Rust 1.100.0. All runs were device-free and bounded;
physical audio playback, device timing and driver correctness remain unverified.

## Findings and fixes

- **Incorrect C ABI:** `snd_pcm_hw_params_set_rate` was declared with an
  in-out pointer for its final parameter, confusing it with the `_near` API.
  ALSA's header declares `unsigned int val, int dir`. Pass integer zero for an
  exact rate, and remove the fictitious direction-output check. Checked against
  `alsa-project/alsa-lib`'s `include/pcm.h`, retrieved via the GitHub contents API.
- **Setup did not stop at the first failure:** an eagerly evaluated array called
  all the access/format/channel setters before checking any result. Injected
  `any` failure still invoked three setters. Evaluate and check sequentially;
  free the parameter allocation and close the owned PCM handle on every error.
- **Writes after close used the freed PCM handle:** the fake observed a write
  accepting two samples after explicit close. Return zero without an FFI call.
- **Recovery could spin indefinitely:** a backend repeatedly returning underrun
  and reporting successful recovery never advanced the output suffix. A fake
  watchdog reproduced the loop after 32 stalled calls. Limit consecutive stalled
  recoveries to eight per write; positive progress resets the limit. As with
  other device write failures, return the accepted prefix as a short write.
  Positive write counts are also capped to the offered suffix defensively.

No new dependencies or changes to sample generation were introduced.

## Tests and results

The test-only ALSA boundary records calls and injects statuses; the production
sink's setup, writes, delay, close and Drop logic run unchanged. Six new tests
cover every setup failure stage, partial writes and recovered underruns with
exact suffixes, zero writes/disconnection/stalled recovery, repeated close plus
drain failure and closed operations, normal/unwinding Drop, and negative/failed
latency queries. With existing tests, all 16 player unit tests pass in three
debug and three release rounds, using:

```
cargo test --locked --offline -p engine-sim-play --features alsa --bin engine-sim-play
```

Add `--release` for release. `--bin` is intentional: integration tests also build
a non-test binary, which requires installed libasound. This sandbox has none.
`cargo check -p engine-sim-play --features alsa` passes for the production path;
that is type-check evidence, not a real-library link or hardware test.

Workspace `--locked --offline --all-targets` tests pass in debug and release.
The player parity gate passes all nine CLI/null/paced runs with identical bytes.
The keys PTY gate passes normal exit and Ctrl-C restoration and now additionally
checks a post-run WAV output error returns exit 1 with terminal settings restored.
Full script parity passes. Full audio parity passes all 5,299,421 samples and all
44 unchanged baseline renders after building the release examples. Logs are
`/tmp/device-*` in the review sandbox; no GitHub Actions were triggered.

The sandbox refresh preserved source files but lost the earlier local commit
objects/toolchain. `fd20955` restores those preserved validation/lifecycle sources
on the recovered merged baseline. They were included in the workspace and parity
runs above; no prior source work was discarded.

## Remaining boundaries

- Keyboard Ctrl-C is deliberately an immediate `process::exit(130)` after
  restoring terminal settings. It skips Rust Drop, queued audio drain and file
  export; the OS reclaims process handles. The PTY check proves terminal
  restoration, not graceful audio-device shutdown. Changing this requires a
  cooperative cancellation contract across the runner/controller, not an ALSA
  cleanup assertion.
- Normal completion and Rust unwinding invoke Drop; process abort/kill does not.
  Drop still calls blocking ALSA drain. Neither the fake nor the retry limit
  bounds time spent *inside* an ALSA C call. A hung driver requires a separate
  nonblocking/poll/cancellation design.
- The sink interface reports accepted counts, not errors. Unrecoverable writes
  are short writes and do not force the application to exit with failure. Drain
  and close status codes still cannot be surfaced through that interface. No
  fallible-sink API redesign or fabricated disconnect diagnostic was added.
- The tests validate Rust call ordering and ownership, not the real library's
  ABI mechanically. The rate-signature correction was checked against the real
  upstream declaration; actual library linking/listening remains outstanding.

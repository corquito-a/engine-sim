# Cooperative keyboard shutdown

2026-11-23; Linux, pinned Rust 1.100.0; device-free validation.

## Contract

`Controller::stop_requested()` defaults to false, preserving existing controller
implementations. `simulate` checks it before frame controls/callbacks and again
after the callback, before starting physics. A request arriving during a frame
can allow that frame to finish. The normal finalization path then collects any
pending worker result, drains queued output (including backlogs larger than the
scratch buffer), and closes the sink once before returning. The simulator is
still usable for a subsequent call. Cancellation does not reset its state.

The keyboard reader stores an atomic cancellation flag and exits its read loop
on byte 0x03. It no longer calls `process::exit`. The main thread snapshots that
flag after simulation, drops the keyboard/controller to restore terminal settings,
and returns exit code 130 through ordinary Rust scope cleanup. WAV/CSV export,
summary and timing output are skipped on interruption; pre-existing destination
files remain untouched. Normal completion now also restores terminal settings
before exporting files or printing diagnostics.

This handles the keyboard byte delivered under `--keys`, not a general Unix
signal handler. Ctrl-Z and Ctrl-\ remain disabled by the terminal mode. A late
interrupt observed after rendering but before the main-thread flag snapshot is
also treated as interruption; interrupts after the controller is dropped are
outside this run's cancellation window.

## Regression coverage and results

- Runner tests stop before any callback, from the first callback, and from the
  fourth callback with a preceding render pending, in both inline/async modes.
  They verify frame counts, exact rendered/written sample counts, one close,
  empty final queues, and successful subsequent simulation.
- Already-cancelled runs with 20,000 queued samples drain fully before close;
  refusing sinks do not cause a retry spin. Both renderer modes are covered.
- A fake ALSA test uses the real sink and runner together: cancellation collects
  the final rendered samples, then drains/closes the device exactly once;
  subsequent Drop does not close it again. No physical device is opened.
- PTY checks send Ctrl-C to both inline and worker playback, requiring exit 130,
  the cooperative-cleanup diagnostic, restored echo/icanon/isig, and unchanged
  pre-existing WAV/CSV files. Each interruption probe has a 20-second timeout.
  Normal exit and post-run output failure still restore terminal settings.

All 17 ALSA-enabled player unit tests plus six CLI lifecycle tests pass in three
debug and three release rounds. Workspace `--locked --offline --all-targets`
tests pass in both profiles. Full script parity passes. Full audio parity matches
5,299,421 samples and all 44 unchanged baselines; player parity passes nine
CLI/null/paced runs. Keys PTY checks pass. Logs are `/tmp/stop-*` in the review
sandbox. No baselines, dependencies, physics or convolution arithmetic changed.

## Limits

Cooperation is not cancellation of C calls. Blocking writes/drain and an in-flight
render must return before shutdown completes; no wall-clock bound is promised
for a hung driver. Physical ALSA playback and signal/abort/kill cleanup remain
unverified or outside the contract. Sink errors still report short writes rather
than a propagated error. Worker panics remain panics, not recoverable Results.
Terminal restoration remains a best-effort `stty` call in Drop.

On ordinary completion the pre-existing stdin reader may remain blocked until
process exit; it is not joined (joining a blocking stdin read would stall exit).
On keyboard interruption it breaks immediately after publishing cancellation.
This executable-lifetime reader is not a reusable interactive-session API.

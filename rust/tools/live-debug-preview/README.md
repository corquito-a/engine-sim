# Live Rust debug preview

This is a development browser transport to the **running native Rust simulator
and renderer**, not a recording selector or a JavaScript simulation. Each browser
request advances the live engine by three native frames, sends current controls,
and receives freshly rendered pixels and freshly synthesized mono 44.1 kHz PCM.
Python only handles HTTP, PNG compression and framing. Rust owns engine, control,
experiment, dashboard and audio state. No additional dependencies or unsafe code.

## Run (provisioned Linux/POSIX workspace)

From the repository root (if the pinned compiler is not installed yet, provision
it first with `rust/tools/bootstrap-toolchain.sh` or
`RUST_PREFIX=/tmp/rust-toolchain CARGO_HOME=/tmp/cargo-home rust/tools/bootstrap-toolchain.sh`):

```sh
source rust/tools/parity/toolchain.sh
cargo build --manifest-path rust/Cargo.toml --release --locked --offline -p engine-sim-shell --example live_debug_bridge
python3 -B rust/tools/live-debug-preview/server.py
```

The foreground server listens on `0.0.0.0:8080`, accepts the preview proxy host,
and serves all browser requests through relative URLs. Use Arena's long-running
process tool when starting it from an agent session. Stop with Ctrl-C; the Rust
child is terminated on normal server shutdown. Port 8080 must be free first.

Requirements: the pinned Rust toolchain with workspace dependencies provisioned
(`rust/tools/parity/toolchain.sh` activates `.toolchain/rust`, `/tmp/rust-toolchain`,
or an existing `PATH` toolchain), and Python 3.8+ standard library. No package
installation or external assets are needed. This transport targets POSIX
pipe/select behavior; it is not documented as a Windows server. Native Windows
application testing remains separate.

## Use

- The original 1280×800 dashboard arrangement is shown, without an extra
  browser control toolbar. Click the original ignition switch, then hold the
  original starter switch. Or use A for ignition and hold S to crank; Q/W/E/R
  set throttle (0.05/0.25/0.50/1.0). The existing keyboard legend remains visible.
- Sound requires a user gesture for browser AudioContext permission. The stream
  is live PCM, with a browser-only 0.25 listening gain. No recorded WAV is loaded.
- **Debug** is underneath ENGINE SIM at the upper left of the native dashboard. It drops over the
  existing screen without moving or resizing anything. Its `B` checkbox and
  Apply button control the real simulator.
- Select B if desired, then **Apply & restart**. This rebuilds the actual Rust
  simulator, clears history/audio state, and returns to ignition off/neutral.
  Start the engine again after applying. Checked options are pending until Apply.
  (Option C coherent angular numerics are now permanently active by default; the
  prior PI-only C toggle has been retired.)
- Native dashboard pointer controls and the permanent keyboard legend remain
  present. The desktop file picker is unavailable in this browser transport;
  this preview is fixed to the bundled EJ25.
- The preview has **one shared engine session**, not independent per-browser
  engines. Open one active tab. Simulation advances with requests; a disconnected
  or suspended browser does not leave a free-running background simulation.

FPS at the upper right measures completed frames over elapsed wall time, not
physics simulation frequency; it starts as `FPS --` and updates after a
half-second sample (the preview counts its live frame sends; the Windows app
counts completed presentation loops). The telemetry rail's `FPS` channel tracks
frame-to-frame presentation cadence as an exponential moving average after the
first presented frame (`NO DATA` initially and immediately after a restart).

## Bounded validation

From the repository root after the release build:

```sh
timeout 90s python3 -B rust/tools/live-debug-preview/test_live_preview.py
```

The tests launch their own bridges (no server or listening port):
- verify the original mouse ignition/starter coordinates at idle throttle;
- click the native Debug button, stage/apply both active profiles (`B=False` and
  `B=True`; Option C is permanently enabled), verify restart state
  (`generation`, `B`, `ignition == False`), start each real engine, release the
  starter, and verify sustained running (`>600` RPM, above the EJ25's 500-RPM
  starter target) for over two simulated seconds alongside live PNG/PCM output;
- verify that the upper-right `FPS` badge transitions from `FPS --` after a
  half-second sample and that the telemetry rail's `FPS` channel transitions from
  `NO DATA` to live values and resets cleanly across restarts.

All loops have fixed bounds; each IPC response has a 20-second timeout and
image/audio size caps.

Observed final RPM after released-starter running (Option C permanently enabled):

| Profile | RPM |
|---|---:|
| Original mouse controls (idle) | 785.2 |
| Default (`B=False`, 0.12 throttle) | 770.5 |
| Delay B (`B=True`, 0.12 throttle) | 770.5 |

An initial test incorrectly required >800 RPM, which rejected a running engine
idling below 800. The revised test checks sustained RPM above starter speed
instead of imposing an arbitrary idle calibration. No engine parameter or
production regression tolerance was changed to satisfy it.

The live HTTP endpoint was separately smoke-tested, and browser JavaScript
syntax checked with Node. No automated browser is installed here; actual browser
sound output and physical Windows playback must not be described as validated.

## Limits

This adds development preview code, not a substitute production web frontend.
Network/rendering stalls can cause audio gaps; audible transition quality and
performance are not certified. Local access is intended for a trusted preview;
there is no production authentication, multi-user isolation or engine upload.
The native Windows application is still the deployment target.

# Live Rust debug preview

This is a development browser transport to the **running native Rust simulator
and renderer**, not a recording selector or a JavaScript simulation. Each browser
request advances the live engine by three native frames, sends current controls,
and receives freshly rendered pixels and freshly synthesized mono 44.1 kHz PCM.
Python only handles HTTP, PNG compression and framing. Rust owns engine, control,
experiment, dashboard and audio state. No additional dependencies or unsafe code.

## Run (provisioned Linux/POSIX workspace)

From the repository root:

```sh
source .toolchain/env.sh
cd rust
cargo build --release --locked --offline -p engine-sim-shell --example live_debug_bridge
cd ..
python3 -B rust/tools/live-debug-preview/server.py
```

The foreground server listens on `0.0.0.0:8080`, accepts the preview proxy host,
and serves all browser requests through relative URLs. Use Arena's long-running
process tool when starting it from an agent session. Stop with Ctrl-C; the Rust
child is terminated on normal server shutdown. Port 8080 must be free first.

Requirements: the pinned Rust toolchain with workspace dependencies provisioned,
and Python 3.8+ standard library. No package installation or external assets are
needed. This transport targets POSIX pipe/select behavior; it is not documented
as a Windows server. Native Windows application testing remains separate.

## Use

- The original 1280×800 dashboard arrangement is shown, without an extra
  browser control toolbar. Click the original ignition switch, then hold the
  original starter switch. Or use A for ignition and hold S to crank; R/W change
  throttle. The existing keyboard legend remains visible.
- Sound requires a user gesture for browser AudioContext permission. The stream
  is live PCM, with a browser-only 0.25 listening gain. No recorded WAV is loaded.
- **Debug** is underneath ENGINE SIM at the upper left of the native dashboard. It drops over the
  existing screen without moving or resizing anything. Its checkboxes and
  Apply button control the real simulator.
- Select B and/or C, then **Apply & restart**. This rebuilds the actual Rust
  simulator, clears history/audio state, and returns to ignition off/neutral.
  Start the engine again after applying. Checked options are pending until Apply.
- Native dashboard pointer controls and the permanent keyboard legend remain
  present. The desktop file picker is unavailable in this browser transport;
  this preview is fixed to the bundled EJ25.
- The preview has **one shared engine session**, not independent per-browser
  engines. Open one active tab. Simulation advances with requests; a disconnected
  or suspended browser does not leave a free-running background simulation.

FPS at the upper right measures completed frames over elapsed wall time, not
physics simulation frequency. It updates after a half-second sample. The preview
counts its live frame sends; the Windows app counts completed presentation loops.

## Bounded validation

From the repository root after the release build:

```sh
timeout 90s python3 -B rust/tools/live-debug-preview/test_live_preview.py
```

The tests launch their own bridges (no server or listening port), verify the
original mouse ignition/starter coordinates at idle throttle, click the native
Debug button, stages/applies all four combinations, starts each real engine,
releases the starter and verifies sustained running for over two simulated
seconds. The threshold is >600 RPM, above the EJ25's 500-RPM starter target;
it is an idle/start validation, not a power measurement. It also validates live
PNG/PCM output and applied-profile/restart state. All loops have fixed bounds;
each IPC response has a 20-second timeout and image/audio size caps.

Observed final RPM after released-starter running:

| Profile | RPM |
|---|---:|
| Legacy | 750.5 |
| B | 750.5 |
| C | 770.4 |
| B+C | 770.4 |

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

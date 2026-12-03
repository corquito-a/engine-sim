# A front end that is not `winit` + `egui`

`docs/next-steps.md` §2 prices the shell. Its option 2.1 is `winit` + `wgpu`/`glow`
+ `egui` + `cpal`, and its rejection of 2.5 (wasm) rests on one number: the port
already runs at 1.0–1.3 × real time natively, and wasm typically costs another
2–5 ×, so the application would drop below real time — the one hard constraint it
has. Its rejection of 2.4's `cpal` rests on another: the tree cannot fetch crates,
so `engine-sim-play` declares ALSA's `extern "C"` by hand.

This document is the investigation of what else is possible, with the two premises
re-measured. It does not change the decision in
[`implementation-plan.md`](implementation-plan.md) Phase 5 — that a front end
which is *not* a port of the original's UI might be acceptable — it makes that
decision cost something specific.

## 1. The two premises, re-measured

### 1.1 "The tree cannot fetch crates" is half right

crates.io is unreachable from this environment. **GitHub is not**, and every crate
worth wanting lives there as a tag. Measured 2026-11-23:

| tarball | `codeload.github.com/...` | bytes |
|---|---|---|
| `emilk/egui` 0.29.1 (contains `egui`, `epaint`, `emath`, `ecolor`) | HTTP 200 | 10 906 608 |
| `rust-windowing/softbuffer` v0.4.6 | HTTP 200 | 172 174 |
| `rust-windowing/winit` v0.30.9 | HTTP 200 | 606 121 |

So the constraint is not access but **vendoring a dependency tree**: `winit`
0.30.9's `Cargo.toml` names 53 dependencies across all platforms (many optional
and platform-gated; the Linux set is around twenty), and every one of them would
have to be fetched, pinned and committed. That is a chore of days, not an
impossibility — and it is the difference between option 2.1 being "cannot" and
being "expensive", which is a distinction this project cares about.

### 1.2 This environment cannot build a native window at all

Not because of crates: because there is no window system. `ldconfig -p` finds no
`libX11`, no `libxcb`, no `libSDL2`, no `libGL` in this sandbox, and `pkg-config`
is not even installed. Every native-window option below is therefore
**unverifiable here** — it could compile, but nothing in this repository could
run it, gate it or photograph it. The browser option is the only one that needs
nothing from the system.

## 2. What the port already has

* the physics, bit-exact against the original, gated 14 ways;
* the audio chain — synthesis, convolution, the DSP blocks — gated at 130 runs;
* `engine-sim-play`: a real-time terminal player, hand-written ALSA, null sink in
  CI, `--wav`-identical block stream;
* `engine-sim-app`: the shell's *decidable* half — `settings` (eleven colours,
  five unit strings) and the 39-read key table with the state machine that turns a
  frame of key state into actions.

What does not exist anywhere in the tree is a renderer. The original's is
Direct3D through `ui_*` (842 lines) over `engine_sim_application.cpp` (1 136), and
the assessment's §9 prices the Windows/D3D glue at ~35 k LOC that has to be
rewritten rather than translated. Every option below is a way to get pixels
without porting that.

## 3. Options

### 3.1 Browser as the window, native as the engine

The engine keeps running as the same native process, at the same 1.0–1.3 × real
time. A browser tab is the window, the input device and the audio device:
`std::net::TcpListener` serves a page and a binary frame stream, JavaScript draws
it on a `<canvas>`, key events come back on the same socket, and WebAudio plays
PCM that the port already knows how to produce.

- **Measured** — the socket is not the constraint. A std-only, single-threaded
  server/client pair streamed 240 frames of 640 × 360 RGBA (0.88 MB each) over
  loopback in **0.027 s**: **8 892 fps, 8 194 MB/s**. Whatever limits this option,
  it is the browser's draw path, not `write_all`.
- **Pro** — zero new dependencies (no crate, no system library, no `extern "C"`);
  identical on Linux, Windows and macOS because the platform is the browser; the
  drawing code is ~1 k lines of canvas JavaScript, which is the cheapest way to
  reproduce gauges and plots that exists; it reuses `engine-sim-app`'s input table
  and settings verbatim; and it retires the one acceptance criterion that is still
  **not verified** (ALSA playback) by making audio somebody else's device driver.
- **Con** — not the original's UI either, and not a native window: a user runs two
  things (or a launcher does). A browser tab is not what "same sound, same
  application" meant.
- **Risk** — the unmeasurable part moves rather than disappears: canvas at 60 fps
  with twenty gauges is fine on a desktop and unknown on a laptop, and no browser
  exists in this sandbox to check. JS is also a second language in the tree for
  the first time.
- **Outcome** — the largest product-per-line ratio available, and the only option
  whose platform code is *zero*.

### 3.2 Native window, vendored crates (option 2.1, corrected)

`egui` + `epaint` + `emath` + `ecolor` come from one GitHub tarball, `winit` from
another, `softbuffer` (or `glow`) from a third — and then whatever `winit` pulls
per platform.

- **Pro** — a real window, a real input device, an immediate-mode UI that is close
  to what the original's `ui_*` does; still the only option that ends with
  "download the app, run the app".
- **Con** — a vendored tree of twenty-odd crates, each pinned by tag and committed
  (10.9 MB for the egui tarball alone before `vendor/` prunes it), plus 2–3 k lines
  of UI on top; and §2.1's risk stands untouched: no display here, so the first
  component in the port that ships on "it compiles".
- **Risk** — the vendored tree becomes a second thing to keep current, and
  `--offline` builds make every transitive update a manual job.
- **Outcome** — the product-shaped answer, at the price of the project's
  dependency-free property and its verification standard.

### 3.3 Hand-written window FFI

The same technique as the ALSA binding: declare `XCreateWindow`, `XPutImage`,
`XNextEvent` by hand; or Win32's `CreateWindowExW` + `StretchDIBits`; or Quartz's
`CGContext`. A software framebuffer, blitted.

- **Pro** — no crate, no vendored tree, ~400–1 500 lines per platform, and the
  shape of it already exists in `engine-sim-play/alsa.rs`. On Windows and macOS
  the system libraries are always present, so no packaging either.
- **Con** — three device layers, three chances to be untestable; X11 is the only
  one that could even be *built* on a CI runner, and this sandbox has no X11 at
  all, so none of them can be built here today.
- **Risk** — the same risk as 3.2's drawing, plus `unsafe` FFI per platform, for
  less capability (no text shaping, no GPU, no DPI handling).
- **Outcome** — the ALSA trade-off, repeated three times.

### 3.4 Upgrade the terminal player

`engine-sim-play` already draws a control surface in text. Gauges as fixed-width
bars, plots as Braille cells, the settings file editable in place.

- **Pro** — ~300 lines, no new dependency, no new platform code, works over SSH,
  works on Windows terminals, and every number on screen is a number a gate
  already pins.
- **Con** — not a UI anyone would demo; 80 × 24 is the resolution.
- **Risk** — almost none; this is the option that cannot fail.
- **Outcome** — a real control surface, honestly small.

### 3.5 Keep the C++ shell and link the Rust core (§2.6)

Already priced in `next-steps.md` §2.6; listed here only so "other options" is
complete. It is the only option that keeps the original UI *positioned* to be the
original's, and it inherits the original's Windows-only constraint.

## 4. What every option still owes

A renderer is unverifiable, but the *content* of one is not. Which gauge reads
which value, which plot shows which window, which colour is which of the eleven in
`application_settings.h` — all of that is decidable, and `engine-sim-app` already
holds two pieces of it. Any of 3.1–3.3 would be a thin loop over a layout table
plus values the gates already pin, which is the smallest possible amount of
unverified code in the port: **pixels out, numbers already compared in.**

## 5. Recommendation and the decision that is not mine

**3.1, then 3.4.** 3.1 is the only option with no dependency, no platform code and
no unverifiable build; it reuses the two decidable pieces of the shell that exist;
and it is the only one that would let a reviewer *hear* the port without owning a
Linux box with ALSA. 3.4 stays as the thing CI can run. 3.2 remains the real
answer to "a user should be able to download this", and 3.3 is what 3.2 degrades
to if the vendored tree is refused.

The open decision in `implementation-plan.md` Phase 5 — whether a front end that
is not a port of the original's UI is acceptable — is the user's, and §3 prices it:
3.1 and 3.4 do not port the UI, they replace it; 3.2 and 3.3 port its *content*
into a new shell; 3.5 alone keeps the original.

**Decided (2026-11-23):** the software must run on **Windows x64** as a program
with **its own window**; a web interface is acceptable as a proof of concept but
not as the deliverable. That makes 3.1 a stepping stone rather than the answer,
rules out 3.5 (Windows-only C++ shell, 35 k LOC), and picks the shape of **3.3**
over 3.2: a hand-declared Win32 window (`user32` + `gdi32`, a DIB blitted onto the
framebuffer) and `winmm` for audio, so the dependency count stays at zero and the
only platform code is a file of `extern "system"` declarations that Windows CI
compiles. `engine-sim-shell` is that crate; its renderer is platform-free, which is
what keeps the drawing testable here where there is no window at all.

## 6. Next experiments, each a day or less

1. **A frame protocol, 200 lines.** `engine-sim-play --serve` writes `[u32 len][u8 kind][payload]`
   frames; a page draws them on a canvas; measure fps with the real engine running,
   in a real browser, on the reporting machine (the sandbox has none).
2. **WebAudio path.** The sink trait already has a null and an ALSA
   implementation; a `--socket-device` that ships PCM to the page is the third, and
   it makes the unverified acceptance criterion go away.
3. **Vendoring spike.** Resolve `winit` 0.30.9's Linux dependency set from GitHub
   tags into `vendor/`, build `--offline`, and count what it took. That number
   decides 3.2 against 3.3.

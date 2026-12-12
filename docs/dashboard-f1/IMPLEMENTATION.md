# Native implementation status

The approved visual reference remains `index.html`. The native port is in
`rust/crates/engine-sim-shell/src/ivory.rs`, with platform-independent interaction
state in `telemetry.rs`. It is a work in progress, not a feature-complete match.
The browser preview on port 8774 is still the design reference, not the native executable.

## Implemented

- Ivory/slate panels, separate instruments and engine schematic, permanent keyboard banner.
- Analog RPM, torque and power with numbered graduations and real `Readout` values.
- Loaded bank directions/origins, bore/deck dimensions, cylinder counts, and
  actual head-to-intake/exhaust system associations feed a procedural schematic.
  Piston origins, wrist pins and rod big ends update from live solver bodies;
  reading/drawing never advances physics. Exploded axial spacing, shell lengths
  and pipe routes are diagrammatic, not a dimensional CAD model.
- The schematic is clipped to its card; extreme finite solver coordinates cannot
  create unbounded line-drawing work or bleed into other panels.
- Loaded script basename in the header, with an eight-entry deduplicated recent-engine selector.
  Recent selection uses the same transactional loader; history is session-local.
- Bundled antialiased console typography with measured, width-elided labels.
  The native binary does not require installed fonts; the atlas covers ASCII
  and uses visible question marks for unsupported glyphs. Unicode paths still
  load through the native picker. Font licence accompanies Windows downloads.
- Mouse ignition/dyno toggles and hold-to-crank starter through the existing controller path.
- Unicode native file picker and transactional engine preparation/reload: cancellation
  or parse/build failure retains the existing simulator. Success resets controls
  and histories, updates geometry/name, and reopens audio safely. New engines
  start with ignition off, starter released, neutral selected and dyno off.
- Modal input suppression until held keys/buttons are released. Load errors are
  reported in a native error dialog and the console.
- Focus loss releases the mouse-held starter, as it releases keyboard S.
- Dyno cover animates open/closed and stays raised while engaged; animation can
  reverse smoothly. Hold/sweep and target RPM remain visible.
- Independently wheel-scrolling telemetry, clipped to its panel, with draggable
  scrollbar. Grip-based drag reorder complements UP/DN buttons.
- Telemetry collapse/expand reflows the main area without stretching circular dials.
- Exact-slot swaps, UP/DN reordering, three VIEW modes (value+trace, value-only,
  trace-only), and SIZE row-height toggles.
- Channel settings panel: three presentation modes, adjustable height, automatic
  or manual ranges, and 2-second / 10-second / all-retained-history windows.
  Main settings are accessible without swapping it back to telemetry.
- Channel settings follow the channel through swaps/reordering.
- Up to two same-domain overlays. Dyno RPM and time history cannot be mixed.
  Overlay time windows are governed by the main plot, not independently cropped.
- Signed torque/power axes preserve negative constraint outputs instead of
  flattening them at zero. Independent ranges/units are retained for overlays.
- Real timestamped histories for RPM, torque, power, throttle and exhaust flow.
- Up to four independent dyno runs, bounded to 4,096 measured RPM/torque/power
  points each in the native runner. Engagement, hold/sweep changes and clock
  rewind create run boundaries. Manual NEW RUN, PREV/NEXT and CLEAR controls
  are available on the dyno main plot and in its settings. Hold samples draw as
  measured points rather than an interpolated sweep.
- Browsing a stored run does not redirect active capture. Graph points, ranges
  and numeric readout come from the selected run, not newer time-history values.
  Empty/armed/stored/live states and discarded old-point counts are explicit.
  Clearing captures leaves time history and engine controls unchanged.
- Native time history retains approximately 30 seconds at the configured FPS
  (bounded to 18,000 samples), independently of dyno-run storage.
- Windows and headless runners both provide loaded geometry to the dashboard.

## Native controls

The native logical canvas is 1280x800. Click the three header switches to control
ignition/starter/dyno. Wheel over telemetry to scroll; row buttons reorder,
configure, overlay and swap. Drag a row grip or scrollbar thumb, and use the
upper-right arrow to collapse/expand telemetry. The Load Engine button opens
the native file picker. Click the filename selector for recent engines. Click
a telemetry channel title or the main SETTINGS button for readout settings.
Overlay selections are shaded. Incompatible overlay
requests do not modify state. Keyboard bindings remain available independently.

## Outstanding before acceptance

- Further visual review on physical displays, especially compact-size legibility
  and more complex engine configurations. Schematic remains deliberately exploded,
  not a dimensional CAD model.
- Additional simulator-backed native channels beyond the newly added Gear channel.
- Further display/DPI and physical Windows verification. Render-only performance
  has been measured separately; it is not whole-application performance.

Frames below 960x540 retain the compact legacy renderer; larger frames use the F1
native pass. The renderer uses a 1280x800 logical console and uniformly scales/letterboxes
into other framebuffer sizes, using the same transform for pointer input.
1280x800 or larger is recommended for text legibility. Exact-size copies and
clipped panel blits avoid per-pixel conversion work where scaling is unnecessary.

## Validation

- Locked/offline all-target run: 602 tests passed across 65 reported suites;
  separate workspace doc-test run: two passed across seven reported suites.
- Shell subset: 140 tests passed, including channel state/input tests, pointer
  scaling/edge consumption/focus release, independent bounded history domains,
  loaded-engine geometry and rendering without advancing the simulation.
- Added common-dialog Unicode/cancellation/error/ABI tests; modal input tests;
  loader parse/build failure and safe-start tests; cover animation reversal;
  drag/collapse tests, including unchanged circular dial geometry and keyboard banner.
- Windows-only code plus tests typechecked using the existing host-check
  transformation with byte-for-byte backup/restoration of uncommitted sources.
- A bounded three-frame headless run with `assets/main.mr` rendered successfully
  at 1280x800; output inspected locally. This is not a physical Windows test.

## Font asset maintenance

`rust/tools/generate-console-font.py /path/to/DejaVuSans.ttf` regenerates the
four-size alpha atlas and metric tables using Pillow (development only). The
source font SHA-256 is recorded in the generated table. Regeneration should get
a visual review because Pillow/FreeType versions can change rasterization. The
font notice is in `rust/crates/engine-sim-shell/assets/CONSOLE-FONT-LICENSE.txt`;
the release workflow copies it into the Windows ZIP.

## Latest native pass

Bounded headless renders succeeded for the loaded Subaru EJ25, Ferrari F136 V8
and Radial 9 scripts; their procedural schematics were inspected. Added tests
for loaded geometry/port mappings, live solver endpoints without mutation, extreme
pose clipping, isolated dyno-run storage/selection/scales/readouts, UI run controls,
clipped bulk copies and shared aspect-preserving rendering/input transforms.

The release-only benchmark and limits/results are documented in `PERFORMANCE.md`.
No physical Windows execution or new Windows release is implied by these gates.

## Display and interaction regression pass

Native rendering is now checked pixel-for-pixel against the logical console at
960x540, 1280x720, 1024x900 and 1600x1000, including slate margins and transformed
ignition hit targets. A separate regression protects the relocated schematic
and lower panel border in collapsed mode. Compact signed gauges use fewer scale
labels and put the numeric value below the arc endpoints to avoid collisions.
The dyno hold/sweep status uses ivory text against the slate header.

The Windows wheel handler converts wheel-message screen coordinates into client
coordinates (rather than trusting the previous mouse-move position). Fractional
wheel deltas accumulate across frames; focus loss and modal input resets discard
unfinished deltas. Tests cover these behaviours and failed coordinate conversion.
Large accumulated scroll input saturates rather than overflowing.

`dashboard_review` is a bounded offline native-render example. It loads a real
engine, cranks it with ignition off for 60 frames, and writes seven PPM scenes:
normal, wide, large, collapsed, overlays, dyno settings, and scrolled telemetry.
Values and geometry come from that simulation, not the browser sample model.
These are cranking/hold observations, **not combustion or useful power tests**.

```sh
cargo run --manifest-path rust/Cargo.toml --release -p engine-sim-shell \
  --example dashboard_review
# Optional engine script and output directory (paths relative to your cwd):
cargo run --manifest-path rust/Cargo.toml --release -p engine-sim-shell \
  --example dashboard_review -- assets/main.mr build/dashboard-native/review
```

Generated captures stay under ignored `build/` by default. They are review aids,
not checked-in golden images or evidence of physical Windows verification.

## Mechanical drawing polish

Gauge rims/hubs, needles and tick strokes, plus schematic joints, rods and angled
cylinder outlines now use coverage antialiasing. Panel borders, grids and existing
legacy renderer primitives remain crisp/pixel-exact. New drawing primitives clip
iteration bounds before walking pixels, including extreme offscreen coordinates,
and tests protect reversal symmetry, solid interiors and exact axis strokes.

Instrument tick/readout formatting uses compact scientific notation for large
values, fits the value to the available dial width, and shows `--` for nonfinite
values rather than printing NaN/infinity or substituting a fabricated zero.
Tests protect extreme-value readout boundaries. No telemetry channels or fabricated
measurements were added in this pass.

The bounded native review was rerun for EJ25, Ferrari F136 V8 and Radial 9, including
all seven scenes per engine. Visual inspection confirmed smoother mechanical
edges without changing the approved F1 arrangement. Physical Windows validation
remains outstanding; see `PERFORMANCE.md` for the measured render-only cost.

## First integrity/plot/telemetry work package

Added the Gear channel from the existing transmission readout (neutral and
forward ratios), with discrete steps, ordinary channel settings and promotion.
Fixed dyno invalid-sample interruptions, preserved sweep acquisition order, and
added explicit missing-value breaks to time traces. The deterministic capture
soak exercises over 240,000 inputs while checking exact retained tails, bounds,
browsing isolation and clearing during capture. Source decisions, semantics and
validation limits are recorded in `TELEMETRY-AUDIT.md`. Rendering optimization and
broad engine compatibility remain the next separate work packages.

## Cumulative source audit

`CODE-AUDIT.md` records reviewed boundaries, concrete findings/fixes, regression
evidence and runtime limitations. This corrective pass fixes overlay repainting,
button hit regions and destructive restoration in the Windows host-check helper.

# F1 PR code audit and fixes

Scope: cumulative branch changes through `0107e44`, plus this corrective pass.
Reviewed native channel/capture state, rendering and hit testing, simulator load /
reload integration, Win32 input and common-dialog ABI/lifetimes, font generation
and licensing, headless/review/benchmark examples, release packaging, browser
reference/model, and validation helper changes. This is source review plus local
regression testing, not certification of Win32 runtime behaviour.

## Findings fixed

### Overlay drawing repainted previous traces and axis labels

Every `channel_plot` call repainted horizontal grid lines and axis labels. Overlay
calls therefore erased pixels from already drawn curves at grid intersections,
and placed different channel ranges in the same label location.

Decoration is now drawn only by the main plot. Overlay calls draw data only;
their normalized ranges have separate bounded, colour-matched legend slots.
A regression checks that a second trace does not erase a prior trace on a grid
row or change pixels outside the plot area. Long legend text cannot spill into
the independently scrolling telemetry card.

### Telemetry button hit regions did not match painted rectangles

Row actions used an offset of ten pixels from a coordinate system whose actual
origin is 958, and broad adjacent ranges also activated actions in visible gaps.
The oversized scrollbar hit region intercepted the right edge of SWAP.

Row actions now use the painted local origin and exact button spans, including
inert gaps. The scrollbar uses its own painted span. SETTINGS uses its painted
width. Tests exercise button gaps and an edge of the real SWAP button.

### Settings dialog gaps activated neighbouring actions

The gaps between PREV/NEXT/NEW and range controls were treated as part of their
neighbours. CLEAR/DONE hit regions also extended below their painted rectangles.

Gaps are inert and bottom bounds match the 32-pixel controls. Regression tests
cover gaps, the CLEAR bottom edge, and the full-width mode control (which must
remain clickable through the same horizontal positions).

### Windows host-check helper could discard edits

The original helper restored transformed source files with `git checkout` and
refused tracked source changes. That restoration mechanism was unsafe to use
for iterative uncommitted native work and did not protect untracked files.

The helper now snapshots all source files into a unique temporary directory and
restores those bytes on success, failure, SIGINT or SIGTERM without invoking git.
Failed restoration retains the backup and reports its path. Concurrent editing
while a check runs remains unsupported and is documented in the script.

Validation compared SHA-256 hashes of every shell source before and after both
a successful real Windows-path check and an injected cargo failure (exit 42).
Both restored the dirty sources exactly and preserved the command's failure code.

## Other reviewed boundaries

- Candidate engine preparation completes before replacing the current simulator;
  failure retains current engine state except deliberate starter release. Successful
  reload resets history/time and rebuilds the schematic. Input is blocked until
  held controls are released after modal operations.
- Common-dialog strings/buffers live through the FFI call, returned UTF-16 is
  validated, cancellation differs from error, and NOCHANGEDIR is set.
- Captures retain bounded per-run storage and selection independent of the active
  run; the prior interruption/soak fixes have dedicated tests.
- Native readouts use existing solver or explicit driver state; Gear is mapped
  from core ratio indices, not assumed to use road-car reverse conventions.
- New antialiased line/disc traversal is clipped before iterating. Legacy
  primitives are unchanged. Font alpha indexing and asset/license packaging are
  covered by existing tests and source inspection.
- Browser reference remains illustrative and separate from native engine loading;
  browser model tests are not evidence that the simulator controls ran on Windows.

## Validation and remaining limits

- Locked/offline all-target run: 602 tests passed; separate doc tests: two passed.
- Final shell library regression run: 111 tests passed.
- Changed-file formatting, plan, AGENTS.md, browser model tests and native capture
  browser smoke checks passed. Windows host typecheck includes tests/examples.
- Native EJ25 review captures regenerated, including overlays and settings.

Still outstanding: physical Windows/DPI/audio/input tests, complete-app timing,
more extensive display/usability review, and the separately requested rendering
performance and broad engine-compatibility work packages. No claim is made that
source review proves absence of all bugs or substitutes for those runtime checks.

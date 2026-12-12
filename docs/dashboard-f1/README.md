# F1 — approved Ivory & Slate design

This is the selected design reference. Superseded dashboard concepts and previews have been removed.

Serve from the repository root:

```sh
python3 -m http.server 8774 --bind 0.0.0.0 --directory docs/dashboard-f1
node --test docs/dashboard-f1/model.test.mjs
```

Open port 8774. This is a standalone desktop layout/interaction review, not the native simulator. Intended minimum viewport: 1060 × 800.

## Confirmed arrangement

- Header: identity left; ignition, hold-to-crank starter and guarded dyno in the centre; engine selector/load at far right.
- Separate instrument and procedural engine cards side by side.
- Large primary plot below both cards.
- Independently scrolling telemetry at right; permanent full-width keyboard reference below.

## Interactions

Swap a telemetry graph with the main graph: the previous main occupies the exact originating slot. Drag a grip or use arrow buttons to reorder channels. The settings button adjusts a channel's presentation and height; settings follow the channel. Up to two compatible time-domain channels can overlay the main time-domain graph. RPM-domain dyno curves cannot overlay time-history graphs. Legend ranges identify normalized overlay scales.

The dyno is one accessible toggle: one click changes its state and animates the cover and lever together. The cover stays raised while engaged and closes when switched off. Reduced-motion preferences suppress the animation. Ignition, starter and dyno are sample UI states only. The keyboard banner describes native bindings, not implemented browser shortcuts.

## Deliberate integration boundary

All numeric values and curves are illustrative. The engine diagram is SVG generated from explicit sample bank count, cylinder count and angle configurations, not an image. These samples are not parsed from native engine files. Load engine only selects/displays a filename; it does not read, execute or load `.mr` content. This boundary describes this browser reference only. The native Rust application now implements loaded configuration, live telemetry and simulator controls; see [IMPLEMENTATION.md](IMPLEMENTATION.md) for its current status and remaining validation. Unavailable channels are explicitly marked, not invented.

## Validation

Six Node model tests cover exact swaps, reordering, domain-safe overlays, readout configuration identity, sample geometry metadata and keyboard-reference consistency. Browser smoke testing verified interactions, schematic cylinder counts, guarded switch, dialogs, reset, and layout bounds at 1600×1000, 1280×800 and 1100×800 with no page errors.

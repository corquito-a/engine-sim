# Native telemetry source audit

Scope: first integrity/plot/channel pass, based on the F1 implementation at
`1fdaf85`. This audits existing native data sources; it does not add estimates or
change core solver state. Performance and broad engine compatibility are separate
subsequent work packages.

## Added: Gear

- Source: `Readout::from_simulator`, reading `Simulator::transmission` under its
  mutex and copying `Transmission::gear`. No extra solver access or stepping.
- Core semantics: negative index is neutral; zero is first forward ratio.
  There is no reverse-gear claim. Corrected the misleading Readout field comment.
- Presentation: `N`, `1`, `2`, ...; graph values are 0 for neutral and 1-based
  forward gear numbers. Traces are steps, never interpolated fractional gears.
- Uses ordinary time history; supports exact-slot promotion, reorder, settings,
  numeric/trace modes, and the same maximum two time-domain overlays. It is
  appended after existing channels, preserving their initial positions.

## Audited, not added

| Candidate | Existing source | Decision |
|---|---|---|
| Clutch pressure | `Transmission::clutch_pressure` | A dimensionless input scaling clutch torque limits, not measured hydraulic pressure or slip. Defer until a clearly labelled control-state presentation is agreed. |
| Vehicle speed | `Vehicle::get_speed(&bodies)` | Actual solver-backed speed; requires readout/unit and sign-convention tests. Defer to avoid expanding this integrity pass. |
| Dyno commanded RPM | `Driven::dyno_rpm` | Existing command-state readout, already labelled hold/sweep RPM in the header. Do not relabel as measured RPM. |
| Ignition/starter/dyno switches | Readout/Driven switch state | Already represented by header controls. Not extra measured engine channels. |
| Oil pressure, coolant temperature, AFR | No validated Readout contract in this pass | Do not fabricate or infer these from RPM/throttle. |

## Integrity changes

Invalid engaged dyno measurements now mark an interruption. The next valid
measurement starts a separate run, including the case where the invalid sample
was the first frame after re-engagement. Invalid samples alone allocate no runs;
a manually armed run remains armed until a valid sample arrives. This prevents
plots from silently bridging missing measurements.

Sweep curves retain acquisition order rather than sorting by RPM, which could
invent connections when a sweep revisits a speed. Hold runs remain scatter plots.
Time traces break at nonfinite timestamps/values and clock reversals; isolated
valid samples remain visible. Signed torque/power and existing independent range
legends remain unchanged. Automatic ranges retain their existing rounded buckets;
this pass does not claim hysteresis or range-lock behaviour.

## Bounded validation

A deterministic, no-sleep, no-physics soak feeds twelve 20,000-sample runs plus
browsing probes. It checks exact retained tails and discarded counts, four-run /
4,096-point bounds, immutable stored runs during active capture, eviction,
clearing while engaged, and monotonic run IDs after clear. At nominal 60 Hz this
is over an hour of capture inputs, **not an hour of engine simulation**.

Additional tests cover invalid re-engagement/mode samples, manual arming across
invalid input, extreme navigation requests, missing-value plot gaps, discrete
gear steps, and gear formatting/domain-safe promotion.

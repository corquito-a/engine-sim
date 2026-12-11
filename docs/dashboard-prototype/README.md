# Compact dashboard design prototype

Stage-one visual/interaction study, not a replacement for the Windows shell.
There is no simulator connection, engine-script execution, network telemetry,
or upload of selected files. All numeric values and the plotted response are
illustrative, including values shown under a selected engine name.

## Run

From the repository root:

```sh
python3 -m http.server 8765 --bind 0.0.0.0 --directory docs/dashboard-prototype
```

Open the server in a browser. No npm install or build step is required.
Serve over HTTP: ES modules are not reliably available via file://.

## Included for design review

- Compact RPM/redline, gear, throttle and clutch instruments; torque/power card.
- Persistent keyboard legend for implemented shell engine/drivetrain/dyno/speed
  bindings. Workspace scrolls independently of the legend.
- A Telemetry button opens a sideways panel on desktop; it stacks on narrow
  screens. Includes gas exchange, driveline/dyno and simulation-health groups.
- Load engine dialog previews library selection and a local .mr picker. Only the
  filename is used; files are not read, parsed, executed, or uploaded.
- Illustrative ignition and dyno toggle states, and a hold-to-crank button that
  releases on pointer-up/cancel, focus loss and keyboard release.
- Fixed sample history with labeled RPM and throttle scales.
- Unavailable oil pressure, coolant temperature, AFR and EGT are explicitly
  identified rather than filled with inferred live values.

This is not a browser port of the simulator or an assertion that a new sensor
has been implemented. Keyboard hints document native shell bindings; browser
keyboard control of the simulator is not implemented. Controls not implemented
by the native shell (camera/render layers/fullscreen etc.) are not advertised as
active bindings here. Native Load engine must eventually preserve the current
engine on failed load; this preview makes no engine-state transactions.

## Validation

```sh
node --test docs/dashboard-prototype/model.test.mjs
node --check docs/dashboard-prototype/app.mjs
```

Four model tests cover filename labels, dyno state, chart scaling and supported
binding groups. A headless Chromium/Playwright smoke run exercised panel expansion/
collapse, engine selection, ignition/dyno states and footer visibility/no horizontal
page overflow at 1440x900, 1024x768 and 390x844. No page errors were observed.
Desktop compact/expanded screenshots were inspected and a chart flex-width issue
was corrected. Temporary browser tooling/screenshots were kept outside tracked
source (npm dependencies under /tmp, screenshots under ignored build/).

No Rust runtime, dependencies, baselines or Windows behavior changed. Rust/audio
parity gates were not rerun for this isolated design study. Native integration,
real metric acquisition, click hit-testing/file picker/engine switching, a larger
readable font and Windows sizing/expansion remain the next stage after design
review. Actual native keyboard, audio or focus behavior cannot be validated by
this HTML prototype.

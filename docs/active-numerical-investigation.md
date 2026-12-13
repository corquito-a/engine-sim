# Active numerical investigation — delay, AFR and flow calibration

Follow-up implementation and expanded review: [Debug audio A/B testing](debug-audio-testing.md).
The findings below record the pre-toggle investigation.

This continues the constants audit after the Rust-only SI-prefix fix. These are
measured diagnostics of current behavior, **not** authorization or implementation
of audio/physics changes. No production code changed in this investigation.

## 1. Exhaust delay: confirmed sample-rate dependence

A bounded impulse was injected into the actual first exhaust delay filter of the
TRX fixture. The fixture's header-plus-exhaust length is 0.616726637934 m. At the
existing 343 m/s constant its nominal propagation delay is 1.798036845 ms.

| Simulation rate | Impulse delay (samples) | Delay in simulated time |
|---:|---:|---:|
| 5 kHz | 18 | 3.600 ms |
| 10 kHz | 18 | 1.800 ms |
| 20 kHz | 18 | 0.900 ms |
| 40 kHz | 18 | 0.450 ms |

The small 10 kHz discrepancy is ordinary sample quantization. The factors at other
rates are not rounding error: `simulator.rs` initializes filters with a hardcoded
10 kHz, whereas `simulate_step` advances each filter once per simulation step.
The diagnostic explicitly assigns each stepping frequency after constructing the
fixture, then reads its already-initialized real filter; it does not claim to run
four complete engines or an end-to-end acoustic measurement. Source inspection
establishes that initialization also hardcodes 10 kHz for engines configured with
other initial rates. The bundled EJ25 requests 20 kHz.

C++ `src/piston_engine_simulator.cpp` contains the same hardcoded initialization:
this is inherited behavior, not a Rust-port-only regression. It affects the
legacy synthesized exhaust signal, not the gas-system transport model itself.
A correction would intentionally change audio timing and invalidate bitwise audio
parity, so no correction is made here. Next: initial-rate/reconfiguration tests
and controlled audio comparisons, preserving all current sound elements.

## 2. AFR reporting: confirmed configured-mass inconsistency

The actual fixture uses 0.100 kg/mol fuel (also the shared script default, not
merely an exotic custom-fuel case). Set the first chamber's stored event mix to
1 fuel : 12.5 oxygen : 47 inert and call its real `last_event_afr` method:

- Reported AFR: **15.027952376784**.
- Mass-based AFR using the configured fuel mass and the same oxygen/nitrogen
  masses as the reporting method: **17.166430000000**.
- Ratio: **0.875426770551** (report is approximately **12.4573% lower**).

Cause: reporting hardcodes octane's 0.11423 kg/mol instead of the configured
0.100 kg/mol. This does **not** establish an equivalent combustion-energy error:
energy release uses configured fuel mass; the reaction stoichiometry is a
separate simplified-model assumption. Also, the diagnostic treats all inert as
nitrogen exactly as the reporting code does; it does not validate AFR for residual
combustion products. The current “octane-equivalent” reporting may be intentional,
so resolve the intended AFR meaning before changing it. The metric appears in
parity traces; a reporting correction would change those outputs intentionally.

## 3. Flow calibration: internally consistent at its reference conditions

For 100 SCFM, both real helpers were evaluated through `GasSystem::flow_rate` at
the same conditions used to derive their calibration coefficients:

| Helper | Target mol/s | Recovered mol/s | Relative error |
|---|---:|---:|---:|
| `k_carb` (1.5 inHg drop) | 1.9965624152833334 | 1.9965624152833341 | 3.34e-16 |
| `k_28in_h2o` (28 inH2O drop) | 1.9965624152833334 | 1.9965624152833372 | 1.89e-15 |

Both pass a 1e-12 relative diagnostic bound. This checks the calibration inverse
against the real forward function; it is **not** independent validation of the
SCFM standard, manometer convention, discharge model or all pressure ratios.
There is no demonstrated large active-path unit error here. In particular, do
not confuse 25 °C flowbench operating temperature with the unspecified *standard*
temperature in SCFM: those can legitimately differ.

## Reproduce

New diagnostic: `rust/crates/engine-sim-core/examples/numerical_audit.rs`.
It forbids unsafe code, creates four bounded fixture instances plus one AFR
fixture, and limits impulse searches to 10,000 samples each. It runs no unbounded
simulation loop, writes no files itself, and requires no audio device.

From the repository root in the provisioned POSIX environment:

```sh
source .toolchain/env.sh
cd rust
cargo build --release --locked --offline -p engine-sim-core --example numerical_audit
timeout 15s target/release/examples/numerical_audit
```

On Windows with the pinned Rust toolchain and dependencies provisioned:

```powershell
Set-Location rust
cargo build --release --locked --offline -p engine-sim-core --example numerical_audit
.\target\release\examples\numerical_audit.exe
```

The executable has fixed internal bounds; Windows invocation has no external
wall-clock timeout. This Windows command is documented, not physically validated.
Transient Linux capture: `build/active-numerical-audit/results.csv` and build log.
Release build succeeded; diagnostic completed under its 15-second timeout. An
initial example build failed due to fixture helper visibility; a local wrapper
fixed the example without changing the shared fixture or production code.

## Next gates

1. Establish the intended AFR contract (configured-fuel mass vs octane-equivalent)
   and exhaust delay timing contract before proposing either fix.
2. Continue independent angular wrap/event tests, then the agreed coherent PI/RPM
   experiment. Do not relax the C++-pinned gas golden merely to make it pass.
3. Multi-engine, timestep convergence, audio and physical Windows validation remain
   outstanding. A matched changed C++ reference is desirable but not independently
   a blocker. Exhaust integration stays paused pending the numerical go/no-go.

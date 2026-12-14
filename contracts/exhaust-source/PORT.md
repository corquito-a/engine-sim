# Physical port contract — Proposal 1, draft 0.1.0

## 1. Target and stages

Target: engine-sim and exhaust-sim cooperate inside a single live product, with
separate libraries coordinated as described in `RUNTIME.md`.

- **Observation/harness stage:** read-only source capture and replay; no physics
  changes. An outlet-plane pilot may test plumbing but does not validate a
  replacement-header model.
- **Live one-way stage:** direct in-memory excitation drives exhaust-sim. The
  engine does not receive downstream feedback. Useful for runtime/audio validation,
  not exhaust-induced torque or scavenging predictions.
- **Future coupled stage:** downstream response affects engine-port transfer.
  Requires a separately agreed solver algorithm and extended contract. It is not
  implemented by feeding pressure into the current one-way wire records.

## 2. Eventual physical ownership

Intended boundary is the cylinder exhaust port:

| Domain | Intended owner |
|---|---|
| Combustion, cylinders, mechanics, valve motion | engine-sim |
| Headers/runners, collectors, pipes, mufflers, outlets | exhaust-sim |
| Valve restriction and exact interface plane | Joint decision before coupled implementation |

Every physical volume, restriction, transfer and acoustic source has exactly one
owner in a coupled mode. Record the ownership explicitly in the approved topology.
The same valve restriction must not be solved twice, and neither side may omit it
assuming the other owns it. A numerical port need not equal a lumped observation
node; map these deliberately.

The initial read-only source mode necessarily retains the original engine exhaust
network that generated its excitation. That is a stated approximation, not the
final coupled ownership arrangement. Do not remove the legacy network merely to
implement observation-only export. Changing ownership later requires deliberate
physics integration and validation.

## 3. Initial one-way exchange

Use signed interval molar transfer, represented by forward/reverse nonnegative
totals, with actual interval duration and observed thermodynamic state. Definitions,
phases, validity and event ownership remain in `CONTRACT.txt` and `WIRE.txt`.

Exhaust-sim must specify how it converts these observations into its solver's
required source variables. A molar transfer is not directly a volume velocity;
any conversion must state pressure, temperature, molecular-mass approximation and
reference conditions as applicable. Transfer and state validity are independent;
required invalid conversion inputs must not silently produce valid-looking flow.

Proposed initial boundary approximation is prescribed signed flow. Pressure and
temperature are supporting observations, not independent simultaneous hard pressure
and flow constraints. Cross-project acceptance of that approximation is pending.
Its imposed source does not respond to reflected pressure; resulting resonance
and source-loading errors must be evaluated, not assumed negligible.

Choose one physically coherent connection-plane/boundary set. Do not inject the
same gas again at cylinder, runner and outlet planes. Upstream geometry already
present in the source cannot be undone by downstream rendering. An outlet pilot
must be labelled unsuitable as evidence of replacement-header fidelity.

## 4. Future two-way interface: requirements, not a design approval

The joint solver design must resolve:

- Exact interface plane and valve/restriction ownership.
- Exchanged variables and well-posed boundary equations; do not over-constrain
  both sides with independently prescribed pressure and flow.
- Conservative accounting of transferred mass, composition and energy, with
  compatible gas-property conventions. Acoustic perturbation variables and
  absolute thermodynamic quantities must not be confused.
- Substep ordering, synchronisation, iteration if necessary, and initialisation.
- Reverse flow, valve closure, start/stop and strongly reflecting terminations.
- Conservation residual definitions, stability limits and timestep refinement.
- Fault handling without stale feedback, artificial energy injection or hidden
  model switching.

A finite-impedance source is a possible intermediate approximation, not an agreed
requirement. It needs identification/validation evidence; a single pressure/flow
recording does not establish a generally valid source impedance.

## 5. Required evidence by stage

### Read-only observation

Export off/on: deterministic engine state and PCM bit-for-bit unchanged, using
identical build, platform, initial conditions, numerical mode and control schedule.
Validate chronological transfer sums, signs, phases, clocks, validity and gaps.

### Live one-way

Independent decoder/source checks plus direct-API versus replay comparison under
an agreed method. Validate units/conversion, source choice, reset and fault cases.
Measure performance and buffering with explicit budgets. Separate acoustic-model
validation from interface conformance, beginning with a suitable simple-pipe case.

### Two-way coupled

Minimal port/pipe harness before a full engine. Predeclare conservation and
refinement criteria, exercise reflecting and reverse-flow cases, then expand to
multi-cylinder operation. Engine output is expected to differ physically; legacy
bit-for-bit equivalence is not the coupled acceptance criterion. Retain the legacy
baseline and explain intentional differences. Physical accuracy requires appropriate
reference/measurement evidence beyond numerical stability.

## 6. Open decisions

1. exhaust-sim solver/language capabilities and in-memory input requirements.
2. Exact valve/port ownership and first cylinder-plane pilot topology.
3. Source conversion/boundary equations and invalid-input behaviour.
4. Timestep relationships, numerical convention and coupling schedule.
5. Performance budgets and audio routing/reference conventions.
6. Provenance representation; no undeclared recording extensions.
7. Reviewers, evidence owners and final exact-bundle approval.

Architecture agreement alone closes none of these detailed solver/API decisions.

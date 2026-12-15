# Product/runtime contract — Proposal 2, draft 0.1.0

## Status and precedence

The owner agreed the architectural direction: one product, separate libraries,
authoritative simulation coordinator, live in-process one-way integration first,
then separately validated two-way coupling. Exact APIs, physical boundary details,
performance budgets and wire bytes remain pending cross-project review.

This file governs proposed runtime behaviour. `PORT.md` governs the physical
boundary. `CONTRACT.txt` and `WIRE.txt` govern the existing one-way observation
and recording proposal. A contradiction blocks approval; no document silently
reinterprets another. The recording format does not define a complete runtime API
or authorise two-way coupling.

## 1. Components and ownership

| Component | Responsibility |
|---|---|
| Application | UI, user controls, configuration, packaging, device selection |
| Coordinator | Simulation clock, advance schedule, lifecycle, budgets, diagnostics |
| engine-sim library | Engine combustion, mechanics and engine-side state |
| exhaust-sim library | Downstream exhaust network and acoustic response |
| Audio pipeline | Explicit source routing, bounded buffering and device output |

Libraries remain independently buildable/testable. Separate repositories are
allowed; repository consolidation is not required. Normal operation must not
require users to launch or synchronise two applications. Runtime exchange is
in-memory; files and optional future IPC are adapters, not the central API.

Neither library may reach into the other's private state. The shared interface
must define ownership and lifetimes without exposing native object layouts or
requiring an FFI. Start with a safe Rust interface if both libraries support it;
language/ABI compatibility must be confirmed by both projects, not assumed.

## 2. API responsibilities, not final signatures

The reviewed API must provide operations equivalent to:

- Validate topology, capabilities, numerical conventions and resource budgets.
- Prepare an instance without mutating the currently running session.
- Start/reset a session with explicit initial conditions and identifiers.
- Advance an agreed interval using explicitly timed input/output port buffers.
- Retrieve completed telemetry and prepared audio/source output.
- Report completion, invalid observations, resource exhaustion and faults.
- Stop and release resources in bounded, documented order.

Exact types, method names, borrowing and error enums are pending joint design.
No implementation may infer them from this list as an approved ABI.

Separate shared physical semantics from representation: a recording adapter may
encode the same observations using `WIRE.txt`, but the live path must not require
per-step serialization/deserialization. Initial IPC is out of scope.

## 3. Authoritative clock and advance schedule

Only the coordinator advances product simulation time. UI FPS, wall time and
audio-device callbacks are not independent simulation clocks.

For each coordinated interval:

1. Apply scheduled controls at a defined simulation boundary.
2. Advance the solvers in the mode's explicitly agreed order.
3. Exchange port observations/conditions at defined coupling points.
4. Publish only completed observations and audio-source output.

The order is mode-specific. One-way mode uses the engine's completed interval
observations to drive the corresponding exhaust interval. Do not accidentally
insert a physical one-interval delay by labelling prior data as current. Future
two-way mode needs its own advance algorithm; this list is not that algorithm.

Solvers may substep internally. Before implementation, agree permitted timestep
relationships, transfer aggregation, state interpolation where justified, event
ownership and exact sample times. Preserve integrated transferred quantities;
do not replace them with an arbitrary point sample times dt. Sampling rate alone
does not establish acoustic bandwidth.

No independent clocks with occasional drift correction. No silent physical-step
dropping to recover wall-time lag. Numerical convention/mode is session-level;
recording adapters must not invent undeclared metadata fields to carry it.

## 4. Scheduling and real-time behaviour

Initial model: UI thread, one worker coordinating both libraries, and an audio
output path consuming prepared bounded buffers. Parallel solvers require a later
measured justification and deterministic synchronisation design.

The audio callback must not perform solver work, file/network I/O, unbounded
allocation or wait on simulation/UI locks. Simulation exchange storage is bounded
and prepared before the session where practical. No per-step file/socket writes
on simulation or real-time audio threads.

Before live acceptance, assign quantitative budgets for compute time, queue depth,
audio latency, memory, underruns and shutdown. No numerical thresholds are claimed
here. Specify audio underrun recovery without silently altering physical time.
The UI must expose faults/underruns rather than presenting an apparently healthy
simulation. Offline replay may pace slower than real time explicitly.

## 5. Lifecycle and failure

Configuration changes that alter topology, profile or numerical convention require
a new session. Prepare/validate replacement instances first. Commit a replacement
at a defined coordinator boundary; clear old exchange, capture and audio buffers
so samples from different sessions cannot mix. Failed preparation preserves the
existing valid session and reports the error.

Observation-only exporter/recorder failure must not change engine physics or audio.
Failure of the exhaust solver itself is different: initially stop the coordinated
session safely and report the fault. Do not silently continue using stale boundary
conditions or switch models. Any fallback requires explicit reviewed semantics.

Stop new work before releasing the consumer/producer state it references. Define
buffer draining versus discarding and audio-device shutdown order in the concrete
API. Reconnection, process transport and hot migration of running state are not
promised by this proposal.

## 6. Audio routing

Inventory existing sound elements before integration. Preserve existing elements;
no removal or replacement is authorised by this draft. Keep the existing output
available as a reference. Define new exhaust output, any pre-existing exhaust
contribution, gain/reference conventions, channel format, sample rate, resampling
and latency compensation explicitly before selecting a product mix.

Do not simply add two representations of the same exhaust source and call it a
validated mix. Candidate A/B routing is a development tool; the production routing
needs an explicit decision. Observation-only export must preserve legacy PCM
bit-for-bit. An intentionally different candidate audio mode is assessed separately,
not forced to match legacy PCM and not assumed to sound better.

## 7. Delivery gates

1. Agree ownership and runtime/port semantics; settle numerical convention.
2. Build deterministic independent conformance and record/replay harnesses.
3. Integrate live one-way operation inside one application; prove budgets and
   reset/failure behaviour before declaring live-product readiness.
4. Investigate two-way coupling in a minimal engine-port/pipe harness.
5. Adopt full coupling only after conservation, stability and refinement gates.
6. Complete unified UI/configuration, physical Windows testing and packaging.

Offline harness work is a validation step, not a change to the live-product goal.
No dependency, unsafe use, exact API or production integration approval is implied.

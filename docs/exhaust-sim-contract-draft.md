# Current canonical candidate: Proposal 2 / v0.1.0-rc1

This overview below is historical discussion, not the importable normative bundle.
The candidate is contracts/exhaust-source/ with one manifest.json identity.
See its README.txt,ACCEPTANCE.md,WIRE.txt and FIXTURES.txt. Proposal1 identities
487ff1c8... and a1552a... are superseded. Candidate publication is not freeze.

---

# engine-sim ↔ exhaust-sim integration contract

**First draft · Proposal 1 · proposed contract version 0.1.0**

**Status: discussion and cross-project review; not approved for integration.**

This document summarises and organises the existing unpublished proposal in
`contracts/exhaust-source/`. It does not replace that bundle's exact wire
specification, establish a new bundle identity, or claim exhaust-sim acceptance.
Disagreements between this document and that bundle must be resolved explicitly
before either becomes an approved contract. No exporter/decoder is authorised by
this draft. No implementation or acoustic validation is claimed.

## Reviewer-resolution revision

`contracts/exhaust-source/REVIEW-RESOLUTIONS.md` now specifies field-level node
validity, undefined-empty composition, per-node thermodynamics, explicit atmosphere
placeholders, exact plane membership/cuts, side-specific geometry and terminal-clock
accounting. NodeState is now 80 bytes. The schema, reference validators and synthetic
binary templates are revised together; earlier rate figures below are historical
and superseded by CAPACITY.txt (EJ25 detailed186.56MB/s before events/framing).
Production exporter/consumer conformance and independent fixture approval are pending.

## Agreed architectural direction and current review bundle

The owner agreed a single application with independently testable engine-sim and
exhaust-sim libraries, an authoritative coordinator/clock, in-memory live one-way
integration first, and separately validated two-way coupling later.

The revised unpublished Proposal 1 now includes:

1. `contracts/exhaust-source/RUNTIME.md` — runtime, lifecycle, scheduling and audio.
2. `contracts/exhaust-source/PORT.md` — physical ownership and staged coupling.
3. `CONTRACT.txt`, `WIRE.txt` and schema — one-way observations and recording.

Offline files are the first validation harness, **not** the intended product
connection. Detailed API/solver choices remain pending both projects' review.
This document is an overview; the portable bundle is the exact-byte review unit.

## 1. Purpose and scope

Allow exhaust-sim to use engine-sim's simulated exhaust excitation to evaluate and
render a downstream exhaust system, with reproducible timing, physical units and
explicit limitations.

Initial integration is **one-way prescribed-flow excitation**:

- engine-sim owns engine operation and the source simulation.
- exhaust-sim owns the downstream acoustic/network model and its rendering.
- Reflected pressure from exhaust-sim does not alter engine-sim's cylinders,
  scavenging, torque, fuel consumption or existing audio.
- Interface correctness is not proof of acoustic accuracy or realistic tuning.
- Two-way coupling requires a separately reviewed contract, stability analysis and
  validation. It is not an implicit extension of this interface.

Initial validation uses short, bounded offline recordings and independent
producer/consumer conformance tools. Product delivery targets live in-process
operation; see RUNTIME.md for the staged path and PORT.md for future coupling.

## 2. Responsibilities

| Area | engine-sim, producer | exhaust-sim, consumer |
|---|---|---|
| Source | Export actual solver transfers and observed states | Interpret the declared source plane; do not invent missing observations |
| Timing | Publish actual simulation intervals and ignition triggers | Respect sample intervals, gaps and session boundaries |
| Topology | Supply stable IDs, ordering, connection planes and included components | Resolve IDs and explicitly choose the injection plane/boundary set |
| Physics | Preserve solver order, RNG use and existing audio | Define and validate its own boundary/source approximation |
| Failure | Bound capture; report loss/errors without breaking engine/audio | Validate before consumption; reject incompatible/malformed input |
| Evidence | Non-interference and capture provenance | Independent decoding and acoustic-model evidence |

The projects agree exact version, bytes and bundle hash before adoption. Neither
project's unilateral implementation makes a draft an accepted contract.

## 3. Connection planes and physical interpretation

The source may describe:

1. cylinder → runner;
2. runner → collector;
3. collector → atmosphere.

These are **alternative connection planes, not additive sources**. The consumer
must select a physically coherent plane/boundary set and must not inject the same
exhaust through all three stages. Metadata identifies what upstream components
already influence the excitation. Exhaust-sim cannot remove their influence by
merely replacing downstream geometry.

Positive transfer always means the fixed nominal downstream direction, including
at the atmosphere outlet. Reverse transfer is supported; direction must not be
redefined from whichever side currently has higher pressure.

Pressure and flow are observations of a lumped source model. They must not both
be imposed as independent hard boundary conditions. Exhaust-sim must document its
chosen source/termination approximation and limitations; source impedance is not
identified by these observations alone.

## 4. Data semantics

### Session metadata

Declare session identity, capture profile, topology and ordered node/boundary/
cylinder IDs, units, phase convention, molecular-mass approximation, source
planes, and available/unavailable upstream geometry. Reload, clock reset, profile
change or topology change starts a new session.

For reproducibility, the accompanying capture provenance should identify the
producer commit/build, engine script and imported asset hashes, numerical mode,
initial conditions, RNG seed where controllable, control schedule and capture
budgets. The exact provenance representation is a review item; these are not
permission to append undeclared fields to the existing wire layout.

### Each physics interval

- Contiguous sample index, interval-start simulation time and actual positive dt.
- End-of-interval signed RPM, crank phase and four-stroke cycle phase.
- End-of-interval node pressure (Pa absolute), temperature (K), volume (m³),
  quantity (mol) and model molar fractions.
- For each boundary: separately accumulated nonnegative forward and reverse
  molar transfers **during the interval**, not instantaneous rates.
- Ignition-trigger events with explicit parent sample and interval offset.
- Independent state/transfer validity; explicit gaps for lost intervals.

Net transfer is forward minus reverse; it is not independently accumulated.
Different boundaries need not transfer identical amounts within one interval
because gas is stored between them. Mixture categories are the solver's model,
not resolved exhaust chemistry; mass estimates using its fixed molecular mass
must be labelled approximate.

The exact phase and split-step ignition equations remain those proposed in
`contracts/exhaust-source/WIRE.txt`, section 9. Do not substitute the absolute
RPM getter or pretend a step-triggered ignition event has interpolated timing.
The numerical-constant convention and migration disposition must be settled
before finalising those equations and the approved bundle hash.

### Profiles

- **Standard:** one logical sample per actual physics step.
- **Detailed:** the same parent data plus ordered fluid-substep transfers and
  end states. Parent totals use chronological substep accumulation; parent end
  states match the final substep.

Neither profile promises a fixed rate or acoustic bandwidth. Detailed capture is
opt-in, bounded development/offline work, not a default live-performance promise.

## 5. Clock, validity and completion

Time is simulation time, not presentation FPS or wall time. Transfers cover
`[time_s, time_s + dt_s)`; observations describe the interval end. Events exactly
at the endpoint belong to the next interval. Event ownership must be assigned
from simulation operations, not inferred by comparing rounded timestamps.

Valid zero, invalid and missing are different. An invalid node observation does
not automatically invalidate a measured transfer. Missing/invalid contributing
substep transfers invalidate the corresponding complete parent transfer; a
partial sum must not masquerade as a complete interval.

Consumers must not interpolate through gaps, resets or unrelated sessions as if
continuous. Normal completion must be distinguishable from truncation. Lossless
capture must stop/report failure or use explicit offline pacing; live loss, if
later supported, requires gap records.

## 6. Proposed encoding—not yet accepted

The existing Proposal 1 specifies a 72-byte session header, bounded UTF-8 JSON
metadata and length-framed little-endian binary64 records. It proposes standard/
detailed layouts, explicit validity flags and placeholders, gap/end records and
strict rejection of unknown versions, identities, flags and record types.

Review the exact layouts in `WIRE.txt` and `metadata.schema.json`; this summary
is not sufficient to implement a compatible parser. Counts, lengths and checked
size arithmetic must be validated before allocation or sample publication.

Current proposed ceilings include 1 MiB metadata, 8 MiB record payload, 128
samples/block, 256 nodes, 384 boundaries and 64 cylinders. These are decoder
safety ceilings, not target queue sizes. Use byte budgets first.

The proposal uses external whole-recording SHA-256 and **no per-frame checksum**.
That does not detect valid-looking live corruption. Both projects must accept
this limitation explicitly or revise framing before approval.

## 7. Safety, isolation and performance

- No new `unsafe` use without fresh explicit bounded Director approval, including
  generated or third-party implementation routes.
- No change to existing sound elements as part of export integration.
- Read-only taps must not reorder physics, consume RNG or change engine/audio
  output. Verify enabled/disabled runs, not just inspect the source.
- No per-step filesystem/socket writes on simulation or real-time audio threads.
- Bound work, duration, buffers, queue depth and allocation before capture starts.
- No network listener by default. Local per-user IPC is a later reviewed option.
- No new dependency assumed; preserve offline-build compatibility.

Existing calculated EJ25 rates are approximately 18.24 MB/s standard and
157.76 MB/s detailed before events/framing, at the documented configuration.
These are sizing calculations, not measured throughput or transport guarantees.
Benchmark bounded short captures before promising real-time operation.

## 8. Acceptance gates

1. **Semantic review:** agree ownership, source plane, signs, units, event timing,
   numerical convention and consumer boundary approximation.
2. **Wire review:** resolve encoding, corruption handling, limits, completion and
   provenance; independently check schema and semantic rules.
3. **Synthetic conformance:** shared positive/negative payloads with independently
   established expected values, including reverse flow, zero, invalidity, gaps,
   endpoint events, reset, overflow, malformed input and truncated recordings.
4. **Independent implementations:** producer and consumer pass the same fixtures;
   agreement cannot rest solely on a producer/consumer round-trip sharing code.
5. **Real capture:** paired standard/detailed capture verifies totals, final states,
   timing, selected planes and provenance with pre-agreed comparison criteria.
6. **Non-interference:** deterministic export-off/export-on physics and PCM are
   bit-for-bit identical; document platform, seed, inputs and numerical mode.
7. **Resource/failure testing:** measured encode/decode throughput, bounded memory,
   queue exhaustion, storage failure and recovery; no silent data loss.
8. **Acoustic validation:** separately compare a simple pipe against a suitable
   reference/measurement before progressing to more complex components. Define
   conditions and quantitative criteria before declaring an acoustic pass.

Each gate records evidence and unresolved failures; no arbitrary universal
acoustic tolerance or physical validation is claimed by this first draft.

## 9. Identity, approval and change control

Git is the authority for exact contract content and hash. Drive/Dropbox may carry
review bundles; Linear may coordinate decisions. Neither silently supersedes Git.

Revise unpublished **Proposal 1 in place**, rather than manufacture Proposal 2 to
preserve an obsolete draft. After deliberate changes, regenerate and independently
verify its manifest. Synthetic fixture additions change bundle identity too.

Approval must name the final bundle SHA-256, contract version and each project's
adoption commit. A hash proves byte identity, not consent. No approval is inferred
from this document, a release, a passing verifier or a conversation summary.

After approval, incompatible changes require an explicitly reviewed version and
new identity. Use major.minor.patch; no 1.0.0 without explicit authorisation.

## 10. Decisions required before implementation

- Does exhaust-sim accept the one-way source model, and which plane(s) will the
  first integration support? Cylinder/runner excitation is not equivalent to a
  collector-outlet source when upstream components are being redesigned.
- What boundary/source approximation will its solver use?
- Which pilot and budgets should validate the agreed in-process live path?
  Offline replay is a harness; live IPC is not the default product architecture.
- Which numerical convention is adopted after the numerical-validation decision?
- Is external file hashing without per-frame integrity acceptable for this scope?
- Where is reproducibility provenance encoded without ambiguous extensions?
- What short capture duration/byte budget and pilot engine should be used?
- Who supplies each independent fixture expectation and signs off each gate?

**Next deliverable:** resolve these questions with both projects, revise the exact
Proposal 1 bundle, then circulate its verified hash for cross-project review.
Do not begin production integration on an unapproved draft.

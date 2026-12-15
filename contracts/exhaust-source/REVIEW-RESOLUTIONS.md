# Reviewer resolutions — normative Proposal 2 revision

Status: pending cross-project approval. These rules revise the unpublished draft;
they do not claim producer/exporter or consumer implementation conformance.

## Thermodynamics and provenance

`gas_model.thermodynamic_model` is
`constant_degrees_of_freedom_ideal_gas`; `gamma_definition` is exactly
`1+2/degrees_of_freedom`. Each simulated node declares its own positive integer
`configured_degrees_of_freedom` (supported range 1..1024). It is constant within
a session; changes require a new session. This describes the producer's model,
not temperature/mixture-dependent exhaust chemistry. Acoustic gamma and effective
gas reference are consumer-owned. Consumer output provenance must record its
chosen closure/reference and the input recording hash; do not add undeclared
fields to source metadata. A future coupled model must agree compatible gas laws.

Atmosphere nodes declare `state_representation=atmosphere_placeholder` and null
degrees of freedom: they are environment observations, not simulated finite gas
volumes. Simulated nodes declare `simulated_lumped` and nonnull degrees of freedom.
For atmosphere records, volume/moles/composition are MISSING with zero placeholders;
pressure/temperature may be valid prescribed environment observations, or explicitly
missing/invalid. Never manufacture a finite atmosphere volume.

## Field-level NodeState (80 bytes)

Replace the old 64-byte all-or-nothing NodeState with:

```
f64 pressure_pa, temperature_k, volume_m3, moles
f64 mix_fuel, mix_inert, mix_oxygen
u32 pressure_flags, temperature_flags, volume_flags, moles_flags
u32 composition_flags, reserved=0
```

Existing VALID=1, MISSING=2, NONFINITE_VALUE=4 and OUT_OF_DOMAIN=8 apply
independently to each field/group. INCOMPLETE_AGGREGATE=16 is never legal here.
Composition alone additionally allows UNDEFINED_EMPTY=32, alone, when moles is
VALID and exactly zero. Undefined-empty fractions must be canonical positive zero.
For normal VALID composition, moles must be VALID and strictly positive, fractions
finite in [0,1], and their chronological sum within 1e-9 of one. When valid moles
is zero, composition MUST be UNDEFINED_EMPTY, regardless of stored internal mix.
Invalid/missing fields use canonical +0 placeholders only for those fields; valid
siblings remain usable. Undefined-empty is not missing or an invalid empty state.
Unknown bits, VALID combined with reasons, and other uses of bit32 are rejected.

Domains: valid pressure/temperature >=0, volume >0, moles >=0, all finite.
A pressure observation is computed from producer stored thermal energy, degrees
of freedom and volume. It may be finite/nonzero at zero moles; do not force zero
or require pV=nRT for a degenerate observation. Energy is NOT a wire field.
Producer tests must preserve internal energy and show pressure matches its getter;
synthetic pressure fixtures are not proof of exporter non-interference.
Canonicalisation occurs in export buffers, never by changing simulation state.

Detailed final states must match parent bytes, including each field status.
Sample/substep sizing now uses A=80*N+24*B, not 64*N+24*B.

## Topology, planes and selection

Supported v0.1 topology: cylinder -> its runner -> assigned collector -> atmosphere.
Each included cylinder has exactly one outgoing path of those three types; no
crossovers, cycles, branching runners, multiple outlets per collector or alternative
routes. Multiple cylinders may share collectors; independent systems are allowed.
A collector cannot belong to different exhaust_system_ids. A runner belongs to
exactly one declared cylinder. Atmosphere nodes may be shared environment placeholders.

`cylinders[].source_scope` is included/excluded; it is not ignition/fuel status.
Disabled ignition, fuel cut, closed valves and zero flow do not exclude a source.
Included sources must reach atmosphere. `nodes[].participation` is included/unused;
included means reachable on an included source path. Unused components may be
present for explicit inventory only, cannot connect to included nodes, and cannot
be selected. Unused nodes are inventory-only in v1: no boundary may reference them;
excluded cylinders must not claim a cylinder-to-runner boundary in the exported graph. Excluded cylinder components must be unused under this restricted
v1 rule; changing inclusion/topology requires a new session.

Plane IDs are session-wide, not persistent global handles. Each plane declares
`boundary_ids` and `exhaust_system_id`: no duplicates. Boundary membership must
exactly match boundary.export_plane_id references. The singular system must exactly match all included paths intersecting that plane. No listed-but-unrepresented system
or boundaries outside included paths. Planes may be partial; membership alone
does not certify a complete cut. A selected boundary list must contain no duplicate
or unknown boundary, intersect every included cylinder-to-outlet path exactly once,
and contain nothing outside those paths. Reject incomplete/overlapping selections.

Engine-sim owns producer topology/plane/cut implementation and tests; exhaust-sim
independently rejects invalid selections. Current Python checks are reference
proposal checks, not either project's production implementation.

## Geometry

Each boundary declares upstream_area and downstream_area, attached to fixed nominal
sides regardless of flow reversal. Each is {value_m2, meaning, provenance, source}.
meaning is duct_cross_section, cylinder_bore_cross_section or unavailable;
provenance is configured, derived or unavailable. Null value requires unavailable
meaning/provenance; available values are finite positive SI m2. source is a human
readable source/derivation, not a resource to load. No heuristic geometry lookup.

Only an explicitly mapped duct_cross_section is eligible as a candidate acoustic
port area. Bore area is not exhaust-valve area; effective flow restriction is not
encoded as geometry. Unavailable area requires explicit consumer configuration.

Producer-source inventory (exporter still required): bore-derived cylinder area;
head-configured runner area; collector-configured area; combined runner volume
(head runner volume + area times primary/header lengths); equivalent runner length
(combined volume / area); collector volume (area times configured length). Static
geometry uses metres/m2/m3 in existing geometry records; dynamic cylinder volume
uses NodeState volume_m3. All equivalent lengths are lumped derivations, not measured
centrelines. Descriptions must name derivations. No effective valve area or detailed
muffler geometry is inferred from flow coefficients or impulse-response audio.

## Stop accounting and clock

The capture controller fixes an exclusive stop_sample_index and its corresponding
completed simulation boundary together. Requests during an interval take effect
at an agreed completed-interval boundary. No partial fabricated sample. Every
completed interval is accounted before a lossy queue. A trailing gap starting at
g has count=stop_sample_index-g and duration=stop_time-gap_start_time using the
actual stored boundaries, not nominal Hz. Count zero emits no gap and requires
identical start/stop boundary. Positive count requires positive representable
duration. Overflow/nonrepresentable clock progress is capture failure.

Binary64 arithmetic: round-to-nearest ties-to-even, each listed operation rounded
to binary64; no contraction, reassociation or extended intermediates. Decimal
1e-12 denotes its correctly rounded binary64 value. epsilon=0x1p-52 exactly.
For previous computed end a, observed next start b, and h=min(previous encoded
interval duration,current encoded interval duration):

```
scale=max(abs(a),abs(b))
factor=round64(8.0*epsilon)
relative=round64(factor*scale)
floor=max(binary64(1e-12),relative)
cap=round64(h/1024.0)
tolerance=min(floor,cap)
error=abs(round64(a-b))
```

All inputs/intermediates must be finite and cap strictly positive. Unsupported
subnormal durations whose cap rounds to zero are rejected, not given a larger
fallback tolerance. Require error<=tolerance plus strictly advancing starts.
Every end=round64(encoded_start+encoded_duration) must be finite and strictly
larger than start. Do not snap timestamps. A gap is one encoded interval with its
total duration; decoder cannot infer its internal steps. First sample/gap index
and time are exactly zero. Index/count arithmetic is checked u64 without wrapping.
Detailed substep checks retain WIRE.txt's smaller-duration h rules.

Flush pending terminal gap before end. End index must match the next expected
index exactly. End time uses the same tolerance with h=preceding encoded duration;
end is not an interval and requires no strict time increase. Empty capture end is
exactly index0/time0. A recording_stopped end accounts the completed capture window;
it does not promise a larger requested wall-time duration was simulated.

Decoder continuity cannot prove count/time correspondence inside a gap. Producer
accounting tests must establish it using unequal-duration intervals and expected
stop boundaries. Missing end, malformed/truncated records or unwritable trailing
accounting means incomplete/failed, never successful completion. Recovery exposes
only validated earlier records under an explicitly partial mode. Storage failure
cannot guarantee a final error/end record.

## Evidence gate

Require independent expected values for empty/invalid siblings, pressure with zero
moles, geometry eligibility, complete/incomplete/overlapping cuts, unsupported
topology, unequal-duration terminal gaps and tolerance boundaries. Binary metadata
must be the exact tested JSON bytes. Assemble full recordings outside the hashed
bundle to avoid self-identifying-header circularity. Production exporter tests,
consumer rejection tests, physical/acoustic validation and live performance remain
pending even when proposal reference tests pass.

## Accepted cross-team tightenings (authoritative for Proposal2)
Planes are SINGLE-system. This replaces every prior multi-system-plane proposal.
exhaust_systems[] declares included:boolean; cylinder source_scope is explicit.
Canonical positive zero is required for ALL zero NodeState and Transfer floats,
not only placeholders. Error flags may combine only bits2,4,8 (values), VALID alone;
composition additionally permits32 alone iff valid moles equals canonical zero.
WIRE.txt specifies exact offsets and ordered1e-9 sum arithmetic.
Boundary membership is bidirectional and every boundary belongs to exactly one plane.
A reservoir_placeholder area tag is mandatory for model-reservoir areas and excludes
them from acoustic use regardless of numeric area. Configured DoF is integer1..1024
per simulated node and null on atmosphere. gap layout remains32bytes with positive
known duration. Optional capture_provenance is bounded/closed-schema per WIRE.txt.

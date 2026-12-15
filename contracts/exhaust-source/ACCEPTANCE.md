# Proposal 2 / v0.1.0-rc1 — acceptance and provenance

## Governance and baseline

engine-sim maintains/packages the authoritative Git bundle. exhaust-sim imports
exact bytes read-only and independently validates them. Both teams record adoption
commits against the same manifest SHA256; only the Project Owner authorises freeze.
Publishing this candidate is not that authorisation. Previous487ff1c8... and a1552a...
identities are superseded, not alternate accepted inputs. Wire version tuple0/1/0
is distinguished by exact expected candidate manifest identity.

Cross-team input: user-supplied formal acceptance of the80-byte NodeState and
single-system planes, subject to the incorporated tightnesses. Consumer baseline
reported by owner:25111396a15b0d84d28d109d2d982591f04d4c4e. Independently downloaded
review pack r8 ZIP SHA256:
953c33ca2bc82e00598fc3dec0cae1db4846a339f520f831c37190f990bfabd9.
The pack hash was verified locally; this is not verification of consumer Rust code.

## C-1 through C-6 resolution map

- C-1: gas_model exports positive gas constant/molar mass and named constant-DoF
  model/equation. Per-node configured DoF is integer1..1024, null on atmosphere.
  Acoustic EffectiveGasReference remains caller-owned; record both in consumer
  provenance. Neither model implies resolved exhaust chemistry.
- C-2:80-byte field-validity NodeState; canonical positive zeros; composition32
  iff valid zero moles; independent pressure/temperature/volume; energy not encoded.
- C-3: singular plane.exhaust_system_id, explicit exhaust_systems[].included,
  exact bidirectional boundary membership, complete per-system selections and
  bijective inlet binding. Bench subsets are outside conformance.
- C-4: area_kind explicitly tags reservoir_placeholder; no magic10.0 test.
  Consumer physical inlet bore area defines impedance for either flow direction.
  Missing geometry never implies a guessed step or default upstream impedance.
- C-5: positive known-duration32-byte gaps; count derives from exclusive completed
  stop boundary. StrictFail rejects loss; SplitAndReset records/reset/recovery,
  terminal rendering stops at gap start without inventing samples. Missing end
  is incomplete; producer_error end fails clean conformance.
- C-6: optional capture_provenance is closed-schema, bounded strings, finite JSON;
  values preserved without reinterpretation. Its absence is legal and explicit.

## Harnesses — requirements, not accomplished validation

H1a standalone analytic SimplePipeBench_v1: length0.600m,ID0.04445m,293.15K,
101325Pa, consumer gamma1.40, unflanged end correction0.6133*radius; candidate
analytic gates frequency<=0.5%,peak<=0.5dB. No engine producer involved.

H1b measured: selected source family Atig/Dalmont/Gilbert2004 and Silva et al.2009,
linear unflanged room-air regime ka[0.05,1.2]. Exact digitised fixture, DOI,
conditions, geometry and immutable hash still required. Passive Kirchhoff wide-tube
viscothermal attenuation/dispersion required. Consumer targets: modal frequency
<=1%,normalised end correction<=0.03,Q-peak<=2dB,100..2000Hz envelope RMS<=1.5dB,
with no post-hoc fitting. Selection is not an imported measurement or test pass.

H2 producer-to-consumer one-way interface: cylinder_to_runner, empty declared
included-upstream component list; single cylinder to0.650m hot runner, consumer
800K,105kPa,gamma1.34; then four-cylinder EJ254-into-1. These are consumer reference
settings, not requirements that source instantaneous temperature equal800K.
Outlet-plane runs remain plumbing-only. H2 is not two-way backpressure coupling.

## Live requirements — unmeasured

Tier A isolated consumer: named builder Codespace1vCPU/2GiB,rustc1.100.1 release,
block mean<=0.50ms,p99<=1.25ms,max<=2ms,zero post-prepare heap allocations,
<=8MiB consumer memory. Not a whole-product budget.
Tier B whole product: owner's Windows11x86_64 desktop,48kHz WASAPI,256-frame
blocks,60s continuous run; combined engine+coordinator+consumer p99<=4ms and
end-to-end coordinator-control-to-audio<=20.0ms. CPU/device/configuration details
and measurement points must accompany benchmark evidence; no claim of execution.
Queues bounded; no silent physical-step dropping. Audio underruns/faults visible.

## Freeze evidence still required

Independent safe-Rust consumer fixture pass; producer exporter/cut/accounting tests;
real deterministic paired H2 captures carrying this same bundle identity; export
off/on legacy physics/PCM equivalence; adoption commits and owner freeze sign-off.
No unsafe code or dependency introduction is approved by this document. An
independent decoder must not reuse the Python reference as its implementation.

EXHAUST-SOURCE CONTRACT — v0.1.0 PROPOSAL 1

STATUS: PENDING CROSS-PROJECT REVIEW. NOT AN APPROVED WIRE CONTRACT.
The owner agreed the separate-library, single-product architectural direction.
Detailed runtime/physical semantics still require both projects to review.
The wire encoding here is a concrete new proposal, not a claim of prior agreement.
No exporter, renderer decoder, real recording or authoritative binary fixtures are
provided. Do not wire projects together until both approve exact bytes/hash.

Read RUNTIME.md and PORT.md, then CONTRACT.txt, WIRE.txt,
metadata.schema.json and REVIEW.txt. Runtime exchange is in-memory; the wire
format is for recording/conformance, not a mandatory per-step live transport.
All files in this directory form a self-contained portable review bundle. Python
3.9+ stdlib only. No engine-sim imports, Rust dependencies, unsafe code or installs.

Verify (from either project, or an extracted review bundle):
  python3 -B tools/verify.py . EXPECTED_BUNDLE_SHA256
  python3 -B -m unittest discover -s tests -p 'test_*.py'
The manifest SHA-256 identifies exact bundle contents, not adoption approval.
Without a trusted expected hash, verification detects internal drift but does not
authenticate the sender. Version alone is insufficient for agreement.

Regenerate a PROPOSAL manifest only after intentional edits:
  python3 -B tools/verify.py . --write-proposal-manifest
Normal CI must use verify-only mode. Never regenerate to make a failed gate pass.
Do not use the write mode to mutate an approved/published bundle. Corrections after
approval require a newly reviewed version and identity. The write tool is not an
approval mechanism. Repository adoption commits differ between the two projects.

Stable identity algorithm: see IDENTITY.txt. tools/README.txt explains effects/limits.
Synthetic metadata cases are included; binary payload fixtures follow wire review.
Their addition
changes bundle identity and requires explicit approval of that exact final bundle.
Both projects must use the FINAL approved hash, not this proposal hash.

Corrected unpublished draft (replaces earlier Proposal1 bytes/hash)
- Explicit split-step ignition mapping and exact solver-derived signed phase/RPM.
- Strict clock progress/capped tolerance, aggregate-overflow reason rules.
- Portable names and early bounded discovery/hashing in verifier.
- Metadata structural/semantic/lexical checker and synthetic positive/negative cases.
- CAPACITY.txt sizing and FIXTURES.txt noncircular fixture policy proposal.
Still pending cross-project review; no release/approval inferred from a hash.

Single-product architecture revision (same unpublished Proposal 1)
- Added RUNTIME.md: shared coordinator/clock, separate libraries, lifecycle,
  bounded scheduling, audio routing and staged live-product gates.
- Added PORT.md: eventual cylinder-port ownership, live one-way stage, and
  explicit future two-way requirements without claiming a solver algorithm.
- Recording/replay remains validation infrastructure, not the final product path.
- Exact APIs, solver conventions, source approximation and budgets remain open.

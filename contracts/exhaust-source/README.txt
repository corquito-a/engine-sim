EXHAUST-SOURCE — PROPOSAL 2 / v0.1.0-rc1

Canonical freeze CANDIDATE, pending cross-team implementation evidence and final
Project Owner approval. Supersedes all Proposal1 identities, including487ff1c8...
and unpublished a1552a... . Do not combine files or infer old-layout compatibility.
The single manifest.json SHA256 identifies every file in this directory except
itself. ZIP checksum is transport identity only; neither hash establishes approval.

Read:
  CONTRACT.txt — physical observation scope and safety
  WIRE.txt — binary layout, header, validity and metadata rules
  REVIEW-RESOLUTIONS.md — node fields, topology, geometry, exact clock arithmetic
  metadata.schema.json — structural metadata contract (semantic checks also needed)
  RUNTIME.md / PORT.md — library architecture and physical ownership
  ACCEPTANCE.md — C-1..C-6, governance, H1/H2 and live targets
  FIXTURES.txt — binary cases, expected results and non-circular assembly

Verification (Python3.9+, stdlib only; no installation):
  python3 -B tools/verify.py . EXPECTED_MANIFEST_SHA256
  python3 -B -m unittest discover -s tests -p 'test_*.py'
  python3 -B tools/run_fixtures.py . EXPECTED_MANIFEST_SHA256 /outside/bundle/output

The last command verifies identity, assembles all64 synthetic full recordings
outside the bundle and checks declared outcomes against the Python reference.
An independent safe-Rust consumer must pass the same corpus. Its implementation,
producer exporter/cut/loss accounting, deterministic real H2 capture, legacy PCM
non-interference, measured acoustics and live benchmarks remain pending.
Do not regenerate fixtures or manifest to conceal drift. Authoring commands and
limits are documented in tools/README.txt. No unsafe implementation is authorised.

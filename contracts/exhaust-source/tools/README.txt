PROPOSAL 2 TOOLS — Python3.9+ standard library, no installs/network/engine imports

From the extracted contracts/exhaust-source directory:
 python3 -B tools/verify.py . EXPECTED_MANIFEST_SHA256
 python3 -B -m unittest discover -s tests -p 'test_*.py'
 python3 -B tools/run_fixtures.py . EXPECTED_MANIFEST_SHA256 /outside/bundle/output

verify.py checks canonical manifest,complete inventory,hashes,portable paths and
resource ceilings:200 files,400 directory entries,8MiB/file,32MiB total,1MiB manifest.
Use a trusted expected hash. This does not authenticate a sender or grant approval.
No concurrent mutation permitted; verifier is not a hostile-filesystem sandbox.
-B prevents unlisted cache files. Normal gates NEVER regenerate fixtures/manifest.

run_fixtures.py verifies identity,assembles64 complete synthetic streams outside
bundle and runs the bounded16MiB whole-fixture Python reference in fixture_codec.py.
The corpus templates and expected results are normative fixtures; Python codec is
reference tooling,not a production streaming implementation. Independently review
expected values and implement the Rust decoder separately. Reject extra/short bytes.
metadata_check.py validates this schema subset plus topology/plane semantics; it
is not a general JSON Schema implementation. selection_check accepts explicit
boundary sets; application-level per-system plane mapping and inlet bijection also
remain production obligations. No source filenames/URLs are automatically loaded.

Authoring ONLY, after deliberate review of changes:
 python3 -B tools/build_fixture_templates.py
 python3 -B tools/verify.py . --write-proposal-manifest
Writing a proposal manifest is not approval. Do not use generation to hide a
verification failure. Published freeze-candidate identity changes require explicit
communication and renewed review. Approved versions require reviewed versioning.

Legacy assemble_fixture.py builds only the original illustrative template; use
run_fixtures.py for the full normative corpus. Outputs always outside bundle.
wire_rules.py supplies arithmetic/field examples,not a runtime solver.

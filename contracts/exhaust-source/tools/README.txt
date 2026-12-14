PROPOSAL TOOLS — Python 3.9+, standard library only

From the extracted contracts/exhaust-source directory:
  python3 -B tools/verify.py . EXPECTED_BUNDLE_SHA256
Exit 0 verifies exact file inventory, per-file sizes/hashes, canonical manifest and
optional expected bundle identity. Exit 1 reports invalid/missing/extra/modified
files, unsafe names/symlinks, unknown proposal format or mismatched identity. No
network, Git mutations, installations or engine dependencies. Does NOT validate
recordings or execute metadata.schema.json. Generic JSON Schema validator plus
semantic checks remain required in future implementations. metadata_check.py
provides a proposal-specific metadata checker, not a runtime recording decoder. Unknown outcome/approval cannot be inferred from a passing hash.

Normal local/CI gate uses the command above, NEVER --write-proposal-manifest.
Expected hash must come from a trusted cross-project exchange, not from a just-
modified manifest. Hashing alone does not authenticate the publisher.

Explicit proposal-authoring command (WRITES manifest.json):
  python3 -B tools/verify.py . --write-proposal-manifest
Only intentional proposal editing. Refuses manifest identifying another/approved
bundle. Cannot establish human approval. Snapshot/version proposal externally
before modifying shared bytes. Final approved publication workflow remains to be
reviewed. This command is not a contract drift repair gate.

Tests:
  python3 -B -m unittest discover -s tests -p 'test_*.py'
Temporary files only, no actual project index touched. Covers verifier positive/
negative cases and layout-size arithmetic for the proposed wire structs. NOT an
engine capture, renderer decoder, schema validator or acoustic test. Use -B to
avoid caches; strict inventory rejects extra files. Logs/archives outside bundle.

Limits:200 files,400 directory entries,32MiB total content,8MiB/file,1MiB manifest; no generated/private directories
or symlinks. Keep bundle in a reviewed directory; verifier is not a sandbox against
concurrently malicious writers. Verification is not atomic across file reads.

Metadata checker (read-only, exit0 valid /1 invalid /2 argument usage):
  python3 -B tools/metadata_check.py cases/valid-minimal.json
Reads at most1MiB+1. Rejects excessive depth before JSON parsing, duplicate keys,
nonfinite/unrepresentable numbers, NUL/unpaired Unicode surrogates, floating JSON
ID literals, schema shape/domain violations and semantic identity/reference/endpoint/
geometry errors. Uses this bundle's supported schema subset; NOT a general JSON
Schema implementation and no remote $schema fetching. It must be updated/reviewed
if schema features change. No external packages required. Synthetic invalid cases
are expected to exit1, not successful engine captures.

wire_rules.py contains executable clock/aggregate/phase rule examples used by tests,
not a binary parser or transport implementation. It accepts only already-validated
transfer tuples; a future decoder must validate individual entries before aggregation.
cases/expected.json records intended outcomes and explicitly synthetic provenance.
Independent strict schema compilation was checked with Ajv8.17.1 outside this bundle;
generic validators alone cannot enforce our lexical/semantic rules.

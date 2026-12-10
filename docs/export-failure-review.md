# WAV/CSV export failure review

2026-11-23; Linux sandbox; pinned Rust 1.100.0. Continued the pre-existing
uncommitted export draft and validated the completed changes locally.

## Reproduced failures and chosen contract

The committed WAV/CSV writers opened destinations directly, so an error after
opening could leave a truncated file. WAV length multiplication/casts and byte
rate arithmetic were unchecked. Restoring the old WAV writer under the new
invalid-rate regression reproduced success for zero Hz and replacement of the
existing output rather than rejection. Checked size/rate calculations now run
before opening output; arithmetic boundaries are tested without huge buffers.
True empty audio remains valid; zero or unrepresentable rates are rejected.

Both writers now share per-file publication: reserve a new same-directory file
with create_new, serialize, explicitly flush, close, then rename. A cleanup guard
attempts to remove the temporary on handled errors and Rust unwind. Files remain
unpublished if serialization, flush, permissions or rename report failure.
Existing regular-file basic permissions are copied; read-only and nonregular
(including symlink) destinations are rejected at preflight. New Unix files use
0600. Retry counts for temporary-name collisions are bounded at 64.

Review found an additional draft bug: a destination equal to the generated
temporary name could be renamed onto itself and then deleted by the cleanup
guard. A deterministic ticket sequence reproduced the missing output after
success. Candidates whose basenames equal the destination are now skipped,
including relative spellings; the regression verifies publication and cleanup.

WAV and CSV are independent exports, not one transaction. If WAV succeeds and
CSV fails, the WAV remains and the executable reports failure. Interruption still
skips exports entirely under the cooperative-shutdown policy.

## Test evidence

- WAV: fixed header/sample bytes, size and rate bounds, preservation on rejected
  input, one-byte writes, failures within header/payload, interrupted-write retry,
  and zero-progress WriteZero propagation.
- CSV: fixed header and formatted row bytes, three-byte writes, retry after
  Interrupted, disk-full-style injected failures and WriteZero in header/row.
- Publisher: injected buffered-write and flush failures, serialization failure
  with existing/absent output, unwind cleanup, successful replacement, rename
  failure after a target changes to a directory, temporary/destination collision,
  Unix permissions/read-only checks and symlink rejection.
- CLI/player integration: invalid destinations return failure with a path error;
  valid WAV remains when CSV fails; directory targets and missing-parent paths
  are not converted into partial exports. Existing successful output tests still
  pass. PTY output-error restoration and interruption preservation still pass.

Three debug and three release rounds of all CLI/player tests passed (51 tests per
round). Full workspace --locked --offline --all-targets passed in both profiles.
Player parity passed all nine CLI/null/paced runs; keys PTY passed control input,
normal exit, output failure and inline/worker Ctrl-C. Full script parity passed.
Audio parity passed 5,299,421 samples and 44 unchanged baseline renders before
the final temporary-name guard; that guard was then covered by the repeated
workspace/CLI/player tests and final player/PTY parity. Serialization bytes and
simulation arithmetic did not change with the guard. Local logs: /tmp/export-*.
No baselines, dependencies, physical devices, PRs or Actions were involved.

## Limits and compatibility

These are handled-error preservation guarantees in an ordinary trusted output
directory, not a filesystem security protocol. Metadata preflight and rename
are not one operation: concurrent writers/attackers can change paths between
them. No no-clobber or compare-and-swap contract is provided. A successful rename
uses platform filesystem semantics; Windows runtime behavior still needs CI.

There is no fsync of data or parent directory and no power-loss durability claim.
A process kill can leave temporary files. Cleanup is best effort if filesystem
removal itself fails. Rename replacement changes file identity: hard links keep
the old inode, and ownership/ACL/xattr metadata is not preserved by copying basic
permissions. Replacing a file requires write permission on its parent directory;
this differs from directly opening a writable file in a nonwritable directory.
Symlink/device exports previously accepted by direct file writes are now refused.

Disk-full/short-write/flush errors are injected deterministically at the Write
boundary rather than exhausting the sandbox disk. Actual device/filesystem
failure and close-time errors not exposed by Rust File remain outside coverage.
CSV still builds its text in memory; this is not an export-memory budget feature.

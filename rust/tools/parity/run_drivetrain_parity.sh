#!/usr/bin/env bash
# Drivetrain parity: the formulas inside `Vehicle`, `Transmission`, the clutch,
# the dynamometer, the starter motor and the drag constraint, against the
# original's classes, bit for bit.
#
#   ./run_drivetrain_parity.sh            compare, fail on any difference
#   ./run_drivetrain_parity.sh --record   rewrite the recorded fixture
#
# The table lives in `crates/engine-sim-core/tests/drivetrain_cases.rs` and both
# sides walk it in the same order (`drivetrain_reference.cpp` is the other half).
# Because the table is arithmetic rather than a simulation, the agreed values are
# recorded into `tools/parity/values/drivetrain.txt` and replayed by `cargo test`
# on any machine -- no `g++`, no oracle, no seconds. This script is what keeps
# that record honest: it is the only thing that can fail when the *original*
# changes, since the port is checked against the record in CI.
#
# Requires the reference core archive at $REF_CORE (default /tmp/refcore), which
# `run_parity.sh` stages; `stage_reference.sh` builds it on the first run.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUST_DIR="$(cd "$HERE/../.." && pwd)"
REF_CORE="${REF_CORE:-/tmp/refcore}"
WORK="${WORK:-/tmp/engine-sim-drivetrain-parity}"
RECORD=0
FIXTURE="$HERE/values/drivetrain.txt"

[ "${1:-}" = "--record" ] && RECORD=1

source "$HERE/oracle_maths.sh"

CARGO="${CARGO:-cargo}"
# The compiler, and the flags it needs: asked, not assumed. See `toolchain.sh`.
source "$HERE/toolchain.sh"

if [ ! -f "$REF_CORE/librefcore.a" ]; then
    echo "== building the reference core (first run only) =="
    "$HERE/stage_reference.sh"
fi

mkdir -p "$WORK"

echo "== building reference (C++) =="
gxx -std=c++14 -O2 -fpermissive -D__forceinline=inline \
    -include cmath -include cstdlib -include cstring \
    -I "$REF_CORE/include" \
    -I "$REF_CORE/dependencies/submodules/simple-2d-constraint-solver/include" \
    -I "$REF_CORE/dependencies/submodules/csv-io/include" \
    -Wl,--allow-multiple-definition \
    "$HERE/drivetrain_reference.cpp" "$REF_CORE/librefcore.a" \
    $(oracle_maths_libs "$RUST_DIR") \
    -o "$WORK/drivetrain_reference" \
    || { echo "FAIL: the reference did not build"; exit 1; }

oracle_maths_check "$WORK/drivetrain_reference"

echo "== building the port =="
(cd "$RUST_DIR" && "$CARGO" build --release --example drivetrain_dump >/dev/null)

echo "== running =="
"$WORK/drivetrain_reference" > "$WORK/cpp.txt"
"$RUST_DIR/target/release/examples/drivetrain_dump" > "$WORK/rust.txt"

CASES=$(cut -d, -f1,2 "$WORK/cpp.txt" | sort -u | wc -l | tr -d ' ')
VALUES=$(wc -l < "$WORK/cpp.txt" | tr -d ' ')

if ! diff -q "$WORK/cpp.txt" "$WORK/rust.txt" >/dev/null; then
    echo "FAIL: $(diff "$WORK/cpp.txt" "$WORK/rust.txt" | grep -c '^<') of $VALUES drivetrain values differ"
    diff "$WORK/cpp.txt" "$WORK/rust.txt" | head -20
    exit 1
fi

if [ "$RECORD" = "1" ]; then
    {
        echo "# Drivetrain parity fixture: $(date -u +%Y-%m-%dT%H:%M:%SZ) at $(git -C "$RUST_DIR" rev-parse --short HEAD)"
        echo "# <group>,<case>,<field>,<16 hex digits of the f64 bit pattern>"
        echo "# recorded by tools/parity/run_drivetrain_parity.sh --record from the"
        echo "# original's classes; replayed by crates/engine-sim-core/tests/drivetrain_parity.rs"
        cat "$WORK/cpp.txt"
    } > "$FIXTURE"
    echo "RECORDED: $VALUES values, $CASES cases -> ${FIXTURE#"$RUST_DIR/../"}"
else
    echo "PASS: $VALUES drivetrain values over $CASES cases are bit-identical to the original"
fi

rm -rf "$WORK"

#!/usr/bin/env bash
# The maths gate: one implementation, one set of bits, on both sides.
#
# The port calls `engine-sim-maths`; the oracle is linked against the archive
# built from the same crate (`oracle_maths.sh`), so the two are supposed to be
# the same code. This checks that they are, over 1 250 000 arguments -- the
# domains the engine actually uses, generated identically on both sides by a
# SplitMix64 written out in each.
#
# It exists because "we linked the same library" is a claim about a link line,
# and link lines are edited by people in a hurry. Two things could go wrong
# without it: a translation unit compiled without `-fno-builtin-sincos` (GCC
# fuses sin and cos at -O2, and glibc's fused call would slip through), or a
# build that quietly resolves `sin` from the platform after all.
#
#   ./run_maths_parity.sh
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUST_DIR="$(cd "$HERE/../.." && pwd)"
WORK="${WORK:-/tmp/engine-sim-maths-parity}"

source "$HERE/oracle_maths.sh"

CARGO="${CARGO:-cargo}"
# The compiler, and the flags it needs: asked, not assumed. See `toolchain.sh`.
source "$HERE/toolchain.sh"

mkdir -p "$WORK"

echo "== building the archive the oracle uses =="
ARCHIVE="$(oracle_maths_archive "$RUST_DIR")" || exit 1

echo "== building the oracle's side =="
gxx -std=c++17 -O2 "$HERE/maths_reference.cpp" \
    "$ARCHIVE" -lpthread -ldl -lm \
    -o "$WORK/maths_reference" || exit 1

oracle_maths_check "$WORK/maths_reference" || exit 1

echo "== building the port's side =="
(cd "$RUST_DIR" && "$CARGO" build --release --quiet -p engine-sim-maths --example maths_bits) || exit 1

echo "== comparing =="
"$WORK/maths_reference" > "$WORK/cpp.txt"
"$RUST_DIR/target/release/examples/maths_bits" > "$WORK/rust.txt"

lines=$(wc -l < "$WORK/cpp.txt")
if diff -q "$WORK/cpp.txt" "$WORK/rust.txt" > /dev/null; then
    echo "PASS: $lines arguments, every bit identical (f64 and f32, 7 functions)"
    exit 0
fi

echo "FAIL: $(diff "$WORK/cpp.txt" "$WORK/rust.txt" | grep -c '^<') of $lines arguments differ"
diff "$WORK/cpp.txt" "$WORK/rust.txt" | head -10
exit 1

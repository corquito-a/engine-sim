#!/bin/sh
# The pow gate: the Rust port against the C original it was ported from.
#
# The question is not "is pow accurate" -- upstream has measured that, and the
# unit tests pin it -- but "did the port reproduce the algorithm exactly". Only a
# bit-for-bit comparison over arguments the engine produces can answer that, so
# this builds `rust/tools/parity/arm-pow/pow.c` (the vendored original, v26.07),
# feeds the same arguments through both, and diffs.
#
#   -ffp-contract=off is not optional: the Rust port emits no fused multiply-add,
#   and if the C contracted an expression into one the two would disagree on
#   arguments where the fusing matters, which would look like a porting bug.
#   -DHAVE_FAST_FMA=0 -DHAVE_FAST_ROUND=0 pins the same non-FMA / non-intrinsic
#   branches the Rust port implements, even if the host <math.h> defines
#   FP_FAST_FMA or the build runs on aarch64.
#
# Usage: rust/tools/parity/run_pow_parity.sh [count]   (default 1 000 000)
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../../.." && pwd)
count=${1:-1000000}
arm="$root/rust/tools/parity/arm-pow"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cc=${CC:-gcc}

echo "building the C original ($cc)"
"$cc" -O2 -ffp-contract=off -fno-builtin -DHAVE_FAST_FMA=0 -DHAVE_FAST_ROUND=0 -I "$arm" \
    "$arm/ref_pow.c" "$arm/pow.c" "$arm/pow_log_data.c" "$arm/exp_data.c" \
    "$arm/math_err.c" -lm -o "$work/ref_pow"

echo "generating arguments"
python3 "$arm/gen_pow_args.py" "$count" > "$work/args.txt"

echo "running the C original"
"$work/ref_pow" < "$work/args.txt" > "$work/out_c.txt"

echo "running the Rust port"
( cd "$root/rust" && cargo run --offline --release -q -p engine-sim-maths \
    --example pow_bits < "$work/args.txt" > "$work/out_rust.txt" )

lines=$(wc -l < "$work/args.txt" | tr -d ' ')
if ! cmp -s "$work/out_c.txt" "$work/out_rust.txt"; then
    echo "FAIL: pow differs from the C original"
    paste -d' ' "$work/args.txt" "$work/out_c.txt" "$work/out_rust.txt" |
        awk '$3 != $4 { print "  x=" $1 " y=" $2 "  C=" $3 "  Rust=" $(NF); n++ }
             END { print "  " n " of '"$lines"' arguments differ" }' |
        head -20
    exit 1
fi

echo "PASS: $lines arguments, bit-identical to the C original"

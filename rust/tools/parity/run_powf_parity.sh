#!/bin/sh
# The powf gate: the Rust port against the C original it was ported from.
#
# The question is not "is powf accurate" -- upstream has measured that, and the
# unit tests pin it -- but "did the port reproduce the algorithm exactly". Only a
# bit-for-bit comparison over arguments the engine produces can answer that, so
# this builds `rust/tools/parity/arm-powf/powf.c` (the vendored original, v26.07),
# feeds the same arguments through both, and diffs.
#
#   -ffp-contract=off is not optional: the Rust port emits no fused multiply-add,
#   and if the C contracted an expression into one the two would disagree on
#   arguments where the fusing matters, which would look like a porting bug.
#   -DHAVE_FAST_FMA=0 -DHAVE_FAST_ROUND=0 pins the same non-FMA / non-intrinsic
#   branches the Rust port implements, even if the host <math.h> defines
#   FP_FAST_FMA or the build runs on aarch64.
#
# `math_errf.c` is the f32 half of the error handling; `exp2f_data.c` carries the
# tables that `powf.c` shares with `exp2f`.
#
# Usage: rust/tools/parity/run_powf_parity.sh [count]   (default 1 000 000)
set -eu

root=$(CDPATH= cd -- "$(dirname -- "$0")/../../.." && pwd)
count=${1:-1000000}
arm="$root/rust/tools/parity/arm-powf"
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

cc=${CC:-gcc}

echo "building the C original ($cc)"
"$cc" -O2 -ffp-contract=off -fno-builtin -DHAVE_FAST_FMA=0 -DHAVE_FAST_ROUND=0 \
    -I "$arm" -I "$root/rust/tools/parity/arm-pow" \
    "$arm/ref_powf.c" "$arm/powf.c" "$arm/powf_log2_data.c" "$arm/exp2f_data.c" \
    "$arm/math_errf.c" -lm -o "$work/ref_powf"

echo "generating arguments"
python3 "$arm/gen_powf_args.py" "$count" > "$work/args.txt"

echo "running the C original"
"$work/ref_powf" < "$work/args.txt" > "$work/out_c.txt"

echo "running the Rust port"
( cd "$root/rust" && cargo run --offline --release -q -p engine-sim-maths \
    --example powf_bits < "$work/args.txt" > "$work/out_rust.txt" )

lines=$(wc -l < "$work/args.txt" | tr -d ' ')
if ! cmp -s "$work/out_c.txt" "$work/out_rust.txt"; then
    echo "FAIL: powf differs from the C original"
    paste -d' ' "$work/args.txt" "$work/out_c.txt" "$work/out_rust.txt" |
        awk '$3 != $4 { print "  x=" $1 " y=" $2 "  C=" $3 "  Rust=" $4; n++ }
             END { print "  " n " of '"$lines"' arguments differ" }' |
        head -20
    exit 1
fi

echo "PASS: $lines arguments, bit-identical to the C original"

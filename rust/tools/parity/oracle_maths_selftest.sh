#!/usr/bin/env bash
# Proves that `oracle_maths_check` is worth running: it builds binaries that
# must be rejected, and one that must be accepted, and fails if the check
# disagrees.
#
#   ./oracle_maths_selftest.sh
#
# The check is the only thing standing between "the oracle and the port share
# one set of maths" and two libraries with different bits in them, and it is
# three lines of `nm` and `objdump`: exactly the kind of harness that keeps
# printing PASS after it stops looking. Both of its halves have gone wrong here
# once already -- the first half because `nm | grep -q` died of SIGPIPE under
# `set -o pipefail`, so the *match* was what made it fail; the second because a
# plt call was reported for a binary that had none, and the real thing went
# unnoticed behind it.
#
# Three cases:
#
#   unlinked     a program that calls `std::sin` and nothing else. The binary
#                has no `sin` of its own, so the first half must reject it.
#   shim + tan   a program that defines `sin` itself and calls `std::tan` at
#                run time. `nm` finds a `T sin`, so only the plt half can catch
#                it, which is the half that was wrong.
#   archive      the same program linked against the archive, with the flags
#                every harness uses. This one must pass -- a check that rejects
#                everything is not a check either.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
source "$HERE/oracle_maths.sh"

RUST_DIR="$(cd "$HERE/../.." && pwd)"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/oracle-matselftest.XXXXXX")"
trap 'rm -rf "$WORK"' EXIT

failures=0

expect() {
    local what="$1" binary="$2" want="$3"
    local got="pass"

    if ! oracle_maths_check "$binary" 2>"$WORK/stderr"; then
        got="fail"
    fi

    if [ "$got" = "$want" ]; then
        echo "ok   $what: $got"
    else
        echo "FAIL: $what: expected $want, the check said $got" >&2
        sed 's/^/       /' "$WORK/stderr" >&2
        failures=$((failures + 1))
    fi
}

cat >"$WORK/unlinked.cpp" <<'EOF'
#include <cmath>
#include <cstdio>
int main(int argc, char **argv) {
    std::printf("%f\n", std::sin(argc * 0.5));
    return 0;
}
EOF
g++ -O2 "${ORACLE_MATHS_FLAGS[@]}" "$WORK/unlinked.cpp" -o "$WORK/unlinked" -lm
expect "a program with no archive" "$WORK/unlinked" fail

cat >"$WORK/shim.cpp" <<'EOF'
#include <cmath>
#include <cstdio>
// Defines the symbol the first half looks for, so only the plt half is left;
// `std::tan` still goes through the platform.
extern "C" double sin(double x) { return x - x * x * x / 6.0; }
extern "C" double platform_tan(double x) { return std::tan(x); }
int main(int argc, char **argv) {
    std::printf("%f\n", platform_tan(argc * 0.5) + sin(0.25));
    return 0;
}
EOF
g++ -O2 "${ORACLE_MATHS_FLAGS[@]}" "$WORK/shim.cpp" -o "$WORK/shim" -lm
expect "a program with its own sin and the platform's tan" "$WORK/shim" fail

cat >"$WORK/linked.cpp" <<'EOF'
#include <cmath>
#include <cstdio>
int main(int argc, char **argv) {
    const double x = argc * 0.5;
    std::printf("%f\n", std::sin(x) + std::cos(x) + std::pow(x, 1.5) + std::tanh(x));
    return 0;
}
EOF
if libs="$(oracle_maths_libs "$RUST_DIR")"; then
    g++ -O2 "${ORACLE_MATHS_FLAGS[@]}" "$WORK/linked.cpp" -o "$WORK/linked" $libs
    expect "a program linked against the archive" "$WORK/linked" pass
else
    echo "skip the archive case: engine-sim-maths could not be built"
fi

if [ "$failures" -ne 0 ]; then
    echo "FAILED: $failures case(s)" >&2
    exit 1
fi

echo "PASS: oracle_maths_check rejects what it should and accepts what it should"

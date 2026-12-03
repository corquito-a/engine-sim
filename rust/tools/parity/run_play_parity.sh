#!/usr/bin/env bash
# The PLAY gate: the player and the CLI are two front ends on one runner, and
# they have to agree to the byte.
#
#   engine-sim-play --null-device --seconds 2 --wav play.wav <script>
#   engine-sim-cli               --seconds 2 --wav cli.wav  <script>
#
# The audio path has one definition (`engine_sim_cli::{build, simulate}`); the
# player differs only in where the samples go. This gate is what keeps that true:
# if the device side ever starts changing a sample -- a different throttle, an
# extra block, a dropped tail -- two wave files differ and it says so.
#
# Three scripts, two seconds each, and three runs per script:
#
#   null    the null sink, rendering as fast as the loop will go;
#   paced   the same sink on a real-time clock (`--pacing`), which must produce
#           the *same bytes*: pacing decides when a block is handed on, never
#           what is in it, and a late block is counted rather than lost;
#   cli     the reference file.
#
# `--pacing` also has to print its report -- the line's *existence* is checked,
# never its numbers, because a real-time factor on a shared runner is a
# description of the runner and not of the port.
#
#   ./run_play_parity.sh [--keep]
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUST_DIR="$(cd "$HERE/../.." && pwd)"
REPO_ROOT="$(cd "$RUST_DIR/.." && pwd)"
WORK="${WORK:-/tmp/engine-sim-play-parity}"

CARGO="${CARGO:-cargo}"
# The compiler, and the flags it needs: asked, not assumed. See `toolchain.sh`.
source "$HERE/toolchain.sh"

KEEP=0

while [ $# -gt 0 ]; do
    case "$1" in
        --keep) KEEP=1; shift ;;
        --help|-h)
            sed -n '2,30p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
            exit 0 ;;
        *) echo "unknown argument '$1'" >&2; exit 2 ;;
    esac
done

SECONDS_TO_RENDER="${PLAY_SECONDS:-2}"

SCRIPTS=(
    "assets/main.mr"
    "rust/tools/parity/engines/engines_atg-video-1_01_honda_trx520.mr"
    "rust/tools/parity/engines/engines_atg-video-2_09_radial_9.mr"
)

mkdir -p "$WORK"

echo "== building the two front ends =="
( cd "$RUST_DIR" && "$CARGO" build --release --locked \
    -p engine-sim-cli -p engine-sim-play )

CLI="$RUST_DIR/target/release/engine-sim-cli"
PLAY="$RUST_DIR/target/release/engine-sim-play"

for binary in "$CLI" "$PLAY"; do
    if [ ! -x "$binary" ]; then
        echo "FAIL: $binary is missing after the build" >&2
        exit 1
    fi
done

# The repository root, not `rust/`: the scripts name their impulse responses
# through the search paths, and a gate that only passes from one directory is not
# a gate.
cd "$REPO_ROOT"

FAILURES=0
RUNS=0

sha() {
    sha256sum "$1" | cut -d' ' -f1
}

# `same <label> <a> <b>`: the two files are the claim under test.
same() {
    local label="$1" left="$2" right="$3"

    if cmp -s "$left" "$right"; then
        printf '   %s: identical, %s bytes, sha256 %s\n' \
            "$label" "$(wc -c < "$left" | tr -d ' ')" "$(sha "$left" | cut -c1-16)"
        return 0
    fi

    echo "FAIL: $label differs"
    echo "      $(wc -c < "$left" | tr -d ' ') bytes vs $(wc -c < "$right" | tr -d ' ') bytes"
    cmp -l "$left" "$right" 2>/dev/null | head -3 | sed 's/^/      /' || true
    FAILURES=$((FAILURES + 1))
}

for script in "${SCRIPTS[@]}"; do
    name="$(echo "$script" | sed 's|.*/||; s|\.mr$||')"
    echo "== $name, $SECONDS_TO_RENDER s of engine time =="

    "$CLI" --quiet --seconds "$SECONDS_TO_RENDER" \
        --wav "$WORK/$name.cli.wav" "$script" \
        || { echo "FAIL: the CLI could not render $script"; FAILURES=$((FAILURES + 1)); continue; }

    "$PLAY" --null-device --quiet --seconds "$SECONDS_TO_RENDER" \
        --wav "$WORK/$name.null.wav" "$script" \
        || { echo "FAIL: the player's null device could not render $script"; FAILURES=$((FAILURES + 1)); continue; }

    "$PLAY" --pacing --quiet --seconds "$SECONDS_TO_RENDER" \
        --wav "$WORK/$name.paced.wav" "$script" \
        2> "$WORK/$name.paced.err" \
        || { echo "FAIL: the player's paced run could not render $script"; FAILURES=$((FAILURES + 1)); continue; }

    RUNS=$((RUNS + 3))

    same "null vs cli" "$WORK/$name.cli.wav" "$WORK/$name.null.wav"
    same "paced vs cli" "$WORK/$name.cli.wav" "$WORK/$name.paced.wav"

    # Reported, never asserted: the numbers are the runner's, the line is the
    # contract. A `--pacing` run that said nothing would be indistinguishable
    # from a `--null-device` one with a sleep in it.
    if grep -q '^pacing,' "$WORK/$name.paced.err"; then
        echo "   pacing: $(grep '^pacing,' "$WORK/$name.paced.err")"
    else
        echo "FAIL: --pacing printed no report for $name"
        FAILURES=$((FAILURES + 1))
    fi
done

echo "== $RUNS runs (${#SCRIPTS[@]} scripts x {cli, null, paced}) =="

if [ "$FAILURES" -ne 0 ]; then
    echo "FAIL: $FAILURES comparison(s) differ"
    exit 1
fi

echo "PASS: the player and the CLI write the same bytes"

[ "$KEEP" -eq 1 ] || rm -rf "$WORK"

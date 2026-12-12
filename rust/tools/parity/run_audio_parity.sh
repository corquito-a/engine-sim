#!/usr/bin/env bash
# Audio parity: the sample stream the application plays, bit for bit.
#
#   ./run_audio_parity.sh [--keep]
#   ./run_audio_parity.sh --record --reason "why the sound may change"
#
# The scripts are driven the way the application drives them -- a frame is a
# sixtieth of a second of engine time, not one simulation step -- because that is
# the pacing the synthesizer sees at playback: ~735 input samples arrive per
# frame, so `renderAudio` works on whole blocks and the audio is what a player
# hears rather than a trickle of it. Three ways, on thirteen engines:
#
#   pull    wide open from the first frame, the starter held for a second and
#           released: the engine catches and runs up against its own inertia.
#   ladder  the dynamometer holds eight speeds from the script's idle to its
#           limiter, a quarter of a second at each: the whole speed range the
#           calibration curves are read across, without leaving it to the
#           engine to get there.
#   decay   wide open to the limiter, then the throttle is lifted and the engine
#           coasts back down through every region in reverse, under closed
#           throttle: the overrun path a coasting car spends its time in.
#
# Each of the 51 renders is compared three ways:
#
#   1. the port against the reference, line for line -- the whole trace, not only
#      its audio, because a change that alters the sound usually alters what led
#      to it and the first differing line says more than a hash does;
#   2. the port's samples against `audio_baseline.txt`, one sha256 per render,
#      which is what catches a change that moves the sound on one side only or on
#      both sides at once;
#   3. per-second sha256s, so a failure names the second of audio that moved.
#
# The baseline is only rewritten by `--record`, and `--record` refuses to run
# without `--reason`: every item 4 change promises not to touch a single sample,
# so a refresh has to say why the sound is allowed to change.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUST_DIR="$(cd "$HERE/../.." && pwd)"
REPO_ROOT="$(cd "$RUST_DIR/.." && pwd)"
WORK="${WORK:-/tmp/engine-sim-audio-parity}"
BASELINE="${AUDIO_BASELINE:-$HERE/audio_baseline.txt}"

RECORD=0
KEEP=0
REASON=""

while [ $# -gt 0 ]; do
    case "$1" in
        --record) RECORD=1; shift ;;
        --reason) REASON="${2:-}"; shift 2 ;;
        --keep) KEEP=1; shift ;;
        --help|-h)
            sed -n '2,40p' "${BASH_SOURCE[0]}" | sed 's/^# \{0,1\}//'
            exit 0 ;;
        *) echo "unknown argument '$1'" >&2; exit 2 ;;
    esac
done

if [ "$RECORD" -eq 1 ] && [ -z "$REASON" ]; then
    echo "FAIL: --record needs --reason \"why the sound may change\"" >&2
    echo "      the baseline is the promise that no sample moved; refreshing it" >&2
    echo "      silently would make every later gate agree with the mistake" >&2
    exit 2
fi

source "$HERE/oracle_maths.sh"

SCRIPT_TRACE="$RUST_DIR/target/release/examples/script_trace"
IR_DUMP="$RUST_DIR/target/release/examples/ir_dump"
GRAPH_DUMP="$RUST_DIR/target/release/examples/graph_dump"

for binary in "$SCRIPT_TRACE" "$IR_DUMP" "$GRAPH_DUMP"; do
    if [ ! -x "$binary" ]; then
        echo "missing $binary -- build the port's examples first:" >&2
        echo "  (cd $RUST_DIR && cargo build --release --examples)" >&2
        exit 2
    fi
done

mkdir -p "$WORK"

# A stale oracle is worse than none: an archive left behind by a failed build
# links the platform's `sin` and agrees with the port everywhere except the last
# bits, which is exactly the class of difference this gate exists to see. So the
# binary has to prove it resolves its maths through `engine-sim-maths`.
if [ ! -x "$WORK/script_reference" ] \
        || ! oracle_maths_check "$WORK/script_reference" > /dev/null 2>&1; then
    WORK="$WORK" bash "$HERE/build_script_reference.sh" > "$WORK/build.log" 2>&1 \
        || { echo "FAIL: the oracle did not build"; tail -20 "$WORK/build.log"; exit 1; }
fi

oracle_maths_check "$WORK/script_reference" || exit 1

# A frame is a sixtieth of a second of engine time, the application's own frame.
# The count is exact and identical on both sides, so the drive schedule ("lift
# after 1.5 s") lands on the same frame in the port and in the reference.
FRAME_SECONDS=0.016666666666666666
PULL_FRAMES=120          # 2.0 s
DECAY_FRAMES=120         # 2.0 s
DECAY_LIFT_SECONDS=1.5   # 1.5 s wide open, 0.5 s coasting
LADDER_FRAMES=30         # 0.5 s at each speed: long enough for the filters and
                         # the impulse response to be at rest at that speed
LADDER_POINTS=8
TOPOLOGY_PULL_FRAMES=60  # 1.0 s pull for topologies omitted from the 3-mode sweep

ENGINES=(
    atg-video-1_01_honda_trx520
    atg-video-1_02_kohler_ch750
    atg-video-1_03_harley_davidson_shovelhead
    atg-video-1_04_hayabusa
    atg-video-1_05_honda_vtec
    atg-video-1_06_subaru_ej25
    atg-video-1_07_audi_i5
    atg-video-1_08_radial_5
    atg-video-2_01_subaru_ej25_eh
    atg-video-2_04_60_degree_v6
    atg-video-2_08_ferrari_f136_v8
    atg-video-2_09_radial_9
    atg-video-2_11_merlin_v12
)

# Distinct layouts and remaining standalone assets verified with a 1 s
# wide-open pull so audio parity spans all 25 repository engines.
TOPOLOGY_PULL_ENGINES=(
    atg-video-2_02_subaru_ej25_uh
    atg-video-2_03_2jz
    atg-video-2_05_odd_fire_v6
    atg-video-2_06_even_fire_v6
    atg-video-2_07_gm_ls
    atg-video-2_10_lfa_v10
    atg-video-2_12_ferrari_412_t2
    audi_i5
    bmw_M52B28
    chevrolet_chev_truck_454
    chevrolet_engine_03_for_e1
    kohler_kohler_ch750
)

# The repository root, not `rust/`: the impulse-response paths the scripts name
# are resolved through the search paths these harnesses share, and from the root
# both sides print them the same way. CI starts in `rust/`, a gate that only
# passes from one directory is not a gate.
cd "$REPO_ROOT"

# Engines whose samples the *reference* does not reproduce yet.
# `atg-video-1_02_kohler_ch750` closed when `governor` wired into `engine-sim-script`.
KNOWN_PARITY_GAPS=()

is_known_gap() {
    local engine="$1" gap

    for gap in ${KNOWN_PARITY_GAPS[@]+"${KNOWN_PARITY_GAPS[@]}"}; do
        [ "$gap" = "$engine" ] && return 0
    done

    return 1
}

RESULTS="$WORK/results.txt"
: > "$RESULTS"

# `PARITY_ENGINES` narrows the matrix while debugging; the gate always runs all
# thirteen plus the 1 s topology pull engines, and the baseline covers them all.
if [ -n "${PARITY_ENGINES:-}" ]; then
    read -ra ENGINES <<< "$PARITY_ENGINES"
    TOPOLOGY_PULL_ENGINES=()
fi

FAILURES=0
RUNS=0
SAMPLES=0

# `render <engine> <mode> <label> <frames> [VAR=value...]` runs one render both
# ways and compares the traces. The traces are kept: they are the evidence, and
# the hashes are taken from them afterwards.
render() {
    local engine="$1" mode="$2" label="$3" frames="$4"
    shift 4

    local port="$WORK/$engine.$mode.$label.port"
    local reference="$WORK/$engine.$mode.$label.ref"
    local wrapper="$HERE/engines/engines_$engine.mr"

    env PARITY_FRAME_SECONDS="$FRAME_SECONDS" PARITY_STEPS="$frames" \
        PARITY_THROTTLE=1 PARITY_IGNITION=1 PARITY_STARTER_SECONDS=1 "$@" \
        "$SCRIPT_TRACE" "$wrapper" > "$port" 2> "$port.err" \
        || { echo "FAIL: the port could not render $engine $mode ($label)";
             head -3 "$port.err"; FAILURES=$((FAILURES + 1)); return 1; }

    env PARITY_FRAME_SECONDS="$FRAME_SECONDS" PARITY_STEPS="$frames" \
        PARITY_THROTTLE=1 PARITY_IGNITION=1 PARITY_STARTER_SECONDS=1 "$@" \
        "$WORK/script_reference" --run "$wrapper" "$WORK/$engine.ir" "$frames" \
            > "$reference" 2> "$reference.err" \
        || { echo "FAIL: the reference could not render $engine $mode ($label)";
             head -3 "$reference.err"; FAILURES=$((FAILURES + 1)); return 1; }

    RUNS=$((RUNS + 1))

    if ! diff -q "$reference" "$port" > /dev/null; then
        local differing
        differing=$(diff "$reference" "$port" | grep -c '^<')
        echo "   $engine $mode ($label): $differing rows differ, the first:"
        diff "$reference" "$port" | head -4 | sed 's/^/     /'
        ENGINE_DIVERGED=$((ENGINE_DIVERGED + 1))
    fi

    return 0
}

# The speed ladder's points: the script's own dynamometer range, eight ways.
# `dyno_min_speed` and `dyno_max_speed` are radians per second in the header.
ladder_points() {
    local engine="$1"
    local header="$WORK/$engine.engine"
    "$GRAPH_DUMP" --engine "$HERE/engines/engines_$engine.mr" > "$header" 2>/dev/null

    local min max
    min=$(awk -F, '$2 == "dyno_min_speed" { print $3 }' "$header")
    max=$(awk -F, '$2 == "dyno_max_speed" { print $3 }' "$header")

    python3 - "$min" "$max" "$LADDER_POINTS" <<'PY'
import struct
import sys

def value(bits):
    return struct.unpack(">d", bytes.fromhex(bits))[0]

low, high = value(sys.argv[1]), value(sys.argv[2])
count = int(sys.argv[3])

for index in range(count):
    rpm = (low + (high - low) * index / (count - 1)) * 60.0 / (2.0 * 3.141592653589793)
    print("%.10f" % rpm)
PY
}

echo "== 13 engines, three drives, $FRAME_SECONDS s frames on both sides =="

for engine in "${ENGINES[@]}"; do
    "$IR_DUMP" "$HERE/engines/engines_$engine.mr" > "$WORK/$engine.ir" 2>/dev/null \
        || { echo "FAIL: the port could not dump the IR of $engine"; FAILURES=$((FAILURES + 1)); continue; }

    renders=0
    ENGINE_DIVERGED=0

    render "$engine" pull pull "$PULL_FRAMES" && renders=$((renders + 1))
    render "$engine" decay decay "$DECAY_FRAMES" PARITY_LIFT_SECONDS="$DECAY_LIFT_SECONDS" \
        && renders=$((renders + 1))

    ladder_files=()
    index=0
    while read -r rpm; do
        if render "$engine" ladder "ladder$index" "$LADDER_FRAMES" PARITY_DYNO_RPM="$rpm"; then
            ladder_files+=("$WORK/$engine.ladder.ladder$index.port")
        fi
        index=$((index + 1))
    done < <(ladder_points "$engine")

    if [ "${#ladder_files[@]}" -eq "$LADDER_POINTS" ]; then
        renders=$((renders + 1))
    else
        echo "FAIL: $engine rendered ${#ladder_files[@]} of $LADDER_POINTS ladder points"
        FAILURES=$((FAILURES + 1))
    fi

    # One row per render: the counter, then the whole-stream hash and the
    # per-second hashes. The ladder's eight renders are one stream in speed order.
    for mode in pull decay; do
        trace="$WORK/$engine.$mode.$mode.port"
        [ -f "$trace" ] || continue
        hashes=$(python3 "$HERE/audio_hash.py" "$trace")
        printf '%s\t%s\t%s\n' "$engine" "$mode" "$hashes" >> "$RESULTS"
        SAMPLES=$((SAMPLES + $(echo "$hashes" | cut -d' ' -f1)))
    done

    if [ "${#ladder_files[@]}" -eq "$LADDER_POINTS" ]; then
        hashes=$(python3 "$HERE/audio_hash.py" "${ladder_files[@]}")
        printf '%s\t%s\t%s\n' "$engine" ladder "$hashes" >> "$RESULTS"
        SAMPLES=$((SAMPLES + $(echo "$hashes" | cut -d' ' -f1)))
    fi

    # The verdict for this engine: a divergence is only allowed if the engine is
    # a known gap, and a known gap that has closed is a failure of this list
    # rather than a success.
    if [ "$ENGINE_DIVERGED" -ne 0 ] && ! is_known_gap "$engine"; then
        echo "FAIL: $engine differs from the reference in $ENGINE_DIVERGED of $renders drives"
        FAILURES=$((FAILURES + 1))
    elif [ "$ENGINE_DIVERGED" -eq 0 ] && is_known_gap "$engine"; then
        echo "FAIL: $engine is a known gap but matches the reference now;"
        echo "      take it out of KNOWN_PARITY_GAPS in this script"
        FAILURES=$((FAILURES + 1))
    elif [ "$ENGINE_DIVERGED" -ne 0 ]; then
        echo "-- $engine: $renders of 3 drives rendered; $ENGINE_DIVERGED of its runs differ"
        echo "--   from the reference (known gap, docs/plan-item4.md 2.3)"
    else
        echo "-- $engine: $renders of 3 drives in step"
    fi

    [ "$KEEP" -eq 1 ] || rm -f "$WORK/$engine".pull.* "$WORK/$engine".decay.* "$WORK/$engine".ladder.*
done

for engine in ${TOPOLOGY_PULL_ENGINES[@]+"${TOPOLOGY_PULL_ENGINES[@]}"}; do
    "$IR_DUMP" "$HERE/engines/engines_$engine.mr" > "$WORK/$engine.ir" 2>/dev/null \
        || { echo "FAIL: the port could not dump the IR of $engine"; FAILURES=$((FAILURES + 1)); continue; }

    ENGINE_DIVERGED=0
    if render "$engine" pull pull "$TOPOLOGY_PULL_FRAMES"; then
        trace="$WORK/$engine.pull.pull.port"
        hashes=$(python3 "$HERE/audio_hash.py" "$trace")
        printf '%s\t%s\t%s\n' "$engine" pull "$hashes" >> "$RESULTS"
        SAMPLES=$((SAMPLES + $(echo "$hashes" | cut -d' ' -f1)))
    else
        [ "$KEEP" -eq 1 ] || rm -f "$WORK/$engine".pull.*
        continue
    fi

    if [ "$ENGINE_DIVERGED" -ne 0 ]; then
        echo "FAIL: $engine differs from the reference on 1 s pull"
        FAILURES=$((FAILURES + 1))
    else
        echo "-- $engine: 1 s pull in step"
    fi

    [ "$KEEP" -eq 1 ] || rm -f "$WORK/$engine".pull.*
done

echo "== $RUNS runs (${#ENGINES[@]} engines x {pull, decay, 8-point ladder} + ${#TOPOLOGY_PULL_ENGINES[@]} x 1s pull) =="
echo "== ${#KNOWN_PARITY_GAPS[@]} known reference gap(s): ${KNOWN_PARITY_GAPS[*]:-none} =="
echo "== $SAMPLES samples across the matrix =="

# Both halves report before either fails: a divergence from the reference and a
# moved sample are different claims, and a gate that stops at the first one hides
# the second until the first is fixed.
status=0

if [ "$FAILURES" -ne 0 ]; then
    echo "FAIL: $FAILURES render(s) differ between the port and the reference"
    status=1
else
    echo "PASS: every render matches the reference, row for row"
fi

if [ "$RECORD" -eq 1 ]; then
    python3 "$HERE/audio_baseline.py" record "$RESULTS" "$BASELINE" \
        --reason "$REASON" --sha "$(git -C "$REPO_ROOT" rev-parse --short HEAD 2>/dev/null || echo '(no git)')"
    echo "== the baseline has been rewritten: commit it with the reason above =="
elif [ ! -f "$BASELINE" ]; then
    echo "FAIL: $BASELINE does not exist; record it first with" >&2
    echo "      ./run_audio_parity.sh --record --reason \"...\"" >&2
    status=1
elif ! python3 "$HERE/audio_baseline.py" check "$RESULTS" "$BASELINE" \
        ${PARITY_ENGINES:+--subset}; then
    status=1
fi

[ "$KEEP" -eq 1 ] || rm -rf "$WORK"

exit "$status"

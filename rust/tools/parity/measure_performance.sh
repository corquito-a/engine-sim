#!/usr/bin/env bash
# Real-time factor: how much audio the port renders per second of wall clock,
# next to the original asking the same question.
#
#   ./measure_performance.sh [--seconds 2]
#
# The parity gates say the two render the same samples; this says whether either
# can render them as fast as they are played. Per asset it runs
#
#   · the port through `engine-sim-cli`, which is the application's frame loop
#     (`start_frame`/`simulate_step`/`end_frame`, then a synthesizer block and
#     `read_audio_output`), quiet, with no WAV file written;
#   · the original through `script_reference --bench`, which is the same loop with
#     every `emit` taken out of `traceFrames` -- no formatting, no output, so the
#     number is the simulation and the synthesizer, not `printf`.
#
# Both stop by the same rule (the CLI's: once `seconds * 44100` samples exist, or
# four times the frames), so they render the same audio. Real-time factor is
# audio seconds over wall seconds; 1.0 means exactly as fast as it plays.
#
# This is a measurement, not a benchmark: it fails only below `PERF_FLOOR` (a
# three-or-more-times regression), because a shared machine's wall clock is not
# something a gate should be strict about.
#
# The table it prints is also written as a TSV, one row per asset, under
# `tools/parity/perf/<git-sha>.tsv` (`PERF_TAG` overrides the name, `PERF_DIR`
# the directory). That is the record every later step quotes: the before numbers
# are the file recorded at the commit before the change, the after numbers the
# file recorded at the commit after it, and the plan carries both.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUST_DIR="$(cd "$HERE/../.." && pwd)"
REPO_ROOT="$(cd "$RUST_DIR/.." && pwd)"
WORK="${WORK:-/tmp/engine-sim-performance}"

# The compiler, and the flags it needs: asked, not assumed. See `toolchain.sh`.
source "$HERE/toolchain.sh"
PERF_DIR="${PERF_DIR:-$HERE/perf}"

SECONDS_TO_RENDER="${PERF_SECONDS:-2}"
PERF_FLOOR="${PERF_FLOOR:-0.25}"
# One run per asset swings about 10% on a shared machine, which is wider than any
# change steps 3-6 are expected to make. `PERF_REPEAT` runs each asset that many
# times and keeps the best: a minimum is the estimator that survives a noisy
# neighbour, and it is written into the file so nobody has to guess what the
# number means.
PERF_REPEAT="${PERF_REPEAT:-1}"

while [ $# -gt 0 ]; do
    case "$1" in
        --seconds) SECONDS_TO_RENDER="$2"; shift 2 ;;
        *) echo "unknown argument '$1'" >&2; exit 2 ;;
    esac
done

FRAMES=$(( SECONDS_TO_RENDER * 60 ))

echo "== building =="
# `--bins` as well as `--examples`: `--examples` on its own selects the example
# targets *only*, so `engine-sim-cli` is not built and every port row below
# measures a missing binary as zero milliseconds. That is silent -- the table
# then says "2000 x real time" and passes -- so the check that follows is not
# decoration.
cargo build --release --manifest-path "$RUST_DIR/Cargo.toml" -p engine-sim-cli -p engine-sim-script \
    --bins --examples --quiet
CLI="$RUST_DIR/target/release/engine-sim-cli"
IR_DUMP="$RUST_DIR/target/release/examples/ir_dump"

if [ ! -x "$CLI" ] || [ ! -x "$IR_DUMP" ]; then
    echo "FAIL: the binaries this measures were not built:" >&2
    echo "      $CLI" >&2
    echo "      $IR_DUMP" >&2
    exit 1
fi

WORK="$WORK" bash "$HERE/build_script_reference.sh" > /dev/null
REFERENCE="$WORK/script_reference"

mkdir -p "$WORK" "$PERF_DIR"

if [ -n "$(git -C "$REPO_ROOT" status --porcelain 2>/dev/null)" ]; then
    PERF_SUFFIX="-dirty"
else
    PERF_SUFFIX=""
fi

PERF_TAG="${PERF_TAG:-$(git -C "$REPO_ROOT" rev-parse --short HEAD 2>/dev/null || echo unknown)$PERF_SUFFIX}"
PERF_FILE="$PERF_DIR/$PERF_TAG.tsv"

now_ms() { date +%s%N; }

# Both sides report their own loop, and the shell times the whole process: the
# difference is the setup (parsing the script, building the engine, recording the
# impulse responses), which is not rendering and should not be charged to the
# real-time factor. Prints "<loop ms> <setup ms>".
measure_port() {
    local script="$1"
    local start end total output loop_ms samples
    start=$(now_ms)
    if ! output=$("$CLI" "$script" --seconds "$SECONDS_TO_RENDER" --fps 60 \
        --quiet --timing 2>&1 >/dev/null); then
        echo "FAIL: port failed on $script: $output" >&2
        exit 1
    fi
    end=$(now_ms)
    total=$(( (end - start) / 1000000 ))
    loop_ms=$(echo "$output" | awk -F, '/^timing,/ { printf "%d", $4 * 1000 }')
    samples=$(echo "$output" | awk -F, '/^timing,/ { printf "%d", $3 }')
    if [ -z "$loop_ms" ] || [ -z "$samples" ] || [ "$samples" -le 0 ]; then
        echo "FAIL: port produced no timing output on $script: $output" >&2
        exit 1
    fi
    echo "$loop_ms $(( total - loop_ms )) $samples"
}

# `bench,<frames>,<samples>,<wall seconds>`: the same numbers, from the original.
measure_reference() {
    local script="$1" ir="$2"
    local start end total output loop_ms samples
    "$IR_DUMP" "$script" > "$ir"
    start=$(now_ms)
    output=$("$REFERENCE" --bench "$script" "$ir" "$FRAMES")
    end=$(now_ms)
    total=$(( (end - start) / 1000000 ))
    loop_ms=$(echo "$output" | awk -F, '/^bench,/ { printf "%d", $4 * 1000 }')
    samples=$(echo "$output" | awk -F, '/^bench,/ { printf "%d", $3 }')
    if [ -z "$loop_ms" ] || [ -z "$samples" ] || [ "$samples" -le 0 ]; then
        echo "FAIL: reference produced no bench output on $script: $output" >&2
        exit 1
    fi
    echo "$loop_ms $(( total - loop_ms )) $samples"
}

printf '%-44s %10s %10s %10s %10s %8s %8s %8s\n' \
    "asset" "port loop" "orig loop" "port setup" "orig setup" "port RTF" "orig RTF" "port/orig"

worst_asset=""
worst_rtf=""
scripts=("$REPO_ROOT"/assets/main.mr)
while IFS= read -r wrapper; do
    scripts+=("$wrapper")
done < <(find "$HERE/engines" -name 'engines_*.mr' | sort)

total_port=0
total_reference=0
count=0

# The machine is part of the measurement: a Xeon at 2.60 GHz and a laptop are not
# comparable, so the model is written into the file rather than remembered.
cpu=$(awk -F': ' '/^model name/ { print $2; exit }' /proc/cpuinfo 2>/dev/null || echo unknown)

{
    printf '# %s\n' "measure_performance.sh: ${SECONDS_TO_RENDER}s of audio per asset, best of ${PERF_REPEAT} run(s) each"
    printf '# %s\n' "recorded $(date -u +%Y-%m-%dT%H:%M:%SZ) at $PERF_TAG on $cpu"
    printf 'asset\tengine_s\taudio_s\tport_loop_s\torig_loop_s\tport_rtf\torig_rtf\tport_samples_per_s\torig_samples_per_s\tport_over_orig\n'
} > "$PERF_FILE"

for script in "${scripts[@]}"; do
    port_ms=0
    reference_ms=0
    port_setup_ms=0
    reference_setup_ms=0
    port_samples=0
    reference_samples=0

    for (( repeat = 0; repeat < PERF_REPEAT; repeat++ )); do
        read -r run_ms run_setup run_samples <<< "$(measure_port "$script")"
        if [ "${run_ms:-0}" -eq 0 ]; then run_ms=1; fi
        if [ "$port_ms" -eq 0 ] || [ "$run_ms" -lt "$port_ms" ]; then
            port_ms="$run_ms"; port_setup_ms="$run_setup"; port_samples="$run_samples"
        fi

        read -r run_ms run_setup run_samples <<< "$(measure_reference "$script" "$WORK/bench.ir")"
        if [ "${run_ms:-0}" -eq 0 ]; then run_ms=1; fi
        if [ "$reference_ms" -eq 0 ] || [ "$run_ms" -lt "$reference_ms" ]; then
            reference_ms="$run_ms"; reference_setup_ms="$run_setup"; reference_samples="$run_samples"
        fi
    done

    port_rtf=$(awk -v s="$SECONDS_TO_RENDER" -v ms="$port_ms" 'BEGIN { printf "%.2f", s * 1000.0 / ms }')
    reference_rtf=$(awk -v s="$SECONDS_TO_RENDER" -v ms="$reference_ms" 'BEGIN { printf "%.2f", s * 1000.0 / ms }')

    printf '%-44s %9sms %9sms %9sms %9sms %8s %8s %8s\n' \
        "$(basename "$script")" "$port_ms" "$reference_ms" \
        "$port_setup_ms" "$reference_setup_ms" "$port_rtf" "$reference_rtf" \
        "$(awk -v p="$port_ms" -v r="$reference_ms" 'BEGIN { printf "%.3f", p / r }')"

    awk -v asset="$(basename "$script")" -v engine="$SECONDS_TO_RENDER" \
        -v pms="$port_ms" -v rms="$reference_ms" \
        -v ps="$port_samples" -v rs="$reference_samples" 'BEGIN {
            printf "%s\t%s\t%.3f\t%.6f\t%.6f\t%.3f\t%.3f\t%.0f\t%.0f\t%.4f\n",
                asset, engine, ps / 44100.0, pms / 1000.0, rms / 1000.0,
                (ps > 0) ? engine * 1000.0 / pms : 0.0,
                (rs > 0) ? engine * 1000.0 / rms : 0.0,
                (pms > 0) ? ps * 1000.0 / pms : 0.0,
                (rms > 0) ? rs * 1000.0 / rms : 0.0,
                (rms > 0) ? pms / rms : 0.0
        }' >> "$PERF_FILE"

    total_port=$((total_port + port_ms))
    total_reference=$((total_reference + reference_ms))
    count=$((count + 1))

    if [ -z "$worst_rtf" ] || awk -v a="$port_rtf" -v b="$worst_rtf" 'BEGIN { exit !(a < b) }'; then
        worst_rtf="$port_rtf"
        worst_asset="$(basename "$script")"
    fi
done

port_rtf=$(awk -v s="$SECONDS_TO_RENDER" -v c="$count" -v ms="$total_port" \
    'BEGIN { printf "%.2f", (s * c) * 1000.0 / ms }')
reference_rtf=$(awk -v s="$SECONDS_TO_RENDER" -v c="$count" -v ms="$total_reference" \
    'BEGIN { printf "%.2f", (s * c) * 1000.0 / ms }')

echo
echo "-- $count assets, $SECONDS_TO_RENDER s of audio each"
echo "-- port $port_rtf x real time, original $reference_rtf x real time"
echo "-- slowest asset: $worst_asset at $worst_rtf x real time"

if awk -v a="$worst_rtf" -v f="$PERF_FLOOR" 'BEGIN { exit !(a < f) }'; then
    echo "FAIL: $worst_asset renders at $worst_rtf x real time, below the $PERF_FLOOR floor"
    exit 1
fi

echo "PASS: every asset renders at or above $PERF_FLOOR x real time"
echo "-- recorded $PERF_FILE"

#!/usr/bin/env bash
# `.mr` front-end parity: the Rust parser against the original piranha IR.
#
#   ./run_script_parity.sh [--only RUN,EXECUTE] [--keep]
#   ./run_script_parity.sh --list        # the labels, and what each asks
#   ./run_script_parity.sh --help        # this text
#
# Fifteen gates. One label each -- `--list` prints them, `--only` picks them:
#
#   IR     every script in `es/` and `assets/` is parsed by the Rust front end,
#          the dump is read back by the C++ oracle into real piranha objects,
#          and the oracle re-emits it. The two trees have to match exactly
#          (`compare_ir.py`), which pins the Rust parser to the original IR.
#
#   RUN    `assets/main.mr` is built and simulated twice: through the original
#          resolve/validate/build/execute/generate pipeline, and through the
#          port's own front end into the port's own `engine-sim-core` engine.
#          Both print the 98-line engine header and 16 166 per-frame checkpoints
#          of physics, gas dynamics, synthesizer input and rendered audio, and
#          all of it has to match -- the reference against the recorded fixture,
#          and the port against the reference.
#
#   DRIVEN the same script with the keys pressed: `PARITY_IGNITION=1`, the
#          starter held for one second and released, the throttle wide open, and
#          two seconds of engine time instead of 400 frames -- `frames_for` below
#          turns the duration into that engine's own frame count. An engine that
#          is actually running, and for the second second running free of the
#          starter. The RUN gate only ever turns the engine over, so it
#          cannot see when a cylinder fires; this one can, because every firing
#          has to land on the same crank angle on both sides.
#
#   DYNO   `assets/main.mr` built and run with a dynamometer holding the crank at
#          `DYNO_RPM` (3000 default), wide open and lit, for `DYNO_SECONDS` (1
#          default) of engine time; every checkpoint of the two traces is compared.
#          Until this gate every traced run left the dyno switched off, so
#          `dyno_torque` was a column of zeros on both sides and nothing checked the
#          constraint's `v_bias`, the one-sided limits `Dynamometer::calculate` sets,
#          or the number `getFilteredDynoTorque` averages -- the number the window
#          shows and the `--dyno` line prints.
#
#   DRIVE  three scripts in `tools/parity/engines/`, driven in first gear with the
#          clutch engaged: the Honda wrapper, which publishes the bike it came
#          from, and an engine built straight from an asset's engine node, which
#          publishes neither. The engine's torque has to move the script's
#          vehicle through the script's transmission in the first case and the
#          application's pair in the second, so `loadScript`'s fallback -- the
#          gear ratios, the clutch's limit, the car's mass and drag -- reaches
#          the trace either way.
#
#   DRIVE_ALL every engine asset, driven through its own gearbox for half a second
#          of *engine* time, comparing only the values a drivetrain moves
#          (`PARITY_FIELDS`) -- the rest of a trace is audio, eleven thousand
#          sample lines per side for that window. `DRIVE` is the deep version of
#          this for three scripts; this is the wide one for all twenty.
#
#   OPTIMIZE `NodeProgram::optimize` -- constant folding plus dead-node pruning --
#          which the application never calls and the port therefore does not
#          have. Every script that builds an engine, and every execute fixture,
#          has to run identically with and without it, which is what makes
#          leaving it out safe rather than merely convenient.
#
#   RUNNING every engine asset with the keys pressed: ignition on, the starter
#          released after 0.3 s, wide open, free-revving, half a second of
#          *engine* time (frames are timesteps, so the count comes from each
#          engine's simulation frequency) -- all 20 engines rather than the three
#          scripts `DRIVE` drives for two.
#
#   GRAPH  every script in `tools/parity/graph/` is built into a node graph by
#          the original (`IrCompilationUnit::build`) and compared against the
#          recorded structure. The Rust node graph is what has to reproduce it.
#
#   VALUES the same fixtures in `tools/parity/values/`, one layer up: every
#          port's value read through `fullCompute` after the original has built,
#          initialized and executed the graph.
#
#   EXECUTE `tools/parity/execute/` runs the graph through `NodeProgram` and
#          compares what the nodes that write actually wrote, and whether the
#          run failed.
#
#   OBJECTS `--objects` and `--settings` on every script in `assets/`: the objects
#          the data nodes generate and the application settings the script
#          writes, byte for byte. This is the gate that reaches M4.
#
#   APPSTATE `--app-state` on the same scripts: one layer above the settings,
#          what `EngineSimApplication::configure()` derives from them -- the five
#          unit strings and the eleven colours as `srgbiToLinear` converts them.
#          The reference converts with a transcription of delta-studio's
#          `ysColor` (`yds_color_transcript.h`); the port calls `engine-sim-app`'s
#          `Configuration::from_settings`, which is the code the application will
#          run. "The script wrote the settings" and "the application would look
#          like this" are two claims, and this is the gate for the second.
#
#   WAVE   every `.wav` in `es/sound-library/`: the port's RIFF decoder against
#          `ysWindowsAudioWaveFile`'s parse -- channels, rate, bits, frame count,
#          and an FNV-1a hash over every decoded sample. This is what the audio in
#          the traces below actually runs on.
#
#   ENGINES every engine under `assets/engines/` that builds one, through
#          `tools/parity/engines/` wrappers: the port's engine against the
#          original's, 400 steps of the same per-frame checkpoints, byte for
#          byte. Twenty engines -- inline fours to a V12 to a nine-cylinder
#          radial -- so the parts `buildEngine` wires together (banks, rods and
#          journals, camshafts, valvetrains, exhausts, intake, ignition, fuel)
#          are exercised far beyond `assets/main.mr`'s one configuration.
#
#   ENGINE `--engine` on `assets/main.mr`: the engine the script configures --
#          its name and counts, its curves, and every part's parameters, 96
#          lines -- byte for byte, against both the reference and the recorded
#          `tools/parity/engine/main.engine`. This is what `EngineNode::buildEngine`
#          decides; the simulation trace below is what the engine then does.
#
# Each label is one gate, and each gate is a function: `--only` runs the ones it
# names and `--list` prints them. Not a convenience -- a pull request that moves
# the gas path should not pay for twenty engines it did not touch, and a suite
# nobody runs in full because it is too slow is a suite whose gates are decorative.
# `master` still runs all of them, and a gate that fails still exits the script, so
# `--only` cannot make a red gate green; it can only make it unchecked.
#
# Requires the staged reference at $REF_SCRIPT (default /tmp/refscript).
#
# Not a gate: `measure_performance.sh` is the same tree asked how *fast* it
# renders (real-time factor, port against original). Nothing here fails on a
# clock; see `docs/mr-interpreter-plan.md` §8.7.
set -euo pipefail

KEEP=""
ONLY=""

# The gates, in the order they run. `--only` takes one or more of them,
# comma-separated; `--list` prints them with what each asks. The header above is
# the description of record -- a second copy here would be a copy that drifts.
GATES=(IR RUN DRIVEN DYNO DRIVE DRIVE_ALL RUNNING GRAPH VALUES OBJECTS ENGINE OPTIMIZE WAVE ENGINES EXECUTE)

usage() {
    sed -n '2,/^# Requires the staged reference/p' "${BASH_SOURCE[0]}" | sed '$d' | sed 's/^# \{0,1\}//'
}

list_gates() {
    echo "gates, in the order they run (--only NAME[,NAME] runs a subset):"
    for gate in "${GATES[@]}"; do
        printf '  %-10s %s\n' "$gate" "$(sed -n "s/^#   ${gate}  *//p" "${BASH_SOURCE[0]}" | head -1)"
    done
    echo ""
    echo "APPSTATE is compared inside OBJECTS, so --only APPSTATE runs that gate."
}

while [ $# -gt 0 ]; do
    case "$1" in
        --only)
            [ $# -ge 2 ] || { echo "error: --only needs labels, e.g. --only RUN,EXECUTE" >&2; exit 2; }
            ONLY="$2"
            shift 2
            ;;
        --only=*) ONLY="${1#--only=}"; shift ;;
        --list) list_gates; exit 0 ;;
        --keep) KEEP="--keep"; shift ;;
        --help|-h) usage; exit 0 ;;
        -*) echo "error: unknown option '$1'" >&2; usage >&2; exit 2 ;;
        *) echo "error: unexpected argument '$1' (did you mean --only $1?)" >&2; exit 2 ;;
    esac
done

# `--only` is a filter, not a promise: a label no gate answers would run nothing
# and exit 0, which is the worst way to be wrong. `APPSTATE` is the one alias --
# the OBJECTS gate compares it -- and this rewrites it to the gate that does.
if [ -n "$ONLY" ]; then
    ONLY=$(echo "$ONLY" | tr 'a-z' 'A-Z' | sed 's/ //g')
    resolved=""
    for label in ${ONLY//,/ }; do
        case "$label" in
            APPSTATE) label="OBJECTS" ;;
        esac
        known=0
        for gate in "${GATES[@]}"; do
            [ "$gate" = "$label" ] && known=1
        done
        [ "$known" = 1 ] || { echo "error: '$label' is not a gate. The gates are: ${GATES[*]}" >&2; exit 2; }
        resolved="${resolved:+$resolved,}$label"
    done
    ONLY="$resolved"
fi

want() {
    [ -z "$ONLY" ] && return 0
    case ",$ONLY," in
        *",$1,"*) return 0 ;;
    esac
    return 1
}

REF_SCRIPT="${REF_SCRIPT:-/tmp/refscript}"
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUST_DIR="$(cd "$HERE/../.." && pwd)"
REPO_ROOT="$(cd "$RUST_DIR/.." && pwd)"
WORK="${WORK:-/tmp/engine-sim-script-parity}"

# The compiler, and the flags it needs: asked, not assumed. See `toolchain.sh`.
source "$HERE/toolchain.sh"

if [ ! -f "$REF_SCRIPT/librefscript.a" ]; then
    echo "== building the scripting reference (first run only) =="
    "$HERE/stage_script_reference.sh"
fi

mkdir -p "$WORK"
cd "$REPO_ROOT"

"$HERE/build_script_reference.sh"

echo "== building the rust front end =="
(cd "$RUST_DIR" && cargo build --release --example ir_dump --example corpus_check --example graph_dump --example script_trace >/dev/null)

IR_DUMP="$RUST_DIR/target/release/examples/ir_dump"
GRAPH_DUMP="$RUST_DIR/target/release/examples/graph_dump"
SCRIPT_TRACE="$RUST_DIR/target/release/examples/script_trace"

# The M2 target: what the original's resolve + validate decided, per port and
# per attribute. Recorded rather than gated -- the Rust side cannot reproduce it
# yet, and a target nothing compares against is still what M2 has to hit.
if [ "${RECORD_RESOLVED:-0}" = "1" ]; then
    echo "== recording the resolved-type fixtures =="
    for entry in es/engine_sim.mr assets/main.mr; do
        name=$(echo "$entry" | tr '/' '_' | sed 's/\.mr$//')
        (cd "$REPO_ROOT" && "$IR_DUMP" "$entry" > "$WORK/record.ir")
        "$WORK/script_reference" --resolved "$entry" "$WORK/record.ir" \
            | sed "s|$REPO_ROOT/||g" \
            > "$RUST_DIR/crates/engine-sim-script/fixtures/${name}.resolved"
        echo "  $entry -> $(wc -l < "$RUST_DIR/crates/engine-sim-script/fixtures/${name}.resolved") rows"
    done
    exit 0
fi

# The engine header `assets/main.mr` configures, recorded from
# `script_reference --engine`. This is M4's first target: the port has to build
# the same engine -- the same name, counts, fuel and parameter values -- before
# any of the simulation trace below can match.
if [ "${RECORD_ENGINE:-0}" = "1" ]; then
    echo "== recording the engine header =="
    "$IR_DUMP" assets/main.mr > "$WORK/main.ir"
    "$WORK/script_reference" --engine assets/main.mr "$WORK/main.ir" \
        > "$HERE/engine/main.engine" 2> "$WORK/engine.err" \
        || { echo "FAIL: the oracle could not configure the engine"; head -20 "$WORK/engine.err"; exit 1; }
    echo "  assets/main.mr -> $(wc -l < "$HERE/engine/main.engine") lines"
    exit 0
fi

# The error catalogue's expectations: one `.errors` file per broken script in
# `negative/`, recorded from `script_reference --errors`.
if [ "${RECORD_ERRORS:-0}" = "1" ]; then
    echo "== recording the error fixtures =="
    for script in "$HERE"/negative/*.mr "$HERE"/negative/*/root.mr; do
        [ -f "$script" ] || continue
        (cd "$REPO_ROOT" && "$IR_DUMP" "$script" > "$WORK/negative.ir")
        "$WORK/script_reference" --errors "$script" "$WORK/negative.ir" 2>/dev/null \
            > "${script%.mr}.errors" || true
        echo "  $(basename "$(dirname "$script")")/$(basename "$script"): $(tr '\n' ' ' < "${script%.mr}.errors")"
    done
    exit 0
fi

# How much of M2 is still open, measured against the recorded reference dump.
# Informational: it cannot pass until resolution and type checking exist.
if [ "${RESOLVED_GAP:-0}" = "1" ]; then
    echo "== resolved-type gap (informational) =="
    (cd "$RUST_DIR" && cargo build --release --example resolved_dump >/dev/null)
    for entry in es/engine_sim.mr assets/main.mr; do
        name=$(echo "$entry" | tr '/' '_' | sed 's/\.mr$//')
        "$RUST_DIR/target/release/examples/resolved_dump" "$entry" > "$WORK/rust.resolved"
        echo "-- $entry"
        python3 "$HERE/compare_resolved.py" "$WORK/rust.resolved" \
            "$RUST_DIR/crates/engine-sim-script/fixtures/${name}.resolved" || true
    done
    exit 0
fi

# `IR` sets both of these; a `--only` run that skips it still has to reach the end
# of this file without an unbound variable.
MISMATCHES=0

# Helpers the gates share, defined once above the gates that call them.

# `DRIVEN`'s oracle reads the IR `RUN` produces. Under `--only`, a gate can be the
# first to run, so it makes the IR itself: otherwise the label would mean "this
# gate, provided the earlier one ran".
main_ir() {
    "$IR_DUMP" assets/main.mr > "$WORK/main.ir"
}

# A *frame* is one simulation step, not a fixed amount of time: how long a run is
# depends on the engine's simulation frequency, which is 20 kHz for the assets and
# 40 kHz for the bike, so the same count of frames asks a different question on
# each. Every run below therefore takes **seconds** and asks the engine how many
# frames that is. RUNNING already learned this the hard way -- its old 8 000 frames
# were 0.20 s on the 40 kHz TRX520 and 1.14 s on the 7 kHz Merlin -- and a gate
# whose comment says "two seconds" while it runs one is a gate that lies.
frames_for() {
    local script="$1" seconds="$2" frequency
    frequency=$("$GRAPH_DUMP" --engine "$script" | awk -F, '$2 == "simulation_frequency" { print $3 }')
    if [ -z "$frequency" ]; then
        echo "FAIL: $script publishes no simulation_frequency, so it has no duration" >&2
        return 1
    fi
    python3 -c "import struct; print(int(round(struct.unpack('>d', bytes.fromhex('$frequency'))[0] * $seconds)))"
}

drive_one() {
    local name="$1" script="$2" ir="$3"
    local seconds="${4:-$DRIVE_SECONDS}"
    local steps
    steps=$(frames_for "$script" "$seconds") || exit 1

    # `env`, not a prefix assignment list: `${DRIVE_GEAR:+PARITY_GEAR=...}` is a
    # word produced by expansion, not an assignment the shell recognises, so the
    # prefix form silently dropped the gear and turned the expansion itself into
    # the command name -- `PARITY_GEAR=1: command not found`. Which means every
    # `DRIVE` before this one ran in neutral, and its own comment said otherwise.
    local drive_env=()
    [ -n "${DRIVE_GEAR:-}" ] && drive_env+=("PARITY_GEAR=$DRIVE_GEAR")
    [ -n "${DRIVE_CLUTCH:-}" ] && drive_env+=("PARITY_CLUTCH=$DRIVE_CLUTCH")

    env PARITY_STEPS="$steps" PARITY_THROTTLE=1 PARITY_IGNITION=1 \
        PARITY_STARTER_SECONDS="${DRIVE_STARTER:-1}" "${drive_env[@]}" \
        "$SCRIPT_TRACE" "$script" > "$WORK/$name.port.trace" 2> "$WORK/$name.port.err" \
        || { echo "FAIL: the port could not drive $script"; head -20 "$WORK/$name.port.err"; exit 1; }

    env PARITY_STEPS="$steps" PARITY_THROTTLE=1 PARITY_IGNITION=1 \
        PARITY_STARTER_SECONDS="${DRIVE_STARTER:-1}" "${drive_env[@]}" \
        "$WORK/script_reference" --run "$script" "$ir" "$steps" \
            > "$WORK/$name.trace" 2> "$WORK/$name.err" \
        || { echo "FAIL: the oracle could not drive $script"; head -20 "$WORK/$name.err"; exit 1; }

    if diff -q "$WORK/$name.trace" "$WORK/$name.port.trace" >/dev/null; then
        echo "PASS: $(wc -l < "$WORK/$name.trace") checkpoints, $seconds s, $script"
    else
        echo "FAIL: $script diverges in the drivetrain"
        diff "$WORK/$name.trace" "$WORK/$name.port.trace" | head -20
        exit 1
    fi
}

gate_ir() {
    echo "== gate IR: parse every script =="
    # `tools/parity/engines/` is in here too: the fixtures the DRIVE gate runs are
    # scripts like any other, and the original's resolve/validate stages are what
    # caught them writing a vehicle the original cannot resolve.
    "$RUST_DIR/target/release/examples/corpus_check" "$REPO_ROOT/es" "$REPO_ROOT/assets" \
        "$REPO_ROOT/rust/tools/parity/engines"

    FILES=$(find "$REPO_ROOT/es" "$REPO_ROOT/assets" "$REPO_ROOT/rust/tools/parity/engines" -name '*.mr' | sort)
    COUNT=0
    MISMATCHES=0

    for file in $FILES; do
        relative="${file#$REPO_ROOT/}"
        (
            cd "$REPO_ROOT"
            "$IR_DUMP" "$relative" > "$WORK/rust.ir" 2> "$WORK/rust.err"
        ) || { echo "FAIL $relative (rust): $(cat "$WORK/rust.err")"; MISMATCHES=$((MISMATCHES + 1)); continue; }

        "$WORK/script_reference" --ir "$WORK/rust.ir" > "$WORK/cpp.ir" 2> "$WORK/cpp.err" \
            || { echo "FAIL $relative (oracle): $(head -3 "$WORK/cpp.err")"; MISMATCHES=$((MISMATCHES + 1)); continue; }

        if ! python3 "$HERE/compare_ir.py" "$WORK/rust.ir" "$WORK/cpp.ir" --quiet > "$WORK/diff.txt" 2>&1; then
            echo "FAIL $relative: $(head -3 "$WORK/diff.txt" | tr '\n' ' ')"
            MISMATCHES=$((MISMATCHES + 1))
            continue
        fi

        # The oracle also runs the original resolve/validate stages on the graph the
        # Rust parser produced: types, ports, aliases and defaults all have to hold
        # up under the original rules.
        if ! "$WORK/script_reference" --check "$relative" "$WORK/rust.ir" > "$WORK/check.txt" 2>&1; then
            echo "FAIL $relative (validate): $(head -3 "$WORK/check.txt" | tr '\n' ' ')"
            MISMATCHES=$((MISMATCHES + 1))
            continue
        fi

        COUNT=$((COUNT + 1))
    done

    echo "-- $COUNT files round-tripped and validated, $MISMATCHES mismatches"
}

gate_run() {
    echo "== gate RUN: build and simulate assets/main.mr, both sides =="
    main_ir

    # The point of the port: the script's engine, built by the port's own front end
    # and simulated by the port's own `engine-sim-core`. It prints the same 98-line
    # header and the same per-frame fields as the reference -- physics, gas dynamics,
    # synthesizer input and rendered audio -- so the whole 16 265-line trace is one
    # diff.
    "$SCRIPT_TRACE" assets/main.mr > "$WORK/main.port.trace" 2> "$WORK/main.port.err" \
        || { echo "FAIL: the port could not run assets/main.mr"; head -20 "$WORK/main.port.err"; exit 1; }

    if [ -f "$REPO_ROOT/rust/crates/engine-sim-script/fixtures/main_engine.trace" ] && \
       [ "${UPDATE_FIXTURE:-}" != "1" ]; then
        "$WORK/script_reference" --run assets/main.mr "$WORK/main.ir" 400 > "$WORK/main.trace" 2> "$WORK/main.err" \
            || { echo "FAIL: the oracle could not run assets/main.mr"; head -20 "$WORK/main.err"; exit 1; }

        if diff -q "$REPO_ROOT/rust/crates/engine-sim-script/fixtures/main_engine.trace" "$WORK/main.trace" >/dev/null; then
            echo "PASS: $(( $(wc -l < "$WORK/main.trace") )) engine/trace checkpoints match the recorded fixture"
        else
            echo "FAIL: engine trace differs from the recorded fixture"
            diff "$REPO_ROOT/rust/crates/engine-sim-script/fixtures/main_engine.trace" "$WORK/main.trace" | head -20
            exit 1
        fi

        if diff -q "$WORK/main.trace" "$WORK/main.port.trace" >/dev/null; then
            echo "PASS: the port's own engine reproduces all $(( $(wc -l < "$WORK/main.port.trace") )) lines of it"
        else
            echo "FAIL: the port's own engine does not match the reference"
            diff "$WORK/main.trace" "$WORK/main.port.trace" | head -20
            exit 1
        fi
    else
        mkdir -p "$REPO_ROOT/rust/crates/engine-sim-script/fixtures"
        "$WORK/script_reference" --run assets/main.mr "$WORK/main.ir" 400 \
            > "$REPO_ROOT/rust/crates/engine-sim-script/fixtures/main_engine.trace" 2> "$WORK/main.err" \
            || { echo "FAIL: the oracle could not run assets/main.mr"; head -30 "$WORK/main.err"; exit 1; }
        echo "recorded rust/crates/engine-sim-script/fixtures/main_engine.trace"
    fi
}

gate_driven() {
    # The RUN gate cranks: the starter is held for all 400 frames and the ignition is
    # off, which is the application before `S` and `A` are pressed. Nothing in it
    # fires, so nothing in it can catch a difference in combustion. This gate presses
    # the keys -- ignition on, starter held for a second and released, throttle wide
    # open -- and runs two seconds of a running engine, where every firing has to land
    # on the same crank angle on both sides. Two, not one: the starter is released at
    # one second, so with a one-second window it was released on the *last frame* and
    # the gate had only ever traced an engine overpowering a connected starter. The
    # second second is the first time it traces one running free of it.
    # `PARITY_THROTTLE` is the engine's *speed control*, the channel the application's
    # keys drive, and one is wide open.
    echo "== gate DRIVEN: a running engine, both sides =="
    DRIVEN_SECONDS=${DRIVEN_SECONDS:-2}
    DRIVEN_STEPS=$(frames_for assets/main.mr "$DRIVEN_SECONDS") || exit 1
    echo "-- $DRIVEN_SECONDS s of engine time at main.mr's frequency: $DRIVEN_STEPS frames"

    # The oracle reads the IR `RUN` writes; `--only DRIVEN` has to make it itself.
    main_ir

    PARITY_STEPS="$DRIVEN_STEPS" PARITY_THROTTLE=1 PARITY_STARTER_SECONDS=1 PARITY_IGNITION=1 \
        "$SCRIPT_TRACE" assets/main.mr > "$WORK/driven.port.trace" 2> "$WORK/driven.port.err" \
        || { echo "FAIL: the port could not drive assets/main.mr"; head -20 "$WORK/driven.port.err"; exit 1; }

    PARITY_STEPS="$DRIVEN_STEPS" PARITY_THROTTLE=1 PARITY_STARTER_SECONDS=1 PARITY_IGNITION=1 \
        "$WORK/script_reference" --run assets/main.mr "$WORK/main.ir" "$DRIVEN_STEPS" \
            > "$WORK/driven.trace" 2> "$WORK/driven.err" \
        || { echo "FAIL: the oracle could not drive assets/main.mr"; head -20 "$WORK/driven.err"; exit 1; }

    if diff -q "$WORK/driven.trace" "$WORK/driven.port.trace" >/dev/null; then
        echo "PASS: $(( $(wc -l < "$WORK/driven.trace") )) checkpoints of a running engine are identical"
    else
        echo "FAIL: a running engine diverges from the original"
        diff "$WORK/driven.trace" "$WORK/driven.port.trace" | head -20
        exit 1
    fi
}

gate_dyno() {
    # The dynamometer, holding the crank. Every gate above runs with it switched
    # off, where the constraint contributes nothing and `dyno_torque` traces as
    # zero on both sides -- so the constraint's own fields (its `v_bias`, the
    # one-sided limits `Dynamometer::calculate` sets, the force the published torque
    # is read from) were compared nowhere. Here it carries the crankshaft for a
    # second of engine time, which is the state `--dyno <rpm>` and the `D` and `H`
    # keys put the application in.
    #
    # A negative speed is not a second test of `getTorque`'s other branch: holding
    # -1200 rpm with the ignition off leaves the crank's `v_theta` positive for the
    # whole run (compression pushes back), so both speeds take the same branch.
    # That branch is exercised through `DRIVETRAIN`, which calls `get_torque` on
    # bodies built with either sign.
    echo "== gate DYNO: a dynamometer holding the crank, both sides =="
    DYNO_RPM=${DYNO_RPM:-3000}
    DYNO_SECONDS=${DYNO_SECONDS:-1}
    DYNO_STEPS=$(frames_for assets/main.mr "$DYNO_SECONDS") || exit 1
    echo "-- holding $DYNO_RPM rpm for $DYNO_SECONDS s of engine time: $DYNO_STEPS frames"

    # The oracle reads the IR `RUN` writes; `--only DYNO` has to make it itself.
    main_ir

    PARITY_STEPS="$DYNO_STEPS" PARITY_THROTTLE=1 PARITY_IGNITION=1 PARITY_DYNO_RPM="$DYNO_RPM" \
        "$SCRIPT_TRACE" assets/main.mr > "$WORK/dyno.port.trace" 2> "$WORK/dyno.port.err" \
        || { echo "FAIL: the port could not hold assets/main.mr at $DYNO_RPM rpm"; head -20 "$WORK/dyno.port.err"; exit 1; }

    PARITY_STEPS="$DYNO_STEPS" PARITY_THROTTLE=1 PARITY_IGNITION=1 PARITY_DYNO_RPM="$DYNO_RPM" \
        "$WORK/script_reference" --run assets/main.mr "$WORK/main.ir" "$DYNO_STEPS" \
            > "$WORK/dyno.trace" 2> "$WORK/dyno.err" \
        || { echo "FAIL: the oracle could not hold assets/main.mr at $DYNO_RPM rpm"; head -20 "$WORK/dyno.err"; exit 1; }

    if diff -q "$WORK/dyno.trace" "$WORK/dyno.port.trace" >/dev/null; then
        echo "PASS: $(( $(wc -l < "$WORK/dyno.trace") )) checkpoints with the dyno holding $DYNO_RPM rpm are identical"
    else
        echo "FAIL: a held dynamometer differs from the original"
        diff "$WORK/dyno.trace" "$WORK/dyno.port.trace" | head -20
        exit 1
    fi
}

gate_drive() {
    # The drivetrain. Both branches of `EngineSimApplication::loadScript`'s rule have
    # to be gated, because each one hides the other: a script that publishes a vehicle
    # and a transmission has to move *that* car, and a script that publishes neither
    # has to move the application's. Either comparison is also the only place the gear
    # ratios can be seen at all -- `Transmission` keeps them protected -- and they only
    # reach the trace when the engine is in gear, so both runs engage first and let the
    # clutch out at wide-open throttle.
    echo "== gate DRIVE: the script's own vehicle and transmission =="
    DRIVE_SECONDS=${DRIVE_SECONDS:-2}

    # First gear with the clutch out, which is what the three drives below say they do
    # and what their comments always said. Until the `drive_one` fix these were empty
    # and every drive ran in neutral -- the gear ratios never reached a trace.
    DRIVE_GEAR=${DRIVE_GEAR:-1}
    DRIVE_CLUTCH=${DRIVE_CLUTCH:-1}

    # From the script: the bike's 500 kg, five ratios and 50 ft-lb clutch.
    DRIVE_SCRIPT="$HERE/engines/engines_atg-video-1_01_honda_trx520.mr"
    "$IR_DUMP" "$DRIVE_SCRIPT" > "$WORK/drive_from_script.ir"
    drive_one drive_from_script "$DRIVE_SCRIPT" "$WORK/drive_from_script.ir"

    # From the script as far as it goes: a 900 kg car of its own, the application's
    # gearbox behind it. `loadScript` decides per object, so this run is what catches a
    # port that swapped both or neither.
    DRIVE_MIXED="$HERE/engines/vehicle_without_transmission.mr"
    "$IR_DUMP" "$DRIVE_MIXED" > "$WORK/drive_mixed.ir"
    drive_one drive_mixed "$DRIVE_MIXED" "$WORK/drive_mixed.ir"

    # From the application: the same engine with no vehicle and no transmission.
    DRIVE_FALLBACK="$HERE/engines/drivetrain_from_application.mr"
    "$IR_DUMP" "$DRIVE_FALLBACK" > "$WORK/drive_fallback.ir"
    drive_one drive_fallback "$DRIVE_FALLBACK" "$WORK/drive_fallback.ir"
}

gate_drive_all() {
    # Every engine asset, driven through its own gearbox. `DRIVE` drives three scripts
    # for two seconds, deeply; this drives all twenty for half a second each, and
    # compares only the values a drivetrain moves, because the rest of a trace is
    # audio -- a second of engine time is twenty-two thousand sample lines per side.
    # The engine-time window is the one `RUNNING` uses, and the gear and clutch are
    # engaged so the load reaches the crank rather than free-revving past it.
    echo "== gate DRIVE_ALL: every engine, in its own gearbox =="
    DRIVE_ALL_SECONDS=${DRIVE_ALL_SECONDS:-0.5}
    DRIVE_ALL_FIELDS=${DRIVE_ALL_FIELDS:-crank_theta,crank_v_theta,crank_cycle_angle,dyno_torque,frame_steps}
    export PARITY_FIELDS="$DRIVE_ALL_FIELDS"
    DRIVE_STARTER=0.3
    DRIVE_GEAR=1
    DRIVE_CLUTCH=1

    drive_all_count=0
    for wrapper in "$HERE"/engines/engines_*.mr; do
        "$IR_DUMP" "$wrapper" > "$WORK/drive_all.ir" 2>/dev/null || continue
        drive_one "drive_all_$(basename "$wrapper" .mr)" "$wrapper" "$WORK/drive_all.ir" "$DRIVE_ALL_SECONDS"
        drive_all_count=$((drive_all_count + 1))
    done

    unset PARITY_FIELDS
    DRIVE_STARTER=
    DRIVE_GEAR=
    DRIVE_CLUTCH=

    echo "-- $drive_all_count engines driven for $DRIVE_ALL_SECONDS s each, comparing $DRIVE_ALL_FIELDS"
}

gate_running() {
    # Every engine asset, running. `ENGINES` runs all 22 with the starter held and the
    # ignition off -- one firing cycle short of an engine -- and `DRIVE` drives three of
    # them for two seconds. This one gives every engine a spark and a wide-open throttle
    # for half a second of engine time (the starter lets go after 0.3 s), so a wrong
    # firing order, a wrong advance curve or a `rand()` consumed out of order has to
    # show up on the engine it belongs to rather than only on the three in `DRIVE`.
    # Free-revving, because in gear an engine that starts from rest spends the whole
    # window being dragged round at cranking speed: `chamber_lit` stays zero and the
    # gate would be measuring the clutch. Thirteen of these catch inside the window and
    # seven do not -- the Merlin's starter cannot turn it at all in that time -- and
    # both states are worth comparing, so the count is reported rather than required.
    # (It was reported as eleven when the window was a fixed 6 000 frames, which was a
    # different amount of engine time on every one of them.)
    echo "== gate RUNNING: every engine asset, cranking to running =="
    #
    # A *frame* is one simulation step (`startFrame(timestep * 0.1)`), so a fixed
    # frame count is not a fixed amount of engine time: 8 000 frames was 0.20 s on the
    # 40 kHz TRX520 and 1.14 s on the 7 kHz Merlin, and the gate was quietly asking
    # the fast engines a much smaller question. The window is now 0.5 s of engine
    # time for every engine -- `SIMULATION_FREQUENCY / 2` frames -- which costs the
    # same total (the average engine is ~16 kHz) and means the same thing everywhere.
    RUNNING_SECONDS=0.5
    DRIVE_STARTER=0.3
    DRIVE_GEAR=
    DRIVE_CLUTCH=
    running_count=0
    running_fired=0

    for wrapper in "$HERE"/engines/engines_*.mr; do
        "$IR_DUMP" "$wrapper" > "$WORK/running.ir" 2>/dev/null || continue

        drive_one "running_$(basename "$wrapper" .mr)" "$wrapper" "$WORK/running.ir" "$RUNNING_SECONDS"
        running_count=$((running_count + 1))
        trace="$WORK/running_$(basename "$wrapper" .mr).trace"
        # one process, not a pipe: under `pipefail` a satisfied `grep -q` is a SIGPIPE
        # for the first grep and the pipeline reports failure
        if awk -F, '$2 == "chamber_lit" && $3 != "0000000000000000" { found = 1 } END { exit !found }' "$trace"; then
            running_fired=$((running_fired + 1))
        fi
    done

    unset DRIVE_STARTER DRIVE_GEAR DRIVE_CLUTCH

    echo "-- $running_fired of them catch inside it (the starter is released after 0.3 s,"
    echo "--   and half a second of cranking is not enough for the rest -- see the plan, 8.8)"
}

gate_graph() {
    # The node graph the IR generates: every fixture, plus every script under
    # `assets/`, against a live reference (`--record` rewrites the fixtures).
    echo "== gate GRAPH: the assembled node graph of every graph fixture =="
    python3 "$HERE/run_graph.py" || exit 1
}

gate_values() {
    # And the layer above it: the values that graph computes.
    echo "== gate VALUES: what every port computes =="
    python3 "$HERE/run_graph.py" --values || exit 1
}

gate_objects() {
    # And the objects the data nodes generate -- curves (`function`, `fuel`,
    # `piston`, `connecting_rod`, `crankshaft`, `vehicle`) and the structure the
    # actions build (`add_cylinder`, `set_cylinder_head`, `add_rod_journal`).
    echo "== gate OBJECTS and SETTINGS: the objects and settings a script makes =="
    objects_failures=0
    appstate_failures=0
    objects_scripts=0
    while IFS= read -r script; do
        "$IR_DUMP" "$script" > "$WORK/objects.ir" 2>/dev/null || continue
        objects_scripts=$((objects_scripts + 1))

        "$WORK/script_reference" --objects "$script" "$WORK/objects.ir" > "$WORK/objects.ref" 2>"$WORK/objects.err" \
            || { echo "FAIL: the reference could not run $script"; head -5 "$WORK/objects.err"; exit 1; }

        "$GRAPH_DUMP" --objects "$script" > "$WORK/objects.port" 2>/dev/null

        if ! diff -q "$WORK/objects.ref" "$WORK/objects.port" > /dev/null; then
            echo "FAIL: $script generates different objects"
            diff "$WORK/objects.ref" "$WORK/objects.port" | head -10
            objects_failures=$((objects_failures + 1))
        fi

        # The application settings are the one piece of script state no object holds.
        "$WORK/script_reference" --settings "$script" "$WORK/objects.ir" > "$WORK/settings.ref" 2>/dev/null \
            || { echo "FAIL: the reference could not run $script (settings)"; exit 1; }

        "$GRAPH_DUMP" --settings "$script" > "$WORK/settings.port" 2>/dev/null

        if ! diff -q "$WORK/settings.ref" "$WORK/settings.port" > /dev/null; then
            echo "FAIL: $script writes different settings"
            diff "$WORK/settings.ref" "$WORK/settings.port" | head -10
            objects_failures=$((objects_failures + 1))
        fi

        # One layer up: what `configure()` derives from the settings. The reference
        # runs the same script through the same pipeline and converts the colours
        # with the transcription upstream's `ysColor` was checked against.
        "$WORK/script_reference" --app-state "$script" "$WORK/objects.ir" > "$WORK/appstate.ref" 2>/dev/null \
            || { echo "FAIL: the reference could not run $script (app state)"; exit 1; }

        if ! "$GRAPH_DUMP" --app-state "$script" > "$WORK/appstate.port" 2>"$WORK/appstate.err"; then
            echo "FAIL: the port could not derive the application state of $script"
            head -5 "$WORK/appstate.err"
            exit 1
        fi

        if ! diff -q "$WORK/appstate.ref" "$WORK/appstate.port" > /dev/null; then
            echo "FAIL: $script derives a different application state"
            diff "$WORK/appstate.ref" "$WORK/appstate.port" | head -10
            appstate_failures=$((appstate_failures + 1))
        fi
    done < <(find assets -name '*.mr' | sort)

    if [ "$objects_failures" -ne 0 ] || [ "$appstate_failures" -ne 0 ]; then
        echo "FAIL: $objects_failures of $objects_scripts scripts differ in objects or settings"
        echo "FAIL: $appstate_failures of $objects_scripts scripts derive a different application state"
        exit 1
    fi
    echo "-- $objects_scripts scripts, every generated object and every settings line identical"
    echo "-- $objects_scripts scripts, every derived application state identical (APPSTATE)"
}

gate_engine() {
    # And above those: the engine header. `assets/main.mr` is the only script that
    # builds one, and the header is what `buildEngine` decided -- the name, the
    # counts, the curves and every part's parameters -- before anything is simulated.
    echo "== gate ENGINE: the engine a script configures =="
    "$IR_DUMP" assets/main.mr > "$WORK/main.ir"
    "$WORK/script_reference" --engine assets/main.mr "$WORK/main.ir" > "$WORK/engine.ref" 2> "$WORK/engine.err" \
        || { echo "FAIL: the reference could not configure the engine"; head -20 "$WORK/engine.err"; exit 1; }
    "$GRAPH_DUMP" --engine assets/main.mr > "$WORK/engine.port" 2> "$WORK/engine.port.err" \
        || { echo "FAIL: the port could not configure the engine"; head -20 "$WORK/engine.port.err"; exit 1; }

    if ! diff -q "$WORK/engine.ref" "$WORK/engine.port" > /dev/null; then
        echo "FAIL: the port's engine header differs from the reference"
        diff "$WORK/engine.ref" "$WORK/engine.port" | head -20
        exit 1
    fi

    if ! diff -q "$WORK/engine.ref" "$HERE/engine/main.engine" > /dev/null; then
        echo "FAIL: the recorded engine header is stale"
        diff "$HERE/engine/main.engine" "$WORK/engine.ref" | head -20
        exit 1
    fi
    echo "PASS: $(( $(wc -l < "$WORK/engine.ref") )) engine header lines identical, and the recorded fixture still holds"
}

gate_optimize() {
    # The optimizer. `NodeProgram::optimize` folds constant operands into literals and
    # prunes actionless nodes nothing reads; the application never calls it, so the
    # port does not have it. That is only safe if it changes nothing the application
    # can see, and this measures the claim instead of assuming it: every script that
    # builds an engine has to produce the same 98-line header with and without it, and
    # `assets/main.mr` the same trace.
    echo "== gate OPTIMIZE: the optimizer the application never runs =="
    optimize_failures=0
    optimize_runs=0

    # The execute fixtures are piranha's own, so they need piranha's rules; a fixture
    # with a `.stdin` beside it (`reads.mr`) is fed it on both runs.
    compare_optimized() {
        local script="$1" mode="$2" ir="$3" name="$4" rules="${5:-engine-sim}"
        local stdin_path="${script%.*}.stdin"
        [ -f "$stdin_path" ] || stdin_path=/dev/null

        # A run that is *meant* to fail (`throws.mr`) is a result, not an error, so the
        # exit status is compared rather than required to be zero.
        local plain_status=0 folded_status=0

        env "PARITY_RULES=$rules" "$WORK/script_reference" "$mode" "$script" "$ir" \
            > "$WORK/opt.plain" 2> "$WORK/opt.err" < "$stdin_path" || plain_status=$?

        env "PARITY_RULES=$rules" PARITY_OPTIMIZE=1 "$WORK/script_reference" "$mode" "$script" "$ir" \
            > "$WORK/opt.folded" 2> "$WORK/opt.err" < "$stdin_path" || folded_status=$?

        if [ "$plain_status" -ne "$folded_status" ]; then
            echo "FAIL: $name exits $plain_status without the optimizer and $folded_status with it"
            optimize_failures=$((optimize_failures + 1))
            return
        fi

        if ! diff -q "$WORK/opt.plain" "$WORK/opt.folded" > /dev/null; then
            echo "FAIL: $name changes when the optimizer runs"
            diff "$WORK/opt.plain" "$WORK/opt.folded" | head -10
            optimize_failures=$((optimize_failures + 1))
            return
        fi

        optimize_runs=$((optimize_runs + 1))
    }

    compare_optimized assets/main.mr --engine "$WORK/main.ir" "assets/main.mr"
    compare_optimized assets/main.mr --run "$WORK/main.ir" "assets/main.mr's trace"

    while IFS= read -r wrapper; do
        "$IR_DUMP" "$wrapper" > "$WORK/opt.ir" 2>/dev/null || continue
        compare_optimized "$wrapper" --engine "$WORK/opt.ir" "$(basename "$wrapper")"
    done < <(find "$HERE/engines" -name '*.mr' | sort)

    for fixture in "$HERE"/execute/*.mr; do
        "$IR_DUMP" "$fixture" > "$WORK/opt.ir" 2>/dev/null || continue
        compare_optimized "$fixture" --execute "$WORK/opt.ir" "$(basename "$fixture")" test
    done

    if [ "$optimize_failures" -ne 0 ]; then
        echo "FAIL: the optimizer changes $optimize_failures run(s)"
        exit 1
    fi
    echo "PASS: $optimize_runs runs are identical with and without the optimizer"
}

gate_wave() {
    # The audio the traces run on: the impulse responses, decoded both sides.
    echo "== gate WAVE: the impulse responses =="
    if [ ! -x "$RUST_DIR/target/release/examples/wave_dump" ]; then
        (cd "$RUST_DIR" && cargo build --release --example wave_dump >/dev/null)
    fi
    WAVE_DUMP="$RUST_DIR/target/release/examples/wave_dump"

    wave_failures=0
    wave_files=0
    while IFS= read -r wave; do
        wave_files=$((wave_files + 1))

        "$WORK/script_reference" --wave "$wave" > "$WORK/wave.ref" 2> "$WORK/wave.err" \
            || { echo "FAIL: the reference could not read $wave"; wave_failures=$((wave_failures + 1)); continue; }

        "$WAVE_DUMP" "$wave" > "$WORK/wave.port" 2> "$WORK/wave.port.err" \
            || { echo "FAIL: the port could not read $wave: $(head -2 "$WORK/wave.port.err")"; wave_failures=$((wave_failures + 1)); continue; }

        if ! diff -q "$WORK/wave.ref" "$WORK/wave.port" > /dev/null; then
            echo "FAIL: $wave decodes differently"
            diff "$WORK/wave.ref" "$WORK/wave.port" | head -5
            wave_failures=$((wave_failures + 1))
        fi
    done < <(find "$REPO_ROOT/es/sound-library" -name '*.wav' | sort)

    if [ "$wave_failures" -ne 0 ]; then
        echo "FAIL: $wave_failures of $wave_files wave files differ"
        exit 1
    fi
    echo "PASS: $wave_files impulse responses, every sample identical"
}

gate_engines() {
    # And the same trace for every engine in `assets/`. `assets/main.mr` only
    # configures one engine; these reach the parts it does not -- two exhaust
    # systems, five-valve heads, a VTEC valvetrain, a master-and-slave radial, a V12.
    echo "== gate ENGINES: every engine asset, simulated both sides =="
    engine_failures=0
    engine_count=0
    for wrapper in "$HERE"/engines/*.mr; do
        [ -f "$wrapper" ] || continue
        name=$(basename "$wrapper" .mr)

        "$SCRIPT_TRACE" "$wrapper" > "$WORK/engines.port" 2> "$WORK/engines.port.err" \
            || { echo "FAIL: the port could not run $name: $(head -3 "$WORK/engines.port.err")"; engine_failures=$((engine_failures + 1)); continue; }

        "$IR_DUMP" "$wrapper" > "$WORK/engines.ir" 2>/dev/null

        "$WORK/script_reference" --run "$wrapper" "$WORK/engines.ir" 400 > "$WORK/engines.ref" 2> "$WORK/engines.ref.err" \
            || { echo "FAIL: the reference could not run $name: $(head -3 "$WORK/engines.ref.err")"; engine_failures=$((engine_failures + 1)); continue; }

        if ! diff -q "$WORK/engines.ref" "$WORK/engines.port" > /dev/null; then
            echo "FAIL: $name differs from the reference"
            diff "$WORK/engines.ref" "$WORK/engines.port" | head -10
            engine_failures=$((engine_failures + 1))
            continue
        fi

        engine_count=$((engine_count + 1))
    done

    if [ "$engine_failures" -ne 0 ]; then
        echo "FAIL: $engine_failures of $((engine_count + engine_failures)) engines differ"
        exit 1
    fi

    echo "PASS: $engine_count engines, every checkpoint identical to the original"
}

gate_execute() {
    # And above that: what a run writes, and whether it fails where the original
    # fails.
    echo "== gate EXECUTE: what a run writes =="
    python3 "$HERE/run_graph.py" --execute || exit 1
}

# One gate, or all of them, in the order above. A gate body `exit 1`s when it
# fails, so this cannot swallow a failure -- `--only` can only leave a gate
# unchecked, never green.
if [ -n "$ONLY" ]; then
    echo "== running only: ${ONLY} =="
fi
for gate in "${GATES[@]}"; do
    if want "$gate"; then
        "gate_${gate,,}"
    fi
done

[ "$KEEP" = "--keep" ] || rm -rf "$WORK"

if [ "$MISMATCHES" -ne 0 ]; then
    echo "FAIL: $MISMATCHES script(s) did not round-trip"
    exit 1
fi

echo "PASS"

#!/usr/bin/env bash
# Single entrypoint for local verification mirroring `.github/workflows/rust.yml`
# plus the JS F1 preview model tests and ALSA stub tests.
#
# Usage:
#   rust/tools/verify_local.sh [--fast | --gates | --full] [--perf] [--offline]
#
# Modes:
#   --fast     Rust workspace tests + doctests + static/Windows/ALSA/JS checks
#   --gates    C++ parity gates (requires g++ and initialized git submodules)
#   --full     Both --fast and --gates (default)
#   --perf     Also run tools/parity/measure_performance.sh at the end
#   --offline  Force Cargo --offline (auto-enabled when CARGO_NET_OFFLINE=true)
#   -h, --help Show this help message
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT="$(cd "$HERE/../.." && pwd)"
RUST_DIR="$ROOT/rust"

RUN_FAST=1
RUN_GATES=1
RUN_PERF=0
OFFLINE_ARGS=()
if [ "${CARGO_NET_OFFLINE:-}" = "true" ] || [ "${CARGO_NET_OFFLINE:-}" = "1" ]; then
    OFFLINE_ARGS+=(--offline)
fi

while [ "$#" -gt 0 ]; do
    case "$1" in
        --fast)
            RUN_FAST=1
            RUN_GATES=0
            ;;
        --gates)
            RUN_FAST=0
            RUN_GATES=1
            ;;
        --full)
            RUN_FAST=1
            RUN_GATES=1
            ;;
        --perf)
            RUN_PERF=1
            ;;
        --offline)
            export CARGO_NET_OFFLINE=true
            if [ "${#OFFLINE_ARGS[@]}" -eq 0 ]; then
                OFFLINE_ARGS+=(--offline)
            fi
            ;;
        -h|--help)
            sed -n '2,15p' "$0"
            exit 0
            ;;
        *)
            echo "verify_local.sh: unknown option: $1" >&2
            sed -n '2,15p' "$0" >&2
            exit 2
            ;;
    esac
    shift
done

# Discover pinned toolchain (.toolchain/rust, /tmp/rust-toolchain, or PATH).
# shellcheck source=parity/toolchain.sh
source "$HERE/parity/toolchain.sh"

step() {
    printf '\n=== %s ===\n' "$1"
}

run_fast_suite() {
    cd "$RUST_DIR"

    step "ALSA feature check (engine-sim-play)"
    cargo check --locked ${OFFLINE_ARGS[@]+"${OFFLINE_ARGS[@]}"} -p engine-sim-play --features alsa --tests

    step "Windows shell typecheck (with tests)"
    bash tools/check-windows-code.sh --tests --locked ${OFFLINE_ARGS[@]+"${OFFLINE_ARGS[@]}"}

    cd "$ROOT"

    step "Core stdlib math audit"
    bash rust/tools/check-core-stdlib-math.sh --self-test
    bash rust/tools/check-core-stdlib-math.sh

    step "AGENTS.md gate"
    if git cat-file -e HEAD:AGENTS.md > /dev/null 2>&1; then
        python3 rust/tools/check_agents_md.py --self-test
    else
        echo "note: skipping check_agents_md.py --self-test (AGENTS.md not yet in HEAD)"
    fi
    python3 rust/tools/check_agents_md.py

    step "Plan ownership & status gate"
    python3 rust/tools/plan/check_plan.py
    if git rev-parse --is-inside-work-tree > /dev/null 2>&1; then
        changed_paths="$(
            {
                git diff --name-only HEAD 2>/dev/null || true
                git ls-files --others --exclude-standard 2>/dev/null || true
            } | sort -u
        )"
        if [ -n "$changed_paths" ]; then
            printf '%s\n' "$changed_paths" | python3 rust/tools/plan/check_plan.py --changed
        fi
    fi

    if [ -f "docs/dashboard-f1/model.test.mjs" ] && command -v node > /dev/null 2>&1; then
        step "F1 dashboard preview model tests (Node)"
        node --test docs/dashboard-f1/model.test.mjs
    fi

    if command -v gcc > /dev/null 2>&1; then
        step "ALSA stub device & recovery test"
        bash rust/tools/parity/run_alsa_stub_test.sh
    fi

    cd "$RUST_DIR"

    step "Workspace test suite (--release --all-targets --locked)"
    cargo test --release --all-targets --locked ${OFFLINE_ARGS[@]+"${OFFLINE_ARGS[@]}"}

    step "Workspace doctests (--release --doc --locked --workspace)"
    cargo test --release --doc --locked --workspace ${OFFLINE_ARGS[@]+"${OFFLINE_ARGS[@]}"}
}

BASE_WORK=""
cleanup_gates() {
    if [ -n "${BASE_WORK:-}" ] && [ -d "$BASE_WORK" ]; then
        rm -rf "$BASE_WORK"
    fi
}

run_gates_suite() {
    cd "$ROOT"

    if ! command -v g++ > /dev/null 2>&1; then
        echo "FAIL: g++ is required for parity gates" >&2
        exit 1
    fi
    if [ ! -f "dependencies/submodules/piranha/test/test_rules.cpp" ]; then
        echo "FAIL: git submodules are missing; run 'git submodule update --init --recursive'" >&2
        exit 1
    fi

    local root_work="${WORK:-}"
    if [ -z "$root_work" ]; then
        BASE_WORK="$(mktemp -d)"
        trap cleanup_gates EXIT INT TERM
        root_work="$BASE_WORK"
    fi
    local maths_work="$root_work/maths-parity"
    local parity_work="$root_work/parity"
    mkdir -p "$maths_work" "$parity_work"

    cd "$RUST_DIR"

    step "Build release binaries and parity examples"
    cargo build --release --examples --bins --locked ${OFFLINE_ARGS[@]+"${OFFLINE_ARGS[@]}"}

    step "Play parity & PTY keys gates"
    bash tools/parity/run_play_parity.sh
    bash tools/parity/run_keys_pty.sh

    step "Oracle maths & pow/powf parity gates"
    WORK="$maths_work" bash tools/parity/oracle_maths_selftest.sh
    WORK="$maths_work" bash tools/parity/run_maths_parity.sh
    WORK="$maths_work" bash tools/parity/run_pow_parity.sh
    WORK="$maths_work" bash tools/parity/run_powf_parity.sh

    step "DSP, core, and drivetrain parity gates"
    WORK="$parity_work" bash tools/parity/run_dsp_parity.sh
    WORK="$parity_work" bash tools/parity/run_core_parity.sh
    WORK="$parity_work" bash tools/parity/run_drivetrain_parity.sh

    step "Script parity & conformance gates"
    WORK="$parity_work" bash tools/parity/run_script_parity.sh --keep
    WORK="$parity_work" python3 tools/parity/run_conformance.py --summary

    step "Audio parity gate (51 renders)"
    WORK="$parity_work" bash tools/parity/run_audio_parity.sh

    if [ "$RUN_PERF" -eq 1 ]; then
        step "Performance benchmark (port vs C++)"
        WORK="$parity_work" bash tools/parity/measure_performance.sh
    fi
}

if [ "$RUN_FAST" -eq 1 ]; then
    run_fast_suite
fi

if [ "$RUN_GATES" -eq 1 ]; then
    run_gates_suite
fi

printf '\nPASS: verify_local.sh completed successfully\n'

#!/usr/bin/env bash
# Where the compiler is, and which flags it needs: asked, not assumed.
#
#   source "$HERE/toolchain.sh"
#
# Every gate in this directory compiles Rust. In the environment this project is
# developed in, that compiler is the one `rust/tools/bootstrap-toolchain.sh`
# installed -- a PyPI wheel that ships no linker -- and built with nothing else,
# `cargo` fails at the link step:
#
#   error: the self-contained linker was requested, but it wasn't found in the
#   target's sysroot, or in rustc's sysroot
#
# So the flags matter as much as the path does. Neither is restated here: the
# script that installed the toolchain knows both and prints them with `--env`,
# which touches no network and no files. Ask it. A rustup user, whose compiler
# needs neither the path nor the flags, is left exactly as they are.
#
# The prefix is looked for in the three places it can be: `$RUST_PREFIX`, if the
# caller set one; the checkout's `.toolchain/rust`, where the install path puts
# it; and `/tmp/rust-toolchain`, where a snapshot-capped sandbox puts it because
# `/tmp` is outside the checkout and does not count against the snapshot. See
# `AGENTS.md` and `docs/toolchain-performance.md` §15.

TOOLCHAIN_PARITY_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
TOOLCHAIN_REPO_ROOT="$(cd "$TOOLCHAIN_PARITY_DIR/../../.." && pwd)"
TOOLCHAIN_BOOTSTRAP="$TOOLCHAIN_REPO_ROOT/rust/tools/bootstrap-toolchain.sh"

if [ -z "${RUST_PREFIX:-}" ]; then
    for TOOLCHAIN_CANDIDATE in "$TOOLCHAIN_REPO_ROOT/.toolchain/rust" /tmp/rust-toolchain; do
        if [ -x "$TOOLCHAIN_CANDIDATE/bin/cargo" ]; then
            RUST_PREFIX="$TOOLCHAIN_CANDIDATE"
            break
        fi
    done
fi

# A prefix outside the checkout pairs with a cache outside it, which is what the
# sandbox recipe does (`RUST_PREFIX=/tmp/rust-toolchain CARGO_HOME=/tmp/cargo-home`).
# Without this the cache would land back in the checkout the prefix just left.
if [ -n "${RUST_PREFIX:-}" ]; then
    case "$RUST_PREFIX" in
        "$TOOLCHAIN_REPO_ROOT"/*) ;;
        *) export CARGO_HOME="${CARGO_HOME:-/tmp/cargo-home}" ;;
    esac
    if [ -f "$TOOLCHAIN_BOOTSTRAP" ]; then
        eval "$(RUST_PREFIX="$RUST_PREFIX" "$TOOLCHAIN_BOOTSTRAP" --env)"
    fi
fi

if ! command -v cargo > /dev/null 2>&1; then
    echo "FAIL: no cargo on PATH, and no toolchain in .toolchain/rust or /tmp/rust-toolchain." >&2
    echo "      Install the pin with rust/tools/bootstrap-toolchain.sh -- see AGENTS.md." >&2
    exit 1
fi

unset TOOLCHAIN_PARITY_DIR TOOLCHAIN_REPO_ROOT TOOLCHAIN_BOOTSTRAP TOOLCHAIN_CANDIDATE

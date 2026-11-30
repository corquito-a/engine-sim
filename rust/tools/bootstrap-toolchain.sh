#!/usr/bin/env bash
# Installs the pinned Rust toolchain inside the repository, without rustup.
#
#   ./bootstrap-toolchain.sh              install <repo>/.toolchain/rust
#   ./bootstrap-toolchain.sh --env        print the exports that select it
#   RUST_VERSION=1.88.0 ./bootstrap-toolchain.sh   install a different one
#
# The version comes from `rust/rust-toolchain.toml` -- the same file `cargo`
# reads -- so pinning and installing cannot drift apart, and the prefix defaults
# to `.toolchain/rust` *inside the checkout*: this environment resets anything
# outside the workspace between sessions, and a toolchain outside it is a
# 560 MB reinstall. `.toolchain/` is in `.git/info/exclude`, so it never shows
# up in `git status`; see `docs/toolchain-performance.md` §14.
#
# `static.rust-lang.org` is unreachable from this sandbox, but the official Rust
# release tarballs are republished on the npm registry as `@rustbin/*`, one
# package per component, with the Rust version and target in the package name.
# We fetch each component, run its own `install.sh` (each tarball ships one, and
# each knows its own layout), and merge them into a normal prefix.
#
# Components whose npm package version is not the Rust version -- cargo is
# `0.89.0` when rustc is `1.88.0` -- are handled by asking the registry for the
# tarball rather than building the file name here.
set -euo pipefail

HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
RUST_DIR="$(cd "$HERE/.." && pwd)"
REPO_ROOT="$(cd "$RUST_DIR/.." && pwd)"

TOOLCHAIN_FILE="$RUST_DIR/rust-toolchain.toml"
DEFAULT_PREFIX="$REPO_ROOT/.toolchain/rust"
DEFAULT_CARGO_HOME="$REPO_ROOT/.toolchain/cargo-home"
PREFIX="${RUST_PREFIX:-$DEFAULT_PREFIX}"
CARGO_HOME_DIR="${CARGO_HOME:-$DEFAULT_CARGO_HOME}"
TARGET="${RUST_TARGET:-x86_64-unknown-linux-gnu}"
REGISTRY="https://registry.npmjs.org/@rustbin"

# The pin, from the file cargo itself reads, unless told otherwise.
if [ -z "${RUST_VERSION:-}" ]; then
    if [ ! -f "$TOOLCHAIN_FILE" ]; then
        echo "error: $TOOLCHAIN_FILE is missing; it is what pins the toolchain" >&2
        exit 1
    fi
    RUST_VERSION="$(sed -n 's/^[[:space:]]*channel[[:space:]]*=[[:space:]]*"\([^"]*\)".*/\1/p' "$TOOLCHAIN_FILE" | head -1)"
    if [ -z "$RUST_VERSION" ]; then
        echo "error: no 'channel = \"...\"' line in $TOOLCHAIN_FILE" >&2
        exit 1
    fi
fi

env_text() {
    cat <<EOF
export PATH="$PREFIX/bin:\$PATH"
export LD_LIBRARY_PATH="$PREFIX/lib\${LD_LIBRARY_PATH:+:\$LD_LIBRARY_PATH}"
export CARGO_HOME="$CARGO_HOME_DIR"
EOF
}

if [ "${1:-}" = "--env" ]; then
    env_text
    exit 0
fi

if [ -n "${1:-}" ] && [ "${1:-}" != "--env" ]; then
    PREFIX="$1"
fi

installed_version() {
    [ -x "$PREFIX/bin/rustc" ] || return 1
    "$PREFIX/bin/rustc" --version 2>/dev/null | sed -n 's/^rustc \([0-9][^ ]*\).*/\1/p'
}

write_env_file() {
    if [ "$PREFIX" = "$DEFAULT_PREFIX" ]; then
        mkdir -p "$REPO_ROOT/.toolchain"
        env_text >"$REPO_ROOT/.toolchain/env.sh"
    fi
}

if [ "$(installed_version || true)" = "$RUST_VERSION" ] && [ -x "$PREFIX/bin/cargo" ]; then
    write_env_file
    echo "toolchain $RUST_VERSION already installed at $PREFIX"
    "$PREFIX/bin/rustc" --version
    "$PREFIX/bin/cargo" --version
    exit 0
fi

WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

fetch_component() {
    local name="$1"
    local package="@rustbin/${name}-${RUST_VERSION}-${TARGET}"
    local url

    if ! url="$(curl -sfL "$REGISTRY/${package#@rustbin/}" | jq -r '.versions | to_entries[0].value.dist.tarball')" || [ -z "$url" ]; then
        echo "error: the npm registry has no '@rustbin/${name}-${RUST_VERSION}-${TARGET}'." >&2
        echo "       This mirror stops at 1.88.0 for this target, so the pin in" >&2
        echo "       rust/rust-toolchain.toml cannot be installed from here. Either" >&2
        echo "       install it where static.rust-lang.org is reachable, or run" >&2
        echo "       RUST_VERSION=1.88.0 $0 and note the deviation." >&2
        exit 1
    fi

    echo "fetching ${package#@rustbin/}"
    mkdir -p "$WORK/$name"
    curl -sfL -o "$WORK/$name/component.tgz" "$url"
    tar xzf "$WORK/$name/component.tgz" -C "$WORK/$name"
    ( cd "$WORK/$name/package" && ./install.sh --prefix="$PREFIX" --disable-ldconfig >/dev/null )
}

mkdir -p "$PREFIX" "$CARGO_HOME_DIR"

fetch_component rustc
fetch_component rust-std
fetch_component cargo

# `rustfmt` ships from the registry too, under its own version; it is optional
# here because neither the build nor the gates need it.
if [ "${RUST_WITHOUT_RUSTFMT:-0}" != "1" ]; then
    fetch_component rustfmt || echo "note: rustfmt not installed" >&2
fi

write_env_file

echo
echo "installed at $PREFIX:"
"$PREFIX/bin/rustc" --version
"$PREFIX/bin/cargo" --version

actual="$(installed_version)"
if [ "$actual" != "$RUST_VERSION" ]; then
    echo "error: asked for $RUST_VERSION, got $actual" >&2
    exit 1
fi

echo
if [ "$PREFIX" = "$DEFAULT_PREFIX" ]; then
    echo "select it with:  source \"$REPO_ROOT/.toolchain/env.sh\""
else
    echo "select it with:"
    env_text | sed 's/^/  /'
fi
echo "(CARGO_HOME is $CARGO_HOME_DIR so the registry cache lives in the checkout too)"

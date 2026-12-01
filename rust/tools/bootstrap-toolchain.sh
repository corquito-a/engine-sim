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
# `static.rust-lang.org` is unreachable from this sandbox, so there are two
# mirrors and they are tried in this order:
#
#   1. PyPI, `rustc-bin`: wheels that *are* a Rust distribution, one per target,
#      unpacked as a normal prefix (`rust/bin/rustc`, `rust/lib/rustlib/...`).
#      Their release numbers follow the compiler's -- `1.100.0.post3` is
#      `rustc 1.100.0` -- so the pin can be installed exactly. They ship rustc,
#      cargo and rustdoc and nothing else: no rustfmt, no clippy, no llvm-tools.
#      This is the route `docs/toolchain-performance.md` §1 measured on.
#
#   2. npm, `@rustbin/*`: one package per component, with the compiler version
#      and target in the package name. That mirror is frozen at 1.88.0, so it is
#      the fallback -- used for any pin PyPI does not carry, and for the second
#      compiler the §2 comparison needs. We fetch each component, run its own
#      `install.sh` (each tarball ships one, and each knows its own layout), and
#      merge them into a normal prefix. Components whose npm package version is
#      not the Rust version -- cargo is `0.89.0` when rustc is `1.88.0` -- are
#      handled by asking the registry for the tarball rather than building the
#      file name here.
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

# PyPI first: `rustc-bin==<pin>.*` (the wildcard admits the `.postN` repackagings
# of the same compiler, and nothing above it -- `1.100.1` is a different rustc).
# Its dependencies carry the driver and LLVM runtime, so they are installed with
# it; `--no-deps` produces a rustc that cannot start.
install_from_pypi() {
    local work="$1"

    if ! command -v python3 >/dev/null 2>&1; then
        return 1
    fi

    echo "asking PyPI for rustc-bin ${RUST_VERSION}.*"
    # `--break-system-packages` is a newer pip flag; older pips reject it, and
    # do not need it for a `--target` install.
    if ! python3 -m pip install --quiet --disable-pip-version-check --no-cache-dir \
        --break-system-packages --target "$work/pypi" "rustc-bin==${RUST_VERSION}.*" \
        >"$work/pypi.log" 2>&1; then
        if ! python3 -m pip install --quiet --disable-pip-version-check --no-cache-dir \
            --target "$work/pypi" "rustc-bin==${RUST_VERSION}.*" \
            >>"$work/pypi.log" 2>&1; then
            echo "note: PyPI has no rustc-bin for ${RUST_VERSION} (see $work/pypi.log)" >&2
            return 1
        fi
    fi

    if [ ! -x "$work/pypi/rust/bin/rustc" ]; then
        echo "note: the rustc-bin wheel for ${RUST_VERSION} has no rust/bin/rustc" >&2
        return 1
    fi

    mkdir -p "$PREFIX"
    cp -r "$work/pypi/rust/." "$PREFIX/"
    echo "installed ${RUST_VERSION} from PyPI (rustc-bin): rustc, cargo, rustdoc"
    echo "note: that wheel ships no rustfmt and no clippy; run them where rustup can reach a dist server, or in CI"
    echo "note: it also ships no self-contained linker, and this target asks for lld."
    echo "      build with the system linker:"
    echo "        export RUSTFLAGS=\"-C link-self-contained=no -C link-arg=-fuse-ld=bfd\""
    echo "      doctests are compiled by rustdoc, which does not get RUSTFLAGS:"
    echo "        export RUSTDOCFLAGS=\"\$RUSTFLAGS\""
    return 0
}

fetch_component() {
    local name="$1"
    local package="@rustbin/${name}-${RUST_VERSION}-${TARGET}"
    local url

    if ! url="$(curl -sfL "$REGISTRY/${package#@rustbin/}" | jq -r '.versions | to_entries[0].value.dist.tarball')" || [ -z "$url" ]; then
        echo "error: the npm registry has no '@rustbin/${name}-${RUST_VERSION}-${TARGET}'." >&2
        echo "       PyPI had no rustc-bin for ${RUST_VERSION} either, and this npm" >&2
        echo "       mirror stops at 1.88.0. So the pin in rust/rust-toolchain.toml" >&2
        echo "       cannot be installed from here. Either install it where" >&2
        echo "       static.rust-lang.org is reachable, or run" >&2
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

if install_from_pypi "$WORK"; then
    ROUTE="PyPI"
else
    echo "falling back to npm (@rustbin), which carries 1.88.0 and nothing later" >&2
    fetch_component rustc
    fetch_component rust-std
    fetch_component cargo

    # `rustfmt` ships from the registry too, under its own version; it is optional
    # here because neither the build nor the gates need it.
    if [ "${RUST_WITHOUT_RUSTFMT:-0}" != "1" ]; then
        fetch_component rustfmt || echo "note: rustfmt not installed" >&2
    fi
    ROUTE="npm"
fi

write_env_file

echo
echo "installed at $PREFIX (from $ROUTE):"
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

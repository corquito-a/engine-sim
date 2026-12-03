#!/usr/bin/env bash
# One set of maths, on both sides of every gate.
#
# The oracle is C++ and calls `sin`, `cos`, `pow` and friends through `<cmath>`.
# Left alone it gets the C library of the machine running the gate -- which is
# glibc here, UCRT on Windows, and a different glibc on a different runner. The
# port gets `engine-sim-maths`, the pure-Rust musl port at
# `rust/vendor/libm-0.2.11`. Two libraries, two sets of bits, and 44 508 samples
# of audio turn one ULP into a different engine (`docs/toolchain-performance.md`
# §9).
#
# So the oracle is linked against the archive built from `engine-sim-maths`, and
# its `sin` *is* the port's `sin` -- not an argument, the same object code. Two
# flags make that true rather than nearly true:
#
#   -fno-builtin-sin/cos/sincos/...  GCC turns `std::sin(x)`, `std::cos(x)` into
#                                    one `sincos` call at -O2. That is glibc's
#                                    function, and it would slip past the archive.
#   -ffp-contract=off                no `a*b + c` into FMA: the original's
#                                    operation order is the specification, and
#                                    contraction would change both sides' bits
#                                    in ways that only show up as divergence.
#
# Both are set here rather than in each script so that a new harness cannot
# forget them, and `oracle_maths_check` fails a build whose binary does not
# provably contain them.

ORACLE_MATHS_FLAGS=(
    -fno-builtin-sin -fno-builtin-cos -fno-builtin-sincos
    -fno-builtin-tan -fno-builtin-exp -fno-builtin-pow
    -fno-builtin-tanh -fno-builtin-acos
    -fno-builtin-sinf -fno-builtin-cosf -fno-builtin-sincosf
    -fno-builtin-tanf -fno-builtin-expf -fno-builtin-powf
    -fno-builtin-tanhf -fno-builtin-acosf
    -ffp-contract=off
)

# The oracle's compiler.
gxx() {
    g++ "${ORACLE_MATHS_FLAGS[@]}" "$@"
}

# Build (once) and echo the archive the oracle is linked against.
oracle_maths_archive() {
    local rust_dir="$1"
    local cargo="${CARGO:-cargo}"

    "$cargo" build --release --quiet --manifest-path "$rust_dir/Cargo.toml" \
        -p engine-sim-maths >/dev/null || {
        echo "FAIL: could not build engine-sim-maths" >&2
        return 1
    }

    echo "$rust_dir/target/release/libengine_sim_maths.a"
}

# Everything the archive needs from the platform to link.
#
#   $1  rust directory
#
# `-lpthread -ldl -lm` are how a Rust staticlib is satisfied on ELF. Windows has
# none of the three as separate libraries -- threads and the loader are the
# runtime, and mingw links them by default -- so asking for them there fails at
# the link step with "cannot find -lpthread", which reads like a missing package
# rather than a platform difference.
oracle_maths_libs() {
    local archive
    archive=$(oracle_maths_archive "$1") || return 1

    # Windows is not a list this file can carry. rustup's `windows-gnu` import
    # libraries are newer than the ones beside the C++ compiler -- `WaitOnAddress`
    # and `WakeByAddress*` are exported from theirs and from nothing in an older
    # mingw, which surfaces as
    #
    #   undefined reference to `WakeByAddressSingle'
    #
    # with no hint that a newer import library exists -- so the directory goes
    # first, and the library list is not guessed: `rustc` prints the set a
    # staticlib needs with `--print native-static-libs`, which is the same answer
    # the compiler gives itself when it links one of its own. On ELF the set is
    # `-lpthread -ldl -lm` and is written down; on Windows it is asked for.
    local sysroot flags
    case "$(uname -s)" in
        MINGW*|MSYS*|CYGWIN*)
            sysroot=$(rustc --print sysroot 2>/dev/null) || sysroot=""
            if [ -z "$sysroot" ]; then
                echo "FAIL: no rustc to ask where the windows-gnu import libraries are" >&2
                return 1
            fi
            flags=$("${CARGO:-cargo}" rustc --release --quiet \
                        --manifest-path "$1/Cargo.toml" -p engine-sim-maths \
                        --crate-type staticlib -- --print native-static-libs 2>&1 \
                    | sed -n 's/^note: native-static-libs: //p' | tail -1)
            if [ -z "$flags" ]; then
                echo "FAIL: rustc printed no native-static-libs for this target" >&2
                return 1
            fi

            # Named by full path, not through `-L`: that directory also holds a
            # `crt2.o` for rustup's own C runtime, and putting it on the search
            # path makes g++ link *that* startup object against MSYS2's msvcrt,
            # which fails on `_crt_atexit`. An import library named in full is
            # just a file; a search path is a decision about everything else too.
            local self_contained="$sysroot/lib/rustlib/x86_64-pc-windows-gnu/lib/self-contained"
            local resolved=""
            for flag in $flags; do
                case "$flag" in
                    -l*)
                        local candidate="$self_contained/lib${flag#-l}.a"
                        if [ -f "$candidate" ]; then
                            resolved="$resolved $candidate"
                        else
                            resolved="$resolved $flag"
                        fi
                        ;;
                    *) resolved="$resolved $flag" ;;
                esac
            done
            echo "$archive$resolved"
            ;;
        *) echo "$archive -lpthread -ldl -lm" ;;
    esac
}

# Fail unless `$1` resolves its maths through the archive.
#
# `sin` and the fused `sincos` must both be defined in the binary: GCC turns
# `std::sin(x); std::cos(x)` into one `sincos` call at -O2, and for `float` no
# builtin flag prevents it, so the archive exports the fused form too.
oracle_maths_check() {
    local binary="$1"
    local listing

    # Both listings go to a file and are searched there, not through a pipe.
    # `grep -q` exits the moment it matches, which kills `nm` and `objdump` with
    # SIGPIPE, and every gate runs under `set -o pipefail` -- so the pipeline
    # reported failure *because the match was found first*. That showed up as
    # "script_reference was not linked against engine-sim-maths" on a binary that
    # contains `sin`, roughly nine runs in ten; and on the second check it was
    # worse than noise, because the same early exit hid a platform call instead
    # of inventing one.
    listing=$(mktemp "${TMPDIR:-/tmp}/oracle-maths.XXXXXX") || return 1

    # `sin` is referenced by every translation unit that does geometry, so its
    # presence is the cheap proof that the archive was linked at all. The fused
    # and float forms only appear if some call site uses them; when they do, the
    # plt check below catches a platform call.
    nm "$binary" > "$listing" 2>/dev/null
    if ! grep -q ' T sin$' "$listing"; then
        rm -f "$listing"
        echo "FAIL: $binary was not linked against engine-sim-maths" >&2
        return 1
    fi

    # Case-insensitive: binutils spells it `@plt` on some versions and `@PLT` on
    # others, and a check that only knows one spelling is a check that passes.
    objdump -d "$binary" > "$listing" 2>/dev/null
    if grep -qiE '(sincos|sin|cos|tan|exp|pow|tanh|acos)f?@plt' "$listing"; then
        echo "FAIL: $binary still calls the platform's maths:" >&2
        grep -oiE '(sincos|sin|cos|tan|exp|pow|tanh|acos)f?@plt' "$listing" | sort -u >&2
        rm -f "$listing"
        return 1
    fi

    rm -f "$listing"
}

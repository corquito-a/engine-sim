#!/usr/bin/env bash
# Typechecks the Windows-only code on a machine that is not running Windows.
#
# `win32`, `waveout` and the shell's window loop are behind `cfg(windows)`, so the
# only thing that compiles them is the Windows CI job -- a five-minute round trip
# for a missing parenthesis, on a change nobody can otherwise check. None of it
# needs Windows to *typecheck*: `extern "system"` declarations typecheck
# everywhere and are only linked on Windows, and every structure is plain data.
#
# So this removes the attributes in place, runs `cargo check`, and puts the files
# back from byte-for-byte temporary copies, preserving uncommitted edits. The
# restore trap also runs when transformation/checking fails or is interrupted.
# Do not edit these source files concurrently while this checker is running.
#
#   rust/tools/check-windows-code.sh            # the shell's Windows code
#   rust/tools/check-windows-code.sh --tests    # ... and its tests
#
# What this does *not* tell you: whether the window opens, whether the sound card
# works, or whether a Win32 structure is in the right order. Those need Windows,
# and `--selftest` on a real machine is what answers them.
set -euo pipefail

cd "$(dirname "$0")/.."

backup=$(mktemp -d "${TMPDIR:-/tmp}/engine-sim-windows-check.XXXXXXXX")
cp -p crates/engine-sim-shell/src/*.rs "$backup/"
restore() {
    # Keep the backup if restoration fails, so the original bytes are recoverable.
    if cp -p "$backup/"*.rs crates/engine-sim-shell/src/; then
        rm -rf -- "$backup"
    else
        echo "source restoration failed; originals retained at $backup" >&2
        return 1
    fi
}
trap restore EXIT
trap 'exit 130' INT
trap 'exit 143' TERM

python3 - <<'PY'
import pathlib

shell = pathlib.Path("crates/engine-sim-shell/src")

# The two device modules. `waveout` first, so the order in `lib.rs` is preserved.
lib = shell / "lib.rs"
text = lib.read_text()
before = text
text = text.replace(
    "#[cfg(any(windows, test))]\npub mod waveout;\n#[cfg(any(windows, test))]\npub mod win32;",
    "pub mod waveout;\npub mod win32;",
)
assert text != before, "lib.rs: the cfg(windows) module declarations moved"
text = text.replace("#[cfg(any(windows, test))]\nmod file_dialog;", "mod file_dialog;")
lib.write_text(text)

# The window loop and its two siblings: the real function replaces the stub that
# says "Windows x64 only", and the two `finish`/import attributes go as well.
main = shell / "main.rs"
text = main.read_text()
before = text

stub = "#[cfg(not(windows))]\nfn windows_app("
real = "#[cfg(windows)]\nfn windows_app("
assert stub in text and real in text, "main.rs: the two windows_app definitions moved"
text = text[: text.index(stub)] + text[text.index(real) :]

text = text.replace("#[cfg(windows)]\nfn windows_app(", "fn windows_app(")
text = text.replace("#[cfg(windows)]\nfn finish(", "fn finish(")
text = text.replace(
    "#[cfg(windows)]\nuse engine_sim_cli::AudioSink;",
    "use engine_sim_cli::AudioSink;",
)
for marker in (
    "#[cfg(any(windows, test))]\ntrait ShellHost {",
    "#[cfg(windows)]\nstruct Win32Host {",
    "#[cfg(windows)]\nimpl ShellHost for Win32Host {",
    "#[cfg(any(windows, test))]\nfn drain_opt_audio(",
    "#[cfg(any(windows, test))]\nfn run_session<",
):
    plain = marker.split("\n", 1)[1]
    assert marker in text, f"main.rs: missing {marker!r}"
    text = text.replace(marker, plain, 1)
# `--selftest` asks the sound card and the window in one of two blocks; turning the
# "not Windows" one into `if false` is what makes the other one compile here.
text = text.replace(
    '    #[cfg(windows)]\n    {\n        print("sound     ");',
    '    {\n        print("sound     ");',
)
text = text.replace(
    '    #[cfg(not(windows))]\n    {\n        print("sound     n/a',
    '    if false {\n        print("sound     n/a',
)
assert text != before, "main.rs: the window loop moved"
main.write_text(text)
PY

echo "checking the Windows code as this target..."
# The environment is left alone on purpose: whatever flags this machine needs to
# link a build script (`RUSTFLAGS`, a `.cargo/config.toml`) are the caller's, and
# overriding them here is how the first version of this script failed.
cargo check --release -p engine-sim-shell "$@"
echo "the Windows code typechecks here (it has not been run: that needs Windows)"

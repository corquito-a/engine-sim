#!/bin/bash
# The keyboard gate: `--keys` under a terminal, without a person at one.
#
# `--keys` was the one flag in the port that nothing had ever exercised: it needs
# a terminal, and CI has none. `script(1)` makes one -- it allocates a pty and
# forwards its own stdin to it -- so the two things the keyboard owes can both be
# checked here:
#
#   1. a key reaches the engine. The same paced run twice, once with `r` (wide
#      open) pressed partway through and once with nothing pressed, must not end
#      at the same rpm. The margin asked for is wide (the open run ends more than
#      twice as fast as the idle one) because this is a check that the path is
#      connected, not a measurement of it;
#
#   2. the settings come back. After an ordinary run, and after Ctrl-C, the pty
#      must read `echo`, `icanon` and `isig` all on. `stty -isig` is off, so the
#      interrupt arrives as byte 0x03 and requests cooperative shutdown. The
#      owning thread closes audio and restores settings before returning 130,
#      which is checked by reading the terminal state back afterwards. Without that, a
#      terminal is left with echo off and `-icanon`, which is what the first
#      version of this did.
#
# `script` is util-linux's; if it is not on this machine the gate says so and
# exits 0, because a missing pty tool is not a port that has stopped working.
#
#   ./run_keys_pty.sh
set -uo pipefail

root=$(CDPATH= cd -- "$(dirname -- "$0")/../../.." && pwd)
cd "$root/rust"

if ! command -v script > /dev/null 2>&1; then
    echo "skipped: no script(1) on this machine, so no pty for --keys"
    exit 0
fi

cargo build --offline --release -q -p engine-sim-play || exit 1

player="$root/rust/target/release/engine-sim-play"
script_mr="$root/assets/main.mr"
search=(--search "$root/es" --search "$root/assets")

failures=0

# The rpm line the summary prints, from a run inside a pty.
final_rpm() {
    script -qec "$player --pacing --keys --seconds 3 $script_mr ${search[*]}" \
        /dev/null 2>&1 | tr -d '\r' | sed -n 's/^rpm .*(final \([0-9]*\)).*/\1/p' | tail -1
}

# The player reads the pty and this feeds it. The sleeps are wall time: `--pacing`
# holds the run to real time, so `--seconds 3` is three seconds of it.
echo "== keyboard, no key pressed"
idle=$( ( sleep 3.4 ) | script -qec \
    "$player --pacing --keys --seconds 3 $script_mr ${search[*]}" /dev/null 2>&1 |
    tr -d '\r' | sed -n 's/^rpm .*(final \([0-9]*\)).*/\1/p' | tail -1)

echo "== keyboard, 'r' pressed at 1.5 s"
open=$( ( sleep 1.5; printf 'r'; sleep 2.5 ) | script -qec \
    "$player --pacing --keys --seconds 3 $script_mr ${search[*]}" /dev/null 2>&1 |
    tr -d '\r' | sed -n 's/^rpm .*(final \([0-9]*\)).*/\1/p' | tail -1)

if [ -z "$idle" ] || [ -z "$open" ]; then
    echo "FAIL: a run printed no rpm line (idle='$idle' open='$open')"
    failures=$((failures + 1))
elif [ "$open" -le $((idle * 2)) ]; then
    echo "FAIL: 'r' did not open the throttle (idle ${idle} rpm, open ${open} rpm)"
    failures=$((failures + 1))
else
    echo "   idle ${idle} rpm, with 'r' ${open} rpm"
fi

echo "== Ctrl-C cooperatively closes audio, restores terminal, and skips exports"
probe=$(mktemp)
exports=$(mktemp -d)
trap 'rm -f "$probe"; rm -rf "$exports"' EXIT

for audio_mode in worker inline; do
    flag=""
    if [ "$audio_mode" = inline ]; then flag="--no-async-audio"; fi
    printf 'existing wav\n' > "$exports/existing.wav"
    printf 'existing csv\n' > "$exports/existing.csv"
    cat > "$probe" <<PROBE
trap : INT
$player --pacing --keys --seconds 10 $flag --wav "$exports/existing.wav" --csv "$exports/existing.csv" $script_mr ${search[*]} > "$exports/output" 2>&1
echo "exit=\$?"
stty -a | tr ' ' '\n' | grep -E '^(icanon|-icanon|echo|-echo|isig|-isig)\$' | sort | tr '\n' ' '
echo
PROBE
    chmod +x "$probe"
    state=$( ( sleep 1.2; printf '\003'; sleep 0.5 ) | timeout 20 script -qec "$probe" /dev/null 2>&1 | tr -d '\r')
    if ! printf '%s' "$state" | grep -q 'exit=130'; then
        echo "FAIL: $audio_mode Ctrl-C did not exit 130 ($state)"
        failures=$((failures + 1))
    elif ! printf '%s' "$state" | grep -q 'echo icanon isig'; then
        echo "FAIL: $audio_mode terminal was not restored ($state)"
        failures=$((failures + 1))
    elif ! grep -q 'interrupted, audio closed and terminal restored' "$exports/output"; then
        echo "FAIL: $audio_mode did not return through cooperative cleanup"
        failures=$((failures + 1))
    elif [ "$(cat "$exports/existing.wav")" != 'existing wav' ] || [ "$(cat "$exports/existing.csv")" != 'existing csv' ]; then
        echo "FAIL: $audio_mode interruption overwrote export destinations"
        failures=$((failures + 1))
    else
        echo "   $audio_mode: closed, restored, exit 130; export destinations unchanged"
    fi
done

echo "== an ordinary run puts them back too"
normal=$(mktemp)

cat > "$normal" <<NORMAL
$player --pacing --keys --seconds 2 $script_mr ${search[*]} > /dev/null 2>&1
echo "exit=\$?"
stty -a | tr ' ' '\n' | grep -E '^(icanon|-icanon|echo|-echo|isig|-isig)\$' | sort | tr '\n' ' '
echo
NORMAL
chmod +x "$normal"

state=$( ( sleep 2.6 ) | script -qec "$normal" /dev/null 2>&1 | tr -d '\r')
rm -f "$normal"

if ! printf '%s' "$state" | grep -q 'exit=0'; then
    echo "FAIL: the run did not finish cleanly ($state)"
    failures=$((failures + 1))
elif ! printf '%s' "$state" | grep -q 'echo icanon isig'; then
    echo "FAIL: the settings were not put back ($state)"
    failures=$((failures + 1))
else
    echo "   restored: $(printf '%s' "$state" | grep -o 'echo icanon isig')"
fi

echo "== a post-run output error restores the terminal too"
error_probe=$(mktemp)
cat > "$error_probe" <<ERROR_PROBE
$player --null-device --keys --seconds 0 --wav /dev/null/not-a-file $script_mr ${search[*]} > /dev/null 2>&1
echo "exit=\$?"
stty -a | tr ' ' '\n' | grep -E '^(icanon|-icanon|echo|-echo|isig|-isig)\$' | sort | tr '\n' ' '
echo
ERROR_PROBE
chmod +x "$error_probe"
state=$(script -qec "$error_probe" /dev/null < /dev/null 2>&1 | tr -d '\r')
rm -f "$error_probe"
if ! printf '%s' "$state" | grep -q 'exit=1'; then
    echo "FAIL: output error did not fail the run ($state)"
    failures=$((failures + 1))
elif ! printf '%s' "$state" | grep -q 'echo icanon isig'; then
    echo "FAIL: output error left terminal settings changed ($state)"
    failures=$((failures + 1))
else
    echo "   restored after output failure: echo icanon isig"
fi

if [ "$failures" -ne 0 ]; then
    echo "FAIL: the keyboard does not behave"
    exit 1
fi

echo "PASS: keys reach the engine through a terminal, and the terminal comes back either way"

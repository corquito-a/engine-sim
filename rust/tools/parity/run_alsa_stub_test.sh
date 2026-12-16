#!/usr/bin/env bash
set -euo pipefail

# Build a minimal stub `libasound.so.2` / `libasound.so`, link `engine-sim-play`
# with `--features alsa`, and exercise `--device`, `ENGINE_SIM_ALSA_DEVICE`,
# `-EPIPE` recovery, `--wav`, and open-failure behavior without audio hardware.

ROOT="$(cd "$(dirname "$0")/../../.." && pwd)"
source "$(dirname "$0")/toolchain.sh"
WORK="${WORK:-${TMPDIR:-/tmp}/engine-sim-alsa-stub}"
mkdir -p "$WORK"
if [[ "${KEEP_WORK:-0}" != "1" ]]; then
    trap 'rm -rf "$WORK"' EXIT
fi

cat > "$WORK/asound_stub.c" <<'EOF'
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct snd_pcm_t {
    int dummy;
} snd_pcm_t;
typedef struct snd_pcm_hw_params_t {
    int dummy;
} snd_pcm_hw_params_t;

static FILE *trace_file(void) {
    const char *p = getenv("ALSA_STUB_LOG");
    return p ? fopen(p, "a") : NULL;
}

static void log_ev(const char *fmt, const char *arg, long val) {
    FILE *f = trace_file();
    if (!f) return;
    fprintf(f, fmt, arg ? arg : "", val);
    fclose(f);
}

int snd_pcm_open(snd_pcm_t **pcm, const char *name, int stream, int mode) {
    (void)stream;
    (void)mode;
    log_ev("open:%s:%ld\n", name, 0);
    if (getenv("ALSA_STUB_FAIL_OPEN")) {
        return -19; /* -ENODEV */
    }
    *pcm = (snd_pcm_t *)malloc(sizeof(snd_pcm_t));
    return *pcm ? 0 : -12;
}

int snd_pcm_close(snd_pcm_t *pcm) {
    log_ev("close:%s:%ld\n", "", 0);
    free(pcm);
    return 0;
}

int snd_pcm_hw_params_malloc(snd_pcm_hw_params_t **params) {
    *params = (snd_pcm_hw_params_t *)malloc(sizeof(snd_pcm_hw_params_t));
    return *params ? 0 : -12;
}

void snd_pcm_hw_params_free(snd_pcm_hw_params_t *params) { free(params); }
int snd_pcm_hw_params_any(snd_pcm_t *pcm, snd_pcm_hw_params_t *params) { (void)pcm; (void)params; return 0; }
int snd_pcm_hw_params_set_access(snd_pcm_t *pcm, snd_pcm_hw_params_t *params, int access) { (void)pcm; (void)params; (void)access; return 0; }
int snd_pcm_hw_params_set_format(snd_pcm_t *pcm, snd_pcm_hw_params_t *params, int format) { (void)pcm; (void)params; (void)format; return 0; }
int snd_pcm_hw_params_set_channels(snd_pcm_t *pcm, snd_pcm_hw_params_t *params, unsigned int ch) { (void)pcm; (void)params; (void)ch; return 0; }
int snd_pcm_hw_params_set_rate(snd_pcm_t *pcm, snd_pcm_hw_params_t *params, unsigned int r, int d) { (void)pcm; (void)params; (void)r; (void)d; return 0; }
int snd_pcm_hw_params(snd_pcm_t *pcm, snd_pcm_hw_params_t *params) { (void)pcm; (void)params; return 0; }

long snd_pcm_writei(snd_pcm_t *pcm, const void *buf, unsigned long frames) {
    (void)pcm;
    (void)buf;
    static int injected = 0;
    if (!injected && getenv("ALSA_STUB_INJECT_EPIPE")) {
        injected = 1;
        log_ev("writei_epipe:%s:%ld\n", "", (long)frames);
        return -32; /* -EPIPE */
    }
    log_ev("writei:%s:%ld\n", "", (long)frames);
    return (long)frames;
}

int snd_pcm_recover(snd_pcm_t *pcm, int err, int silent) {
    (void)pcm;
    (void)silent;
    log_ev("recover:%s:%ld\n", "", (long)err);
    return 0;
}

int snd_pcm_delay(snd_pcm_t *pcm, long *delay) {
    (void)pcm;
    if (delay) *delay = 256;
    return 0;
}

int snd_pcm_drain(snd_pcm_t *pcm) {
    (void)pcm;
    log_ev("drain:%s:%ld\n", "", 0);
    return 0;
}

const char *snd_strerror(int error) {
    if (error == -19) return "No such device (stub)";
    if (error == -32) return "Broken pipe (stub)";
    return "Stub ALSA error";
}
EOF

gcc -shared -fPIC -O2 -Wl,-soname,libasound.so.2 "$WORK/asound_stub.c" -o "$WORK/libasound.so.2"
ln -sf libasound.so.2 "$WORK/libasound.so"

TARGET_DIR="$WORK/target"
cargo rustc --manifest-path "$ROOT/rust/Cargo.toml" \
    --target-dir "$TARGET_DIR" \
    --release --offline --locked \
    -p engine-sim-play --features alsa --bin engine-sim-play \
    -- -L "$WORK"

BIN="$TARGET_DIR/release/engine-sim-play"
LOG="$WORK/alsa.log"
WAV="$WORK/out.wav"
rm -f "$LOG" "$WAV"

# 1. Default `--device` + -EPIPE recovery + wav verification
ALSA_STUB_LOG="$LOG" ALSA_STUB_INJECT_EPIPE=1 LD_LIBRARY_PATH="$WORK" \
    "$BIN" "$ROOT/assets/main.mr" --search "$ROOT/es" --search "$ROOT/assets" \
    --seconds 0.25 --wav "$WAV" --quiet

grep -q '^open:default:0$' "$LOG"
grep -q '^writei_epipe::' "$LOG"
grep -q '^recover::-32$' "$LOG"
grep -q '^writei::' "$LOG"
grep -q '^drain::0$' "$LOG"
grep -q '^close::0$' "$LOG"
test -s "$WAV"

# 2. Override device via ENGINE_SIM_ALSA_DEVICE + --device failure handling
rm -f "$LOG"
ALSA_STUB_LOG="$LOG" ENGINE_SIM_ALSA_DEVICE=pipewire LD_LIBRARY_PATH="$WORK" \
    "$BIN" "$ROOT/assets/main.mr" --search "$ROOT/es" --search "$ROOT/assets" \
    --seconds 0.1 --device --quiet
grep -q '^open:pipewire:0$' "$LOG"

set +e
ERR_OUT="$(ALSA_STUB_FAIL_OPEN=1 LD_LIBRARY_PATH="$WORK" \
    "$BIN" "$ROOT/assets/main.mr" --search "$ROOT/es" --search "$ROOT/assets" \
    --seconds 0.1 --device 2>&1)"
ERR_RC=$?
set -e
if [[ "$ERR_RC" -eq 0 ]]; then
    echo "expected open failure to fail" >&2
    exit 1
fi
echo "$ERR_OUT" | grep -q "No such device (stub)"

# 3. Verify --device + --keys under a PTY restores terminal and closes ALSA
if command -v script > /dev/null 2>&1; then
    rm -f "$LOG"
    ( sleep 1.0; printf '\x03'; sleep 0.2 ) | script -qec \
        "ALSA_STUB_LOG=$LOG LD_LIBRARY_PATH=$WORK $BIN $ROOT/assets/main.mr --search $ROOT/es --search $ROOT/assets --device --keys --seconds 5" \
        /dev/null >/dev/null 2>&1 || true
    grep -q '^open:default:0$' "$LOG"
    grep -q '^drain::0$' "$LOG"
    grep -q '^close::0$' "$LOG"
fi

echo "alsa-stub: ok (default, EPIPE recover, ENGINE_SIM_ALSA_DEVICE, open failure, pty)"

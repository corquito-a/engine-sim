# Final repeated validation pass

2026-11-23; Linux sandbox, pinned Rust 1.100.0. Production sources at `549cf29`;
this follow-up adds only regression coverage and this evidence record.

## Cross-feature sequence matrix

The new CLI lifecycle test compares an inline reference against a simulator
running worker → inline → worker over three successive calls. It covers six
initial cancellation points (before any callback, from the first callback, and
from callbacks 2, 3, 5 and 8), followed by two cancelled restarts. At each phase
it checks exact audio bytes, frame/step counts, engine time, rigid-body angles,
rendered-sample totals, RNG continuation, one sink close and empty output queues.
There are 18 paired phases, with fixed bounds and no randomized unbounded loop.

This combines cancellation, worker/input ownership, output finalization and
repeated simulator reuse in one regression rather than checking them only in
isolation. It found no additional production defect.

## Repeated gates

Three debug and three release rounds each passed these 193 tests:

| suite | tests per round |
|---|---:|
| script library | 129 |
| generated curve validation/budget | 9 |
| inspection | 8 |
| publication | 13 |
| core audio lifecycle | 7 |
| core worker unit tests | 3 |
| CLI lifecycle, including the new matrix | 7 |
| ALSA-enabled player unit tests with fake C boundary | 17 |

Commands used `--locked --offline`; the player unit command used
`-p engine-sim-play --features alsa --bin engine-sim-play` so no real libasound
installation or audio device was needed. All commands had timeouts and captured
logs (`/tmp/final-review-{debug,release}-{1,2,3}.log`).

Additional complete gates passed:

- Workspace `cargo test --locked --offline --all-targets`, debug and release.
- Full script parity.
- Full audio parity: 5,299,421 samples across the matrix; 44 baseline renders
  unchanged, every sample matching the reference.
- Player parity: all nine CLI/null/paced runs write identical bytes.
- Keys PTY: control input, normal exit, post-run output failure, and cooperative
  Ctrl-C in worker and inline modes. Interruptions return 130, restore terminal
  state and leave existing WAV/CSV destinations unchanged.

Logs are `/tmp/final-review-{workspace-debug,workspace-release,script,audio,play,keys}.log`
in the review sandbox. They are local evidence, not persisted test artifacts.
No dependencies, production arithmetic or recorded baselines changed in this
follow-up. No push, PR or GitHub Actions was requested for this pass.

## Remaining boundaries

See `docs/audio-lifecycle-review.md`, `docs/player-device-review.md` and
`docs/cooperative-shutdown-review.md`. Physical ALSA playback is still untested.
Cooperative stop waits for a current frame/render and blocking device calls;
it is not a hard-timeout or hung-driver cancellation mechanism. Worker panics
remain terminal to that renderer, sink failures remain short writes, and terminal
restoration remains best effort. The successful Linux runs do not substitute
for Windows CI or real-library/device verification.

# Shell control integration inspection

2026-11-23; Linux sandbox, pinned Rust 1.100.0. Bounded, device-free tests.

## Findings

### Image budget froze input schedules

HeadlessRenderer returned immediately after its --frames budget reached zero,
before applying its --hold schedule. The CLI runner can keep simulating beyond
that point because duration is measured in rendered audio. Starter/throttle keys
scheduled to release later instead remained latched in the simulator.

A callback test with one requested image and S/R held only for the initial
interval reproduced starter_enabled remaining true after the interval. The
control callback now continues for the entire run; only screenshot production
stops at the image cap. The regression checks starter release, throttle target
and smoothing, and that the image is not rewritten. An executable test with
--frames 1 confirms the CSV continues beyond the first frame and the plate
returns toward closed after scheduled release. CSV reports plate position
(1 = closed), not the speed-control target.

### Invalid dyno bounds reached a panicking clamp

Scripts could construct simulators with reversed or NaN dyno bounds. Shell input
processing calls f64::clamp every frame even when the dyno is not engaged.
A bounded inspection probe reproduced the control-path panic with bounds [2,1].
A publication regression also reproduced simulator construction accepting those
unsafe bounds. The temporary expected-panic probe was not retained as a desired
API contract; its captured log is /tmp/control-dyno-panic-probe.log.

Simulator preflight now rejects nonfinite or reversed bounds while still
borrowing the pending publication, before WAV setup or one-shot transfer.
Tests cover reversed/NaN/infinite script bounds, repeated rejection, unchanged
inspection headers, no terminal script runtime error, and subsequent engine
inspection/build availability. A unit matrix verifies that finite ordered,
equal and negative ordered bounds retain their existing acceptance semantics.
This is simulator validation, not a change to publication/reference headers.

## Additional control coverage

Two real-simulator sequence tests exercise the public apply path: held starter,
throttle, clutch, slow-motion and edge-triggered ignition/dyno actions, followed
by an empty input snapshot and a subsequent press. Held actions release; explicit
toggles retain state until another press. A separate sequence holds fine control
and throttle, then loses the modifier, verifying the target is no longer latched.
These simulate the empty key list Window.keys supplies without focus; no actual
focus changes or OS keyboard events were generated. No change to the C++ control
arithmetic or trigger precedence was needed.

## Validation

Three debug and three release targeted rounds passed: 81 shell tests per round
(62 library, seven binary, two control integration, nine options integration,
one doctest) plus 130 script library and 14 publication tests, 225 total.
A release round initially exhausted its timeout waiting for Cargo's build lock;
remaining release rounds passed when retried after competing builds completed.
Full workspace --locked --offline --all-targets passed debug/release. Windows
sources/tests host-typechecked in release with guarded files backed up/restored.
Full script parity passed. Audio parity matched 5,299,421 samples and all 44
unchanged baseline renders. Player parity and keys PTY passed. Logs: /tmp/control-*.
No baselines, dependencies, physical-device tests, PRs, pushes or Actions changed.

## Boundaries

Engine and Controls fields remain publicly mutable. Direct callers can still
inject invalid bounds or control state after preflight; this pass does not make
arbitrary live mutation safe. Frame times supplied by the validated command-line
path were reviewed; no new general invalid-f64 policy was added to apply.
Polling key snapshots cannot recover key transitions between frames. Reacquiring
focus with a physically held toggle key can appear as a new press under the
existing snapshot semantics; no new focus/key-event policy was introduced.
Headless Escape handling and PPM write-error reporting were not redesigned here.
Actual Windows focus behavior, driver calls and display output remain unverified.

## Follow-up: shell frame dimensions (2026-11-23)

The shared shell parser enforced only a 64x64 minimum. Window::open separately
checks native dimensions, but --still/--selftest/headless allocate a Framebuffer
without that boundary. A bounded debug binary probe with width usize::MAX and
height 64 panicked on framebuffer byte-size multiplication (exit 101); no large
allocation was attempted. A parser regression independently failed because it
accepted that value.

The shell now rejects dimensions above signed 32-bit drawing coordinates and
frame byte counts that overflow usize or exceed isize::MAX, before selecting a
mode, opening output or loading a script. This does not introduce a practical
resolution cap or guarantee allocation success: large representable images can
still exhaust memory. Framebuffer::new's public infallible API is unchanged;
direct library callers remain responsible for dimensions and allocation costs.

Tests cover each oversized axis, usize overflow, the Vec byte-length limit, and
normal 1920x1080 acceptance. Executable regressions check still/headless/selftest
return exit 1 with a useful diagnostic and do not create output. All 83 shell
tests passed debug and release, full workspace all-targets passed both profiles,
and Windows code/tests host-typechecked in release with source backups restored.
Logs: /tmp/dimensions-*. No engine/control arithmetic or render pixels changed;
full audio/script parity from the preceding inspection was not rerun for this
parser-only change. Actual Windows execution and 32-bit compilation remain untested.

## Follow-up: headless output errors (2026-11-23)

An executable regression used a regular file as the parent of --out, making
writes fail deterministically without permissions assumptions. Before the fix,
a 12-frame run emitted 12 write errors and exited 0, and its summary counted
attempts as rendered images. --every shared the same unchecked error path.

HeadlessRenderer now retains the first image error and stops further rendering/
write attempts. Input processing remains before that guard so scheduled releases
continue. After simulate finishes, run returns the saved error before WAV/CSV
exports or success summaries. Only successful image writes increment written or
consume the image budget. This is delayed error propagation, not cancellation:
the configured simulation still completes and already-written images are not
rolled back. Controller's public interface and simulation arithmetic are unchanged.

The executable test verifies normal and --every failure, exit 1, a single error
naming the destination, no success report, unchanged parent sentinel and unchanged
pre-existing WAV/CSV exports. A callback test repairs a failed destination between
frames and confirms no retries, stable first error, no success-count increment,
and starter/throttle release despite output failure. The successful image-budget
case remains covered by the same callback test.

All 84 shell tests passed debug/release; the final strengthened export-sentinel
regression also passed in the full workspace all-targets run in both profiles.
Windows code/tests host-typechecked in release. Formatter, whitespace, AGENTS
and plan checks passed before commit. Logs: /tmp/image-error-*. Full audio/script
parity was not repeated for this output-error-only change. No device execution,
atomic file replacement, output rollback or bounded filesystem latency is claimed.

## Follow-up: CLI timing count representation (2026-11-23)

The shared CLI parser accepted infinity and extremely large finite duration/FPS
values. A bounded debug CLI run with --seconds inf reproduced an overflow panic
in simulate's frame-guard +16 calculation before simulation steps. Float casts
saturated to usize::MAX, so the ostensibly finite runaway guard itself overflowed
(in release it could wrap). The parser regression also failed before the fix.

Options parsing now rejects nonfinite duration/FPS and sample/frame products
outside integer representation, reserving the frame guard's 16-count margin.
Strict float upper bounds avoid rounding usize::MAX upward on 64-bit hosts.
Normal positive-duration and FPS>=1 constraints remain. Tests cover infinity,
large finite individual values, and jointly overflowing products. Executable
checks use a missing script to ensure these errors precede script loading.
This is not a practical run-time/memory cap; large representable requests remain
possible. Direct mutation of public Options bypasses parsing and is not made safe.

Full workspace all-targets passed debug/release and Windows code/tests
host-typechecked with the fix. Logs: /tmp/timing-*. Initial workspace validation
failed only because the refreshed sandbox lacked piranha; initializing its pinned
submodule resolved that test. Full audio/script parity was not repeated.

The sandbox preserved source files but lost unpublished Git objects, leaving
HEAD at the original base. The last pushed history through 88f233b was fetched,
then preserved local lifecycle/control fixes were recovered as 100b7b9 after
fresh tests, formatting and plan checks. Previous local commit IDs in this
review are historical; recovery does not recreate their original objects.

## Follow-up: scheduled gear selection (2026-11-23)

The shared runner described --gear/--shift as selecting a gear once, but took a
frame-local gear Option and repopulated it from options.gear on the next frame.
After the shift time it therefore called change_gear with the requested gear on
every frame. A device-free real-simulator controller selected neutral after the
scheduled first gear; the next callback saw first gear again. The retained
regression failed before the fix with actual gear 0 versus expected -1.

The pending selection now starts from options.gear once per simulate call and is
consumed only after the engine-time shift threshold. Later controller shifts
remain effective. CLI one-based gear numbering and neutral conversion are
unchanged, as is controller callback order (scheduled actions precede callbacks).
The separate Windows native loop already selected its initial gear once and did
not need changing. Repeated simulate calls each create their own pending action.

The regression covers immediate and delayed selection, synchronous/asynchronous
audio, observed selection time, and a subsequent frame preserving the controller's
change. Full CLI tests and workspace all-targets tests passed debug/release.
Windows code/tests host-typechecked in release. Formatter, whitespace, AGENTS and
plan checks passed before commit. Logs: /tmp/gear-once-*. Full audio/script parity
and actual keyboard/device execution were not repeated for this scheduling fix.

## Follow-up: nonfinite control options (2026-11-23)

Inspection of scheduled controls found that --shift/--starter only rejected
negative values, --lift had no numeric-domain check, and --dyno only compared
against zero. A parser regression reproduced acceptance of --shift NaN. This is
a reproduced invalid-input acceptance finding, not a reproduced runtime panic:
NaN timestamps make time comparisons permanently false, while infinite timestamps
or dyno targets have no documented special CLI meaning.

Shared Options parsing now rejects NaN and either infinity for --shift, --starter,
--lift and --dyno, naming the offending flag. Existing finite constraints are
unchanged: zero shift/starter remains valid, negative shift/starter and nonpositive
dyno targets remain invalid, and finite negative lift retains its immediate-lift
behavior. No new practical magnitude cap or downstream numerical-safety guarantee
is claimed. Direct public Options mutation still bypasses parser guarantees.

The parser matrix covers all 12 flag/nonfinite combinations and retains finite
edge-case acceptance. An executable matrix verifies exit 1 and a flag-specific
finite-value diagnostic before a deliberately missing script is loaded. Full
workspace all-targets passed debug/release, and Windows code/tests host-typechecked
in release. Formatting, whitespace, AGENTS and plan checks passed before commit.
Logs: /tmp/finite-controls-*. Full audio/script parity was not repeated; simulation
and callback arithmetic did not change in this parser-only follow-up.

## Follow-up: invalid CLI gear consumed publication (2026-11-23)

CLI build checked --gear only after script simulator construction transferred
the one-shot published engine and installed its simulator/audio state. A bounded
real-program regression reproduced this: the first invalid-gear call returned the
range error, but the second returned 'already been consumed', preventing a
corrected retry.

CLI gear-range validation now precedes simulator construction, using the selected
transmission's ratio count or the application fallback. The fallback ratio array
is a shared script-build constant, avoiding a separately maintained CLI range.
No ratios, gear numbering, or successful-run arithmetic changed. Invalid gear
can now take diagnostic precedence over simulator prerequisites/WAV errors; this
is deliberate so the front-end rejection cannot consume the publication.

The regression loads both the minimal publication fixture (fallback transmission)
and assets/main.mr (script-selected transmission), rejects usize::MAX and one past
the available gear count, verifies unchanged inspection headers, then retries
successfully with the highest valid gear. A subsequent valid build still reports
consumption, preserving single-owner semantics. Public Options mutation is not
generally validated here; this change covers the existing fallible gear setup.

Full workspace all-targets passed debug/release and Windows code/tests
host-typechecked in release. Formatter, whitespace, AGENTS and plan checks passed
before commit. Logs: /tmp/gear-preflight-*. Full audio/script parity and device
execution were not repeated; the fallback ratios are byte-for-byte unchanged.

## Follow-up: frame guard exhaustion reported success (2026-11-23)

The finite runner guard prevented an unbounded no-audio run but did not expose
why the run ended. A bounded CLI probe using the minimal crankshaft-only
publication fixture and --seconds 0.001 ran 16 frames, produced zero samples and
exited 0. An executable regression reproduced an existing WAV being replaced
with that empty run. The high-FPS probe, by contrast, completed normally; no
high-FPS stall is claimed (/tmp/progress-high-fps.log).

Run now exposes StopReason (DurationReached, Cancelled, FrameLimit). simulate
still drains output and closes the sink on each normal-return path; it records
frame-limit exhaustion rather than silently conflating it with completion.
Run::ensure_complete rejects FrameLimit, while intentional cancellation remains
the front end's responsibility. CLI, null-device player and headless shell check
this before WAV/CSV exports or success summaries. Player terminal restoration
and the existing Ctrl-C exit-130 path still precede the check. Headless image
errors retain precedence, and already-written images are not rolled back.

Library tests distinguish all three outcomes, check guard termination at 16
frames with no impulse response in both audio modes, and verify sink closure.
CLI and headless executable tests preserve existing WAV sentinels; the player
null-device regression checks the error. The initial player test omitted its
required sink flag and was corrected to --null-device before validation.

Full workspace all-targets passed debug/release, Windows code/tests host-
typechecked, and the keys PTY gate passed including inline/worker Ctrl-C,
terminal restoration, unchanged interrupted exports and exit 130. Formatter,
whitespace, AGENTS and plan checks passed before commit. Logs: /tmp/progress-*.
Full reference audio/script parity was not rerun; successful-run arithmetic and
PCM generation were not changed. Device calls and filesystem latency are not
bounded by the frame guard. This does not make arbitrary public Options mutation
safe, nor does a refusing sink imply failure to reach rendered duration.

## Follow-up: synthesizer clock narrowing (2026-11-23)

Simulator preflight validated a finite positive f64 clock and reciprocal, but
initialize_synthesizer/set_input_sample_rate narrow that clock to f32. A frequency
of 1 / 10^50 passed preflight and became zero. A bounded real-engine probe using
Kohler CH750 with that frequency and --seconds 0.001 timed out after three seconds
with no output. The publication regression independently reproduced acceptance;
this is not merely an inferred cast concern.

Preflight now also requires the narrowed input clock to remain finite and
positive, rejecting f32 underflow/overflow before transfer. Unit tests check the
narrowing extremes and retain representable f32 range acceptance; those acceptance
tests concern representation only, not feasibility of running extreme clocks.
Publication tests reject both large/small finite expressions repeatedly without
consuming inspection/build availability. The original timeout probe now exits 1
promptly with a frequency/input-clock diagnostic. Full workspace all-targets
passed debug/release and Windows code/tests host-typechecked. Formatter,
whitespace, AGENTS and plan checks passed before commit. Logs:
/tmp/clock-{underflow,narrow}-*. Full reference parity was not repeated.

### Open: representable low rates can still hang

A separate three-second probe at 0.5 Hz also timed out with no output, despite a
finite positive f32 clock. Reproduce by copying assets/engines/kohler/kohler_ch750.mr,
adding simulation_frequency: 0.5 to its engine declaration, appending
set_engine(kohler_ch750()), then running the CLI with --search es --search assets
--seconds 0.001 --quiet under timeout. /tmp/clock-low-rate-runtime.log records exit
124 (zero output bytes). No repeated unbounded probe was run.

Source inspection points to Synthesizer::write_input: it wraps the interpolation
counter inside while s <= distance, so a distance spanning the ring can prevent
loop progress. This needs a separate algorithm/reference review; the narrowing
check does NOT fix it. Dynamic simulation_speed can also lower the live sample
rate after script preflight. Extremely high representable rates/per-frame step
counts are likewise not made practical or generally safe by this check. The
runner's frame-count guard cannot interrupt a blocked frame. Direct core users
and public live mutation remain outside the script-preflight guarantee.

## Low-rate resampling hang follow-up (2026-11-23)

The preceding open 0.5 Hz finding is resolved for the guarded resampling path by
rejecting unsupported spans, not by claiming general low-frequency synthesis
support. C++ src/synthesizer.cpp:168 has the same wrapping interpolation counter;
this is an inherited algorithm boundary rather than a port transcription error.

Synthesizer::write_input now returns a boolean. Before changing input state it
requires audio_rate/input_rate to be finite, positive and strictly smaller than
the input ring. A full-ring interval aliases its endpoints; a larger interval
can repeatedly wrap the counter before reaching distance. Unsupported intervals
return false. Direct synthesizer callers must check this return value; no new
resampling algorithm or silent approximation is introduced.

Simulator records rejection in a sticky audio-input failure flag for both inline
input and deferred worker-mode input. The shared runner stops with
StopReason::UnsupportedInputRate, drains/closes audio normally and rejects exports
through ensure_complete. Reusing the simulator after changing its rate does not
clear the failure, including a zero-duration library call. Reconstruct it for a
new valid run. The native window loop also reports the error after collecting
input rather than hanging. Already-written screenshots are not rolled back.

Tests cover invalid clocks, exact-ring and larger spans, no input-state mutation
on rejection, and valid synthesizer writes after installing a supported rate.
Real simulator tests cover both audio modes, an initial low frequency and a live
speed reduction, sink closure, sticky failure and reuse. A real Kohler executable
regression verifies an existing WAV remains unchanged in inline/worker modes.
The original three-second 0.5 Hz probe now exits 1 promptly with an unsupported-
resampling-span diagnostic (/tmp/resample-real-after.log).

Validation: full workspace all-targets debug/release passed. Release initially
timed out during competing builds and passed on retry after those builds ended.
Final CLI/shell suites passed both profiles after the zero-duration sticky-status
case was strengthened. Windows code/tests host-typechecked. Full audio parity:
135 runs, 5,299,421 samples, all 44 unchanged baselines, every reference trace row
matched. DSP parity: 21,375 bit-identical outputs. Core parity: 89,640 identical
checkpoints (2,000 steps). No stdlib transcendental math calls were introduced.
Formatter, whitespace, AGENTS and plan checks passed before commit. Logs:
/tmp/resample-*. No reference baselines or algorithm recordings were changed.

Limits: rejecting a span does not validate arbitrary public-state mutation,
per-frame physics work counts, buffer/data shape, or every extreme finite clock.
The guard bounds this interpolation-loop hazard, not blocking OS/device calls.
Actual Windows execution was not available. This follow-up is committed locally;
the earlier PR description reflects the pushed state until the follow-up is pushed.

## Follow-up: frame work-count overflow (2026-11-23)

A finite 1e30 Hz clock passes f32 clock representation checks but its frame step
count saturates when cast to usize. A bounded real-simulator setup regression
reproduced a debug overflow in pacing's rounded_steps + 1, without executing any
physics loop. In release that unchecked arithmetic could wrap instead. This is a
separate high-clock failure from the resampling-span hang.

Simulator::start_frame now returns a success boolean. It rejects invalid frame
times, invalid speed/timestep representations, nonrepresentable rounded counts,
and nonrepresentable latency-adjusted counts before installing the input clock.
Failure leaves zero scheduled steps; direct core callers must check the return.
Zero dt remains accepted with the existing latency-controller behavior.
checked_steps_for_frame preserves the reference arithmetic in range and exposes
failure before checked addition or saturating float casts. The existing unchecked
pacing wrapper remains for callers requiring a value and explicitly panics on
unsupported counts; production frame setup uses the checked form.

The shared runner distinguishes InvalidFrameSetup, drains/closes audio and returns
an error before exports. The native window path also checks frame setup. Tests
cover overflowing setup, invalid frame times, recovery to a valid frame, latency
branches, synchronous/asynchronous runner closure, zero executed physics steps,
and a real CLI script preserving an existing WAV. These are representation bounds,
not practical CPU-time limits: extremely large representable counts can still be
impractical. The explicit Simulator::step count API and arbitrary mutable state
are not made generally safe by this change. Low-rate unsupported-span failures
continue to use their separate status.

Validation: full workspace all-targets debug/release PASS; full audio parity
135 runs / 5,299,421 samples / all 44 unchanged baselines, every trace row matched;
core parity 89,640 checkpoints and DSP parity 21,375 outputs bit-identical.
Windows code/tests host-typechecked in release; no real Windows execution.
Formatter, whitespace, AGENTS and plan checks passed before commit. Logs:
/tmp/frame-count-*. No baseline refresh, new performance claim, push or CI trigger.

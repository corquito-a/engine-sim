# Window/GDI lifecycle inspection

2026-11-23; Linux sandbox, pinned Rust 1.100.0. No actual window or GDI device
was opened. Win32 unit tests now replace only the extern boundary, so ownership,
setup, presentation and message-loop code run on a device-free host.

## Findings and fixes

1. **Partial-open resource leaks.** Class registration was never released and its
   class-name allocation was leaked deliberately. Failures after window creation
   could leave the HWND alive; SelectObject failure was not checked. A fake
   failure at AdjustWindowRectEx reproduced a registered class left behind, and
   normal Drop also left the class registered, blocking the next open.
   Ownership now begins immediately after successful registration. Every later
   acquisition is recorded before the next fallible step. Drop restores bitmap
   selection where possible, destroys the memory DC before deleting the bitmap,
   destroys any owned live HWND and unregisters its class. No leaked class-name
   allocation is needed. Null/HGDI_ERROR SelectObject results are rejected.
2. **Unsafe cross-thread ownership claim.** Window had an unsafe Send impl even
   though HWND creation, message pumping and destruction are thread-affine. The
   impl is removed. Compile-time unit assertions enforce !Send and !Sync without
   dependencies; this is a source/safety finding, not a reproduced driver crash.
3. **Stale quit messages and repeated closure.** DestroyWindow's callback posted
   a thread-wide WM_QUIT, including during failed setup or ordinary Drop. Class
   cleanup alone would therefore still leave the next message pump poisoned.
   This private window procedure no longer posts WM_QUIT on WM_DESTROY; pump
   observes destruction with IsWindow and clears ownership of a destroyed HWND.
   Repeated pump after close returns false. An externally supplied WM_QUIT is
   still honored without losing the live handle needed by Drop.
4. **Unowned presentation DC.** A failed GetDC was followed by BitBlt and
   ReleaseDC with handle zero. The fake's ownership accounting caught that
   release. Presentation now skips those calls when acquisition fails. This is
   invalid-call prevention, not a claim that the old Windows API would panic.
5. **Unchecked public setup inputs.** Window::open now rejects zero/nonrepresentable
   dimensions and NUL titles before platform calls. Pixel-storage calculations
   are checked, adjusted frame dimensions use checked subtraction, and centering
   uses wide arithmetic. The normal command-line dimensions remain unchanged.

## Coverage

Seven new lifecycle tests plus the two existing x64 ABI/constants tests now run
under the fake Win32 boundary. Tests cover ten setup failure positions including
adjusted-dimension overflow and a bitmap with null bits; ordered resource release;
normal Drop, message close and repeated reopen; external quit; invalid input;
failed presentation DC acquisition; exact RGBA-to-BGRA copying and screen-DC
release; and non-Send/non-Sync enforcement. Fake resources are thread-local,
with synchronous callbacks and an in-memory bitmap, not a substitute display.
The Windows host-typecheck gate recognizes the test-enabled module declaration.

## Validation

- Three debug and three release shell test rounds passed: 59 library tests,
  six binary, eight integration and one doctest per round (74 total).
- Full workspace --locked --offline --all-targets passed in both profiles.
- Windows-only sources and tests typechecked in release on this host after
  temporary guard removal with source backup/restoration in a finally block.
- Full script parity passed. Audio parity matched 5,299,421 samples and all 44
  unchanged baseline renders.
- Player parity passed nine CLI/null/paced runs. Keys PTY passed ordinary/error
  restoration and cooperative Ctrl-C in inline and worker modes.

Commands were bounded and logs captured under /tmp/window-*. No dependencies,
baselines, PRs, pushes or GitHub Actions were needed for this review.

## Limits

Real Windows creation, focus/DPI behavior, GDI batching, driver failures and
message delivery still require Windows testing. The fake validates expected
calls and ownership, not the operating system's implementation. Cleanup API
failures remain best effort and can leak OS resources; this pass does not claim
transactional cleanup when DestroyWindow/DeleteDC/UnregisterClassW themselves
fail. A single owned class/window is supported at a time; concurrent windows
and foreign code manipulating its handles are not a new supported contract.
The existing audio driver-call blocking limits are unchanged. Runtime testing
was on a 64-bit host; no new 32-bit Windows compatibility claim is made.

## DIB synchronization and MSG follow-up (2026-11-23)

The SDK contract review found that direct DIB pixel access had no explicit
synchronization with GDI batching. CreateDIBSection's remarks require GdiFlush
before accessing bitmap bits after GDI use. An extended fake queues BitBlt's
source reads until flush; before the fix, a two-frame regression reproduced the
first blit reading the second frame's overwritten pixel values. This models a
permitted deferred execution schedule; no real Windows tearing was observed.

Presentation now flushes the calling thread's batch after BitBlt, before returning
or releasing the screen DC, so the next CPU write cannot overtake that batch.
Drop also flushes before releasing its DC/bitmap. A separate test queues a raw
fake batch without present's usual flush and verifies destructor synchronization
independently. Blit/flush failures still leave DC counts balanced and allow a
later frame. GdiFlush returning zero reports a batch error; the interface remains
best-effort void presentation, not a newly fallible display API.

The FFI review also found MSG's SDK-reserved lPrivate DWORD missing. It is now an
explicit u32 field initialized to zero. On x64 it occupies existing tail padding
(offset 44, total size 48), preserving the tested ABI. A conditional 32-bit layout
check expects offset 28/size 32, but that target was not run; this is declaration
completion, not a claim of Windows x86 validation.

Validation after the changes: three debug and three release shell rounds passed
(62 library + six binary + eight integration + one doctest = 77 per round), along
with workspace all-targets debug/release tests and Windows-source/test host
typechecking. Full script parity, audio parity (5,299,421 samples and 44 unchanged
baselines), player parity and keys PTY passed. After strengthening only the
teardown test, all six shell rounds were rerun and passed again. Local bounded
logs are /tmp/dib-*. No production arithmetic or baseline files changed.

References inspected via the MicrosoftDocs/sdk-api GitHub contents API:
- https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/wingdi/nf-wingdi-createdibsection.md
- https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/wingdi/nf-wingdi-gdiflush.md
- https://github.com/MicrosoftDocs/sdk-api/blob/docs/sdk-api-src/content/winuser/ns-winuser-msg.md

Fake batching is contract coverage, not an emulator of all GDI implicit flushes
or a measured driver schedule. Explicit flushing may affect Windows rendering
performance; no FPS claim was measured here. A blocking GdiFlush is not bounded
by these tests. Actual Windows linking, display output, driver errors and 32-bit
execution remain outside this host-only validation.

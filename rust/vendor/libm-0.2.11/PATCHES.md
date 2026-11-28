# Vendored, with two edits

Upstream: `rust-lang/libm`, tag `libm-v0.2.11`, fetched from
`https://codeload.github.com/rust-lang/libm/tar.gz/refs/tags/libm-v0.2.11`.
Licence: MIT / Apache-2.0 (see `LICENSE.txt`). `ci/` and `crates/` are not
vendored; neither is upstream's git history.

Vendored rather than depended on because crates.io is not reachable from this
project's build environments, and because a maths library that can change under
the engine is not a dependency — it is part of the specification.

Two edits, both mechanical, both required to build inside this workspace:

1. **`Cargo.toml`** — upstream's `[workspace]`, `[workspace.members]` and
   `[profile.release]` sections are removed (a vendored crate cannot also be a
   workspace root), and the `no-panic` dev-dependency is dropped (it is used only
   by the `no_panic` lint attribute, which is removed below, and it is not on
   crates.io's reachable path).

2. **`src/math/*.rs`** — `#[cfg_attr(all(test, assert_no_panic), ...)]` is
   removed. It emits `#[no_panic]` from that crate whenever the build is not
   `opt-level = 0` (see `build.rs`), which turns a dependency of `libm`'s own
   test harness into a hard error when a *workspace member's* tests cause `libm`
   to be compiled with `cfg(test)`.

Nothing in `src/`'s arithmetic is touched. The functions are upstream's, bit for
bit, and `tools/parity/run_maths_parity.sh` is the thing that would notice if a
future edit changed that.

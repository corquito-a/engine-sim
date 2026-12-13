# Vendored, with two edits

Upstream: `rust-lang/compiler-builtins`, tag `libm-v0.2.16`, fetched from
`https://codeload.github.com/rust-lang/compiler-builtins/tar.gz/refs/tags/libm-v0.2.16`
(`libm/` subdirectory).
Licence: MIT (see `LICENSE.txt`).

Vendored rather than depended on because crates.io is not reachable from this
project's build environments, and because a maths library that can change under
the engine is not a dependency — it is part of the specification.

Two edits, neither touching runtime arithmetic:

1. **`Cargo.toml`** — the `[dev-dependencies]` (`no-panic = "0.1.35"`) section is
   removed because `no-panic` is not vendored and crates.io is unreachable
   offline (`#[cfg_attr(assert_no_panic, no_panic::no_panic)]` is only active
   when `ENSURE_NO_PANIC` is set in the build environment).

2. **`src/math/support/big/tests.rs`** — backports upstream fix `abd9905`
   (`libm: fix test for overflow in u256::shr`) for `shr_u256_overflow` under
   `#[cfg(not(debug_assertions))]`, where `impl Shr for u256` masks the shift
   amount modulo `256` in release builds so `cargo test --release --all-targets`
   passes.

Nothing in runtime `src/` is touched. `rust/crates/engine-sim-maths/Cargo.toml`
sets `default-features = false` and `features = ["force-soft-floats"]` so
`libm`'s `arch_enabled` and `intrinsics_enabled` cfgs stay disabled and no
CPU-specific dispatch or intrinsics are compiled. `tools/parity/run_maths_parity.sh`
verifies bit identity across the functions used by the simulator.

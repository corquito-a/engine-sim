# ARM optimized-routines, vendored for the `powf` gate

Copied verbatim from <https://github.com/ARM-software/optimized-routines>,
tag **v26.07** (commit `a0e9dfae9457d52aefde7463380962d89cf5e9e1`):

| file | why |
| --- | --- |
| `powf.c` | the implementation |
| `powf_log2_data.c` | its log table and polynomial |
| `exp2f_data.c` | the shared f32 exp table and polynomial |
| `math_errf.c` | the f32 errno/exception helpers it calls |
| `powf_common.h` | shared inline helpers |
| `math_config.h`, `test_defs.h` | configuration, data structure declarations and the test-macro scaffolding; reused from `../arm-pow/`, which is the same file at the same tag. `run_powf_parity.sh` puts that directory on the include path, and the `TEST_ULP` / `TEST_INTERVAL` macros at the end of `powf.c` compile to nothing outside upstream's test build |

Licence: **MIT OR Apache-2.0 WITH LLVM-exception** (SPDX headers retained in
each file). Compatible with this project; the licence text is in the upstream
repository at `LICENSE`.

**Nothing here is compiled into the product.** The port is
`rust/crates/engine-sim-maths/src/powf.rs`, pure Rust; these files exist so that
`run_powf_parity.sh` has an independent reference to compare against, and so the
next person can see where the algorithm came from without trusting a comment.

`gen_powf_data.py` regenerates `powf_data.rs` from `powf_log2_data.c` and
`exp2f_data.c`, so the 32-entry log table, the 32-entry exp table and both
polynomials are never transcribed by hand. If you update the vendored version,
re-run it and then the gate.

## Why this one and not musl

`f32` `powf` was `libm` (`rust/vendor/libm-0.2.11`, musl's implementation) until
PR #78, and it disagreed with the `powf` the original C++ was compiled against
on 23 of the 256 inputs the shell uses (`crates/engine-sim-app/tests/powf_gap.rs`).
The platform's `powf` is this algorithm: glibc's `powf` descends from ARM
optimized-routines, and on this machine the vendored C and glibc return the same
bits on all 256 inputs. Porting it is what makes the gap zero without keeping a
table of the original's answers.

## The configuration the port assumes

`TOINT_INTRINSICS` is 0 on x86-64 and on AArch64 with plain `-O2`, so
`POWF_SCALE_BITS` is 0, `POWF_SCALE` is 1.0 and every `* POWF_SCALE` in the data
is a multiply by 1. `exp2f_data.c` is templated on `N`; the `N == 32` branch is
the one `EXP2F_TABLE_BITS 5` selects. Both are asserted by
`gen_powf_data.py` (it fails if it cannot find exactly 32 / 3 / 5 values).

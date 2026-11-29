# ARM optimized-routines, vendored for the `pow` gate

Copied verbatim from <https://github.com/ARM-software/optimized-routines>,
tag **v26.07** (commit `a0e9dfae9457d52aefde7463380962d89cf5e9e1`):

| file | why |
| --- | --- |
| `pow.c` | the implementation |
| `pow_log_data.c` | its log table and polynomial |
| `exp_data.c` | the shared exp table and polynomial |
| `math_err.c` | the errno/exception helpers it calls |
| `math_config.h`, `pow_common.h` | configuration and shared inline helpers |
| `test_defs.h` | included by `pow.c`; the test macros compile to nothing here |

Licence: **MIT OR Apache-2.0 WITH LLVM-exception** (SPDX headers retained in
each file). Compatible with this project; the licence text is in the upstream
repository at `LICENSE`.

**Nothing here is compiled into the product.** The port is
`rust/crates/engine-sim-maths/src/pow.rs`, pure Rust; these files exist so that
`run_pow_parity.sh` has an independent reference to compare against, and so the
next person can see where the algorithm came from without trusting a comment.

`gen_pow_data.py` regenerates `pow_data.rs` from `pow_log_data.c` and
`exp_data.c`, so the 128-entry table is never transcribed by hand. If you update
the vendored version, re-run it and then the gate.

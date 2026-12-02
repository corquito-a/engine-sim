//! The f32 `powf` gap, measured.
//!
//! `EngineSimApplication::configure()` converts eleven colours with
//! `ysColor::srgbiToLinear`, which ends in a call to `powf`
//! (`::pow((u + 0.055f) / 1.055f, 2.4f)` in delta-studio's `yds_color.cpp`). The
//! original is a C++ build, so that call is the platform's `powf`: glibc's on
//! Linux, MSVC's on Windows. This workspace does not use the platform's: it
//! routes f32 `powf` through `engine-sim-maths`, which is `libm`, the Rust port
//! of musl's implementation, chosen so the engine is deterministic everywhere.
//!
//! The two do not always agree, and this test pins where.
//!
//! ## Why the shell does not care
//!
//! `rust/crates/engine-sim-app/src/settings.rs` carries a 256-entry table of the
//! *original's* answers, and `srgbiToLinear` can only ever be asked for one of
//! 256 inputs (eight bits per channel, `k / 255.0f`). So the shell is exact by
//! construction and the gap below cannot reach it.
//!
//! ## Why it is still worth pinning
//!
//! It is the only measurement in the repository that says how far this
//! workspace's f32 `powf` is from the compiler the original was built with, and
//! it is deterministic: `libm` is vendored at 0.2.11 and its results do not
//! depend on the host. If the crate is ever upgraded, or if someone replaces the
//! table with the formula, this test is what notices.
//!
//! ## The number
//!
//! **23 of the 256 inputs differ, every one of them by exactly one ulp.** Not a
//! curiosity at one unlucky value: nine percent of the curve, at byte
//! resolution. The first is `k = 17` (`17 / 255`), where the original returns
//! `0x3bb7ad6f` and this workspace's `powf` returns `0x3bb7ad6e`.
//!
//! That is a property of `libm` 0.2.11 against glibc 2.36 over the shell's
//! domain, and it is deterministic. It says nothing about the rest of `powf`'s
//! domain, which nothing measures yet: the maths gate sweeps `powf` over sampled
//! arguments and does not sample these. Widening it (`oracle_maths.sh`,
//! `maths_bits`) is the fix, and this test is the argument for it.

use engine_sim_app::settings::srgbi_to_linear;
use engine_sim_maths::Maths;

/// The original's `inverseGammaSrgb`, written as the C++ writes it, with this
/// workspace's f32 `powf` instead of the platform's.
fn formula(numerator: f32) -> f32 {
    const MIN_SRGB_POWER: f32 = 0.04045;

    if numerator < MIN_SRGB_POWER {
        numerator / 12.92_f32
    } else {
        Maths::powf((numerator + 0.055_f32) / 1.055_f32, 2.4_f32)
    }
}

/// Distance between two `f32` bit patterns in ulps, for positive finite values.
fn ulps(a: u32, b: u32) -> i64 {
    (a as i64 - b as i64).abs()
}

#[test]
fn the_gap_between_libm_and_the_original_is_what_the_table_says() {
    let mut mismatches = 0;
    let mut worst = 0;
    let mut first: Option<(u32, u32, u32)> = None;

    for k in 0..256u32 {
        // The table's answer for this channel, read back through the public
        // conversion: red is the top byte.
        let original = srgbi_to_linear(k << 16, 1.0).r.to_bits();
        let port = formula(k as f32 / 255.0_f32).to_bits();

        if original != port {
            mismatches += 1;
            worst = worst.max(ulps(original, port));

            if first.is_none() {
                first = Some((k, original, port));
            }
        }
    }

    println!("mismatches: {mismatches} of 256, worst {worst} ulp, first {first:08x?}");

    // Pinned so that a `libm` upgrade, or a change that puts the formula back,
    // has to come here and look at the numbers.
    assert_eq!(
        (mismatches, worst),
        (23, 1),
        "the f32 powf gap moved: {mismatches} of 256 inputs differ, worst {worst} ulp, \
         first at k = {first:?}"
    );
}

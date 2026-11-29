//! Regression tests for the ported `pow`.
//!
//! The authoritative check is `rust/tools/parity/run_pow_parity.sh`, which
//! compares this implementation against the C original bit for bit over three
//! quarters of a million arguments. It needs a C compiler and the vendored
//! sources, so it is a separate gate; these tests are the cheap guard that runs
//! in `cargo test` and notices if someone edits the port and moves 20 000
//! results without going near the C.

use engine_sim_maths::pow;

/// FNV-1a over the bits of `pow` across a fixed, engine-shaped argument set.
/// Recorded from a port that the C gate had already passed: if this changes, the
/// arithmetic changed, and the recorded engine fixtures would too.
#[test]
fn pow_has_not_moved() {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    let mut s: u64 = 0x2545_f491_4f6c_dd1d;
    for _ in 0..20_000 {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let x = 1e-6 + ((s >> 11) as f64 / 9_007_199_254_740_992.0) * 2.0e6;
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let y = ((s >> 11) as f64 / 9_007_199_254_740_992.0) * 8.0 - 4.0;
        for byte in pow(x, y).to_bits().to_le_bytes() {
            h ^= u64::from(byte);
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    assert_eq!(h, 0xe9bd_9353_b8d2_b370, "pow results moved");
}

#[test]
fn pow_handles_the_cases_care_about() {
    assert_eq!(pow(2.0, 10.0), 1024.0);
    assert_eq!(pow(9.0, 0.5), 3.0);
    assert_eq!(pow(-2.0, 3.0), -8.0);
    assert_eq!(pow(-2.0, 2.0), 4.0);
    assert_eq!(pow(2.0, 0.0), 1.0);
    assert_eq!(pow(0.0, 0.0), 1.0);
    assert_eq!(pow(f64::INFINITY, 0.0), 1.0);
    assert_eq!(pow(1.0, f64::INFINITY), 1.0);
    assert_eq!(pow(0.5, f64::INFINITY), 0.0);
    assert_eq!(pow(2.0, f64::INFINITY), f64::INFINITY);
    assert!(pow(-2.0, 0.5).is_nan());
    assert_eq!(pow(0.0, -1.0), f64::INFINITY);
    assert_eq!(pow(-0.0, -1.0), f64::NEG_INFINITY);
    // Subnormal bases are normalized internally; check one lands where it should.
    assert_eq!(pow(f64::from_bits(1), 1.0), f64::from_bits(1));
}

/// The port is allowed to differ from the musl implementation it replaced, but
/// only barely: this pins the size of that change.
#[test]
fn pow_stays_within_an_ulp_of_the_musl_original() {
    let mut s: u64 = 0x9e37_79b9_7f4a_7c15;
    let mut worst = 0u32;
    for _ in 0..10_000 {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let x = 1e-6 + ((s >> 11) as f64 / 9_007_199_254_740_992.0) * 2.0e6;
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let y = ((s >> 11) as f64 / 9_007_199_254_740_992.0) * 8.0 - 4.0;
        let a = pow(x, y).to_bits() as i64;
        let b = libm::pow(x, y).to_bits() as i64;
        worst = worst.max((a - b).unsigned_abs() as u32);
    }
    assert!(worst <= 1, "pow moved {worst} ULP away from musl");
}

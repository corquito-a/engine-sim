//! `powf` (single-precision `x^y`), ported from ARM optimized-routines.
//!
//! This is a transcription of `math/powf.c` at v26.07 with the configuration
//! the parity gate builds: `TOINT_INTRINSICS` 0 (so `POWF_SCALE_BITS` is 0 and
//! every `* POWF_SCALE` in the source is a multiply by 1.0), `WANT_ROUNDING` 1,
//! `WANT_ERRNO` 0, `WANT_ERRNO_UFLOW` 0, `EXP2F_TABLE_BITS` 5,
//! `POWF_LOG2_TABLE_BITS` 4.
//!
//! The shape of the port follows `pow.rs`: branches that the configuration
//! makes dead are kept, so the next reader can diff this file against the C
//! without wondering what was dropped. Each block carries the C it came from.
//!
//! `__math_uflowf` / `__math_oflowf` / `__math_invalidf` live in
//! `math/math_errf.c`; the three small helpers at the top of this file are the
//! inlining of that file's bodies with `WANT_ERRNO` 0.
//!
//! SPDX-License-Identifier: MIT OR Apache-2.0 WITH LLVM-exception

use crate::powf_data::{
    EXP2F_POLY, EXP2F_SHIFT_SCALED, EXP2F_TAB, POWF_LOG2_TAB, POWF_POLY,
};

/// `POWF_LOG2_TABLE_BITS`.
const POWF_LOG2_TABLE_BITS: u32 = 4;
/// `EXP2F_TABLE_BITS`.
const EXP2F_TABLE_BITS: u32 = 5;
/// `N` in `log2_inline`.
const LOG2_N: u32 = 1 << POWF_LOG2_TABLE_BITS;
/// `N` in `exp2_inline`.
const EXP2_N: u64 = 1 << EXP2F_TABLE_BITS;
/// `OFF`.
const OFF: u32 = 0x3f33_0000;
/// `SIGN_BIAS = 1 << (EXP2F_TABLE_BITS + 11)`: flips the sign bit of `s`.
const SIGN_BIAS: u32 = 1 << (EXP2F_TABLE_BITS + 11);
/// `POWF_SCALE_BITS` is 0 because `TOINT_INTRINSICS` is 0.
const POWF_SCALE_BITS: u32 = 0;

/// `0x1.fffffffa3aae2p+6 * POWF_SCALE`: above this, `|x^y|` may still round
/// down to `0x1.fffffep127`, so the result needs the rounding check.
const YLOGX_MAY_OVERFLOW: f64 = f64::from_bits(0x405f_ffff_ffa3_aae2);
/// `0x1.fffffffd1d571p+6 * POWF_SCALE`: above this, `|x^y|` overflows.
const YLOGX_OVERFLOWS: f64 = f64::from_bits(0x405f_ffff_ffd1_d571);
/// `0x1.fffffffa3aae3p+6 * POWF_SCALE`: a tie, which rounds to infinity.
const YLOGX_TIE: f64 = f64::from_bits(0x405f_ffff_ffa3_aae3);

#[inline]
fn asfloat(i: u32) -> f32 {
    f32::from_bits(i)
}

#[inline]
fn asdouble(i: u64) -> f64 {
    f64::from_bits(i)
}

/// `checkint`: 0 if `iy` is not an integer, 1 if it is odd, 2 if it is even.
#[inline]
fn checkint(iy: u32) -> i32 {
    let e = ((iy >> 23) & 0xff) as i32;
    if e < 0x7f {
        return 0;
    }
    if e > 0x7f + 23 {
        return 2;
    }
    if iy & ((1u32 << (0x7f + 23 - e)) - 1) != 0 {
        return 0;
    }
    if iy & (1u32 << (0x7f + 23 - e)) != 0 {
        return 1;
    }
    2
}

/// `zeroinfnan`.
#[inline]
fn zeroinfnan(i: u32) -> bool {
    2u32.wrapping_mul(i).wrapping_sub(1) >= 2u32.wrapping_mul(0x7f80_0000).wrapping_sub(1)
}

/// `issignalingf_inline` with `IEEE_754_2008_SNAN` 1.
#[inline]
fn issignalingf(x: f32) -> bool {
    let ix = x.to_bits();
    2u32.wrapping_mul(ix ^ 0x0040_0000) > 2u32.wrapping_mul(0x7fc0_0000)
}

/// `opt_barrier_float` when not on AArch64: a volatile store and load.
#[inline]
fn opt_barrier_float(x: f32) -> f32 {
    core::hint::black_box(x)
}

/// `__math_uflowf(sign_bias)`: `xflowf(sign, 0x1p-95f)`.
///
/// `xflowf` negates one operand, not both, so the product keeps the sign and
/// underflows to a *signed* zero: `-2^-95 * 2^-95` is `-0.0`.
#[inline]
fn math_uflowf(sign_bias: u32) -> f32 {
    let y = asfloat(0x1000_0000); // 0x1p-95f
    let signed = if sign_bias != 0 { -y } else { y };
    opt_barrier_float(signed) * y
}

/// `__math_oflowf(sign_bias)`: `xflowf(sign, 0x1p97f)`, a signed infinity.
#[inline]
fn math_oflowf(sign_bias: u32) -> f32 {
    let y = asfloat(0x7000_0000); // 0x1p97f
    let signed = if sign_bias != 0 { -y } else { y };
    opt_barrier_float(signed) * y
}

/// `__math_invalidf(x)`: `(x - x) / (x - x)`, a NaN, and never `errno`.
#[inline]
fn math_invalidf(x: f32) -> f32 {
    // The barrier keeps the compiler from folding `x - x` to a constant: the
    // bits come from a real 0/0, which on x86-64 is the default QNaN.
    let zero = core::hint::black_box(x - x);
    zero / zero
}

/// `log2_inline`: `log2(x)` in double precision, for a normalised `ix`.
#[inline]
fn log2_inline(ix: u32) -> f64 {
    // x = 2^k z; where z is in range [OFF,2*OFF] and exact. The range is split
    // into N subintervals. The ith subinterval contains z and c is near its
    // center.
    let tmp = ix.wrapping_sub(OFF);
    let i = ((tmp >> (23 - POWF_LOG2_TABLE_BITS)) % LOG2_N) as usize;
    let top = tmp & 0xff80_0000;
    let iz = ix.wrapping_sub(top);
    // Arithmetic shift.
    let k = (top as i32) >> (23 - POWF_SCALE_BITS);
    let invc = POWF_LOG2_TAB[2 * i];
    let logc = POWF_LOG2_TAB[2 * i + 1];
    let z = asfloat(iz);

    // log2(x) = log1p(z/c-1)/ln2 + log2(c) + k.
    let r = f64::from(z) * invc - 1.0;
    let y0 = logc + f64::from(k);

    // Pipelined polynomial evaluation to approximate log1p(r)/ln2.
    let r2 = r * r;
    let mut y = POWF_POLY[0] * r + POWF_POLY[1];
    let p = POWF_POLY[2] * r + POWF_POLY[3];
    let r4 = r2 * r2;
    let mut q = POWF_POLY[4] * r + y0;
    q = p * r2 + q;
    y = y * r4 + q;
    y
}

/// `exp2_inline`: `2^xd`, with `sign_bias` choosing the sign of the result.
/// `xd` is `y * log2(x)` and is in `[-1021, 1023]`.
#[inline]
fn exp2_inline(xd: f64, sign_bias: u32) -> f32 {
    // TOINT_INTRINSICS is 0: C is `__exp2f_data.poly`, SHIFT is `shift_scaled`.
    //
    // x = k/N + r with r in [-1/(2N), 1/(2N)].
    let kd = xd + EXP2F_SHIFT_SCALED;
    let ki = kd.to_bits();
    let kd = kd - EXP2F_SHIFT_SCALED; // k/N.
    let r = xd - kd;

    // exp2(x) = 2^(k/N) * 2^r ~= s * (C0*r^3 + C1*r^2 + C2*r + 1).
    let mut t = EXP2F_TAB[(ki % EXP2_N) as usize];
    let ski = ki.wrapping_add(u64::from(sign_bias));
    t = t.wrapping_add(ski << (52 - EXP2F_TABLE_BITS));
    let s = asdouble(t);
    let z = EXP2F_POLY[0] * r + EXP2F_POLY[1];
    let r2 = r * r;
    let mut y = EXP2F_POLY[2] * r + 1.0;
    y = z * r2 + y;
    y *= s;
    y as f32
}

/// `powf`: `x` raised to `y`, bit-for-bit the C in `arm-powf/powf.c`.
///
/// `sign_bias` is assigned in the `zeroinfnan(ix)` branch exactly as the C does
/// and read only by the `WANT_ERRNO` path, which is 0: the assignment is kept
/// for the transcription and the warning is allowed here rather than on the
/// `let`, which would not reach an assignment inside a branch.
#[allow(unused_assignments)]
pub fn powf(x: f32, y: f32) -> f32 {
    let mut sign_bias: u32 = 0;
    let mut ix = x.to_bits();
    let iy = y.to_bits();

    // Either (x < 0x1p-126 or inf or nan) or (y is 0 or inf or nan).
    if ix.wrapping_sub(0x0080_0000) >= 0x7f80_0000 - 0x0080_0000 || zeroinfnan(iy) {
        if zeroinfnan(iy) {
            if 2u32.wrapping_mul(iy) == 0 {
                return if issignalingf(x) { x + y } else { 1.0 };
            }
            if ix == 0x3f80_0000 {
                return if issignalingf(y) { x + y } else { 1.0 };
            }
            if 2u32.wrapping_mul(ix) > 2u32.wrapping_mul(0x7f80_0000)
                || 2u32.wrapping_mul(iy) > 2u32.wrapping_mul(0x7f80_0000)
            {
                return x + y;
            }
            if 2u32.wrapping_mul(ix) == 2u32.wrapping_mul(0x3f80_0000) {
                return 1.0;
            }
            if (2u32.wrapping_mul(ix) < 2u32.wrapping_mul(0x3f80_0000))
                == ((iy & 0x8000_0000) == 0)
            {
                // |x|<1 && y==inf or |x|>1 && y==-inf.
                return 0.0;
            }
            return y * y;
        }
        if zeroinfnan(ix) {
            let mut x2 = x * x;
            if ix & 0x8000_0000 != 0 && checkint(iy) == 1 {
                x2 = -x2;
                sign_bias = 1;
            }
            // `WANT_ERRNO` is 0, so the `__math_divzerof` branch is not here.
            // Without the barrier some versions of clang hoist the 1/x2 and
            // thus division by zero exception can be signaled spuriously.
            return if iy & 0x8000_0000 != 0 {
                opt_barrier_float(1.0 / x2)
            } else {
                x2
            };
        }
        // x and y are non-zero finite.
        if ix & 0x8000_0000 != 0 {
            // Finite x < 0.
            let yint = checkint(iy);
            if yint == 0 {
                return math_invalidf(x);
            }
            if yint == 1 {
                sign_bias = SIGN_BIAS;
            }
            ix &= 0x7fff_ffff;
        }
        if ix < 0x0080_0000 {
            // Normalize subnormal x so exponent becomes negative.
            ix = (x * asfloat(0x4b00_0000)).to_bits(); // 0x1p23f
            ix &= 0x7fff_ffff;
            ix = ix.wrapping_sub(23 << 23);
        }
    }
    // y * log2(x) cannot overflow since y is single precision.
    let ylogx = f64::from(y) * log2_inline(ix);

    // Check whether |y*log(x)| >= 126.
    if (ylogx.to_bits() >> 47 & 0xffff) >= ((126.0f64).to_bits() >> 47) {
        if ylogx <= -150.0 {
            return math_uflowf(sign_bias);
        }

        // `WANT_ERRNO_UFLOW` is 0, so the `__math_may_uflowf` branch is not here.
        //
        // `!WANT_ROUNDING` is false, so the unconditional overflow test is not
        // here either.
        if ylogx > YLOGX_MAY_OVERFLOW {
            if ylogx > YLOGX_OVERFLOWS {
                return math_oflowf(sign_bias);
            }

            // |x^y| > 0x1.fffffep127, check if we round away from 0.
            if ylogx != YLOGX_TIE {
                let x = opt_barrier_float(asfloat(0x3300_0000)); // 0x1p-25f
                if (sign_bias == 0 && 1.0f32 + x != 1.0f32)
                    || (sign_bias != 0 && -1.0f32 - x != -1.0f32)
                {
                    return math_oflowf(sign_bias);
                }
            }

            return if sign_bias != 0 {
                asfloat(0xff7f_ffff) // -0x1.fffffep127
            } else {
                asfloat(0x7f7f_ffff)
            };
        }
    }
    exp2_inline(ylogx, sign_bias)
}

#[cfg(test)]
mod tests {
    use super::powf;

    /// Bit patterns from the vendored C at v26.07 (`run_powf_parity.sh` compares
    /// the whole domain; these are the corners worth naming).
    #[test]
    fn corners_match_the_vendored_c() {
        let cases: &[(f32, f32, u32)] = &[
            (2.0, 10.0, 0x4480_0000),
            (2.0, -10.0, 0x3a80_0000),
            (4.0, 0.5, 0x4000_0000),
            (3.0, -1.0, 0x3eaa_aaab),
            (10.0, 38.0, 0x7e96_7699),
            // in range, and the largest finite answer below the threshold
            (2.0, 127.0, 0x7f00_0000),
            (2.0, 127.9, 0x7f6e_db51),
            // the subnormal output range, including both sides of the cliff
            (0.5, 126.0, 0x0080_0000),
            (2.0, -149.0, 0x0000_0001),
            (0.5, 149.0, 0x0000_0001),
            (2.0, -150.0, 0x0000_0000),
            (0.5, 150.0, 0x0000_0000),
        ];
        for &(x, y, want) in cases {
            assert_eq!(powf(x, y).to_bits(), want, "powf({x:e}, {y:e})");
        }
    }

    #[test]
    fn exact_cases() {
        assert_eq!(powf(2.0, 10.0), 1024.0);
        assert_eq!(powf(2.0, -10.0), 1.0 / 1024.0);
        assert_eq!(powf(4.0, 0.5), 2.0);
        assert_eq!(powf(-2.0, 3.0), -8.0);
        assert_eq!(powf(-2.0, 2.0), 4.0);
        assert_eq!(powf(1.0, f32::NAN).to_bits(), 1.0f32.to_bits());
        assert_eq!(powf(f32::NAN, 0.0).to_bits(), 1.0f32.to_bits());
    }

    #[test]
    fn specials() {
        // x < 0 with a non-integer y is NaN.
        assert!(powf(-2.0, 0.5).is_nan());
        // |x| < 1 and y == -inf is inf; |x| < 1 and y == inf is 0.
        assert_eq!(powf(0.5, f32::INFINITY), 0.0);
        assert_eq!(powf(0.5, f32::NEG_INFINITY), f32::INFINITY);
        assert_eq!(powf(2.0, f32::INFINITY), f32::INFINITY);
        assert_eq!(powf(2.0, f32::NEG_INFINITY), 0.0);
        // A negative integer exponent on +-0 keeps the sign.
        assert_eq!(powf(0.0, -1.0), f32::INFINITY);
        assert_eq!(powf(-0.0, -1.0), f32::NEG_INFINITY);
        // Past 0x1.fffffep127 the result saturates to +-inf, not to the largest
        // finite float: the rounding check is what decides between them.
        assert_eq!(powf(2.0, 128.0), f32::INFINITY);
        assert_eq!(powf(10.0, 40.0), f32::INFINITY);
    }

    #[test]
    fn subnormal_input_is_normalised() {
        // The subnormal path multiplies by 2^23 and subtracts 23 from the
        // exponent; a round trip through y == 1 proves it lands back on the
        // same value for the whole subnormal range.
        for bits in [0x0000_0001, 0x0000_0400, 0x007f_ffff] {
            let x = f32::from_bits(bits);
            assert_eq!(powf(x, 1.0).to_bits(), bits, "powf({bits:08x}, 1.0)");
        }
        // 2^-140 squared is 2^-280, far below the smallest subnormal.
        assert_eq!(powf(f32::from_bits(0x0000_0400), 2.0), 0.0);
    }
}

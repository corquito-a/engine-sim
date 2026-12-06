//! `pow` for `f64`, ported from ARM software/optimized-routines.
//!
//! (Some helpers here are unreachable with the C configured as we build it --
//! `WANT_ERRNO` is 0 -- and are kept because deleting them would make the next
//! comparison against upstream a manual diff.)
//!
//! Source: <https://github.com/ARM-software/optimized-routines>, tag `v26.07`,
//! `math/pow.c`, `math/pow_log_data.c`, `math/exp_data.c`, `math/math_err.c`.
//! SPDX-License-Identifier: MIT OR Apache-2.0 WITH LLVM-exception.
//!
//! Why this exists: the port's contract is bit-identical arithmetic on every
//! platform, so `pow` has to be ours rather than the platform libm's. The musl
//! implementation the port used first is exact to ~0.5 ULP but costs 58 ns a
//! call against glibc's 13 ns, and `pow` is roughly half of the engine's maths
//! time, so that difference is 10-15 % of a whole render. This is the
//! implementation glibc itself adopted: 0.54 ULP worst case (0.511 for the exp
//! part without FMA), and 15-17 ns a call without needing FMA.
//!
//! The port is literal, including the dead branches, so that
//! `rust/tools/parity/run_pow_parity.sh` can compare it against the C original
//! bit for bit. Do not "clean up" the operation order: every expression here is
//! evaluated in the order the C evaluates it, and `-ffp-contract=off` on the C
//! side means neither side fuses.

#![allow(clippy::excessive_precision, clippy::many_single_char_names)]

use crate::pow_data as d;

const EXP_TABLE_BITS: u32 = 7;
const POW_LOG_TABLE_BITS: u32 = 7;
const LOG_N: u64 = 1 << POW_LOG_TABLE_BITS;
const EXP_N: u64 = 1 << EXP_TABLE_BITS;
const OFF: u64 = 0x3fe6_9555_0000_0000;
const SIGN_BIAS: u32 = 0x800 << EXP_TABLE_BITS;

// The C writes these as hex-float literals (0x1p-54 and friends); Rust has no
// such syntax, so they are bit patterns. Checked by the parity gate.
const P54: f64 = f64::from_bits(0x3C9_0000_0000_0000); // 2^-54
const P60: f64 = f64::from_bits(0x3C3_0000_0000_0000); // 2^-60
const P52: u64 = 0x4330_0000_0000_0000; // 2^52
const P767: u64 = 0x1000_0000_0000_0000; // 2^-767
const P769: u64 = 0x7000_0000_0000_0000; // 2^769
const P1009: u64 = 0x7F00_0000_0000_0000; // 2^1009
const P_MIN_1022: u64 = 0x0010_0000_0000_0000; // 2^-1022

#[inline]
fn top12(x: f64) -> u32 {
    (x.to_bits() >> 52) as u32
}

#[inline]
fn asdouble(i: u64) -> f64 {
    f64::from_bits(i)
}

/// Returns 0 if not an integer, 1 if an odd integer, 2 if an even integer.
#[inline]
fn checkint(iy: u64) -> i32 {
    let e = ((iy >> 52) & 0x7ff) as i32;
    if e < 0x3ff {
        return 0;
    }
    if e > 0x3ff + 52 {
        return 2;
    }
    if iy & ((1u64 << (0x3ff + 52 - e)) - 1) != 0 {
        return 0;
    }
    if iy & (1u64 << (0x3ff + 52 - e)) != 0 {
        return 1;
    }
    2
}

/// True if the bits are 0, infinity or a NaN.
#[inline]
fn zeroinfnan(i: u64) -> bool {
    2u64.wrapping_mul(i).wrapping_sub(1)
        >= 2u64.wrapping_mul(f64::INFINITY.to_bits()).wrapping_sub(1)
}

#[inline]
fn issignaling_inline(x: f64) -> bool {
    let ix = x.to_bits();
    2u64.wrapping_mul(ix ^ 0x0008_0000_0000_0000) > 2u64.wrapping_mul(0x7ff8_0000_0000_0000)
}

/// `opt_barrier_double` when not on AArch64: a volatile store and load.
///
/// The C uses it in two places in `pow` to stop the compiler speculating a
/// division and raising `FE_DIVBYZERO` the branch never took, and to stop it
/// folding `x * 2^52` for a subnormal argument. `powf`'s port kept the float
/// version; this is the double one it needs.
#[inline]
fn opt_barrier_double(x: f64) -> f64 {
    core::hint::black_box(x)
}

/// Underflow: the C returns `(sign ? -2^-767 : 2^-767) * 2^-767`, i.e. a signed
/// zero under round-to-nearest.
#[inline]
fn math_uflow(sign_bias: u32) -> f64 {
    let y = if sign_bias != 0 {
        -asdouble(P767)
    } else {
        asdouble(P767)
    };
    y * asdouble(P767)
}

/// Overflow: `(sign ? -2^769 : 2^769) * 2^769`, i.e. a signed infinity.
#[inline]
fn math_oflow(sign_bias: u32) -> f64 {
    let y = if sign_bias != 0 {
        -asdouble(P769)
    } else {
        asdouble(P769)
    };
    y * asdouble(P769)
}

#[allow(dead_code)]
#[inline]
fn math_divzero(sign_bias: u32) -> f64 {
    let y = if sign_bias != 0 { -1.0 } else { 1.0 };
    y / 0.0
}

#[inline]
fn math_invalid(x: f64) -> f64 {
    // (x - x) / (x - x): the C returns this NaN whether or not x is a NaN,
    // because WANT_ERRNO is 0.
    let _ = x.is_nan();
    (x - x) / (x - x)
}

/// `y + *tail = log(x)`, with `y` rounded and `tail` carrying about 15 extra
/// bits. `ix` is the bit representation of `x` normalized in the subnormal
/// range (using the sign bit for the exponent).
#[inline]
fn log_inline(ix: u64, tail: &mut f64) -> f64 {
    let tmp = ix.wrapping_sub(OFF);
    let i = ((tmp >> (52 - POW_LOG_TABLE_BITS)) % LOG_N) as usize;
    let k = ((tmp as i64) >> 52) as i32;
    let iz = ix.wrapping_sub(tmp & (0xfffu64 << 52));
    let z = asdouble(iz);
    let kd = f64::from(k);

    let invc = d::LOG_TAB[4 * i];
    let logc = d::LOG_TAB[4 * i + 2];
    let logctail = d::LOG_TAB[4 * i + 3];

    // Split z so that rhi, rlo and rhi*rhi are exact, |rlo| <= |r|.
    let zhi = asdouble(iz.wrapping_add(1 << 31) & (!0u64 << 32));
    let zlo = z - zhi;
    let rhi = zhi * invc - 1.0;
    let rlo = zlo * invc;
    let r = rhi + rlo;

    // k*Ln2 + log(c) + r.
    let t1 = kd * d::LN2HI + logc;
    let t2 = t1 + r;
    let lo1 = kd * d::LN2LO + logctail;
    let lo2 = t1 - t2 + r;

    let a = d::LOG_POLY;
    let ar = a[0] * r; // A[0] = -0.5.
    let ar2 = r * ar;
    let ar3 = r * ar2;
    let arhi = a[0] * rhi;
    let arhi2 = rhi * arhi;
    let hi = t2 + arhi2;
    let lo3 = rlo * (ar + arhi);
    let lo4 = t2 - hi + arhi2;
    // p = log1p(r) - r - A[0]*r*r.
    let p = ar3 * (a[1] + r * a[2] + ar2 * (a[3] + r * a[4] + ar2 * (a[5] + r * a[6])));
    let lo = lo1 + lo2 + lo3 + lo4 + p;
    let y = hi + lo;
    *tail = hi - y + lo;
    y
}

/// Handle cases that may overflow or underflow when computing
/// `scale * (1 + tmp)` without intermediate rounding.
#[inline]
fn specialcase(tmp: f64, sbits: u64, ki: u64) -> f64 {
    let mut sbits = sbits;
    if (ki & 0x8000_0000) == 0 {
        // k > 0: the exponent of scale may have overflowed by <= 460.
        sbits = sbits.wrapping_sub(1009u64 << 52);
        let scale = asdouble(sbits);
        let y = scale + scale * tmp;
        // Dead in round-to-nearest, kept because the C has it.
        if y == 32768.0 && (1.0f64 + P60) != 1.0 {
            return f64::MAX;
        }
        return y * asdouble(P1009);
    }
    // k < 0: special care in the subnormal range.
    sbits = sbits.wrapping_add(1022u64 << 52);
    let scale = asdouble(sbits);
    let mut y = scale + scale * tmp;
    if y.abs() < 1.0 {
        // Round y to the right precision before scaling it into the subnormal
        // range, to avoid double rounding.
        let mut one = 1.0f64;
        if y < 0.0 {
            one = -1.0;
        }
        let mut lo = scale - y + scale * tmp;
        let hi = one + y;
        lo = one - hi + y + lo;
        y = (hi + lo) - one;
        if y == 0.0 {
            y = asdouble(sbits & 0x8000_0000_0000_0000);
        }
        std::hint::black_box(asdouble(P_MIN_1022) * asdouble(P_MIN_1022));
    }
    y = asdouble(P_MIN_1022) * y;
    y
}

/// `sign * exp(x + xtail)` where `|xtail| < 2^-8/N` and `|xtail| <= |x|`.
#[inline]
fn exp_inline(x: f64, xtail: f64, sign_bias: u32) -> f64 {
    let mut abstop = top12(x) & 0x7ff;
    if abstop.wrapping_sub(top12(P54)) >= top12(512.0).wrapping_sub(top12(P54)) {
        if abstop.wrapping_sub(top12(P54)) >= 0x8000_0000 {
            // Avoid spurious underflow for tiny x.
            let one = 1.0 + x;
            return if sign_bias != 0 { -one } else { one };
        }
        if abstop >= top12(1024.0) {
            // inf and nan are already handled.
            return if (x.to_bits() >> 63) != 0 {
                math_uflow(sign_bias)
            } else {
                math_oflow(sign_bias)
            };
        }
        // Large x is special cased below.
        abstop = 0;
    }

    // exp(x) = 2^(k/N) * exp(r), with exp(r) in [2^(-1/2N), 2^(1/2N)].
    let z = d::INV_LN2_N * x;
    let mut kd = z + d::SHIFT;
    let ki = kd.to_bits();
    kd -= d::SHIFT;
    let mut r = x + kd * d::NEG_LN2HI_N + kd * d::NEG_LN2LO_N;
    r += xtail;
    // 2^(k/N) ~= scale * (1 + tail).
    let idx = (2 * (ki % EXP_N)) as usize;
    let top = ki.wrapping_add(u64::from(sign_bias)) << (52 - EXP_TABLE_BITS);
    let tail = asdouble(d::EXP_TAB[idx]);
    let sbits = d::EXP_TAB[idx + 1].wrapping_add(top);
    // exp(x) = 2^(k/N) * exp(r) ~= scale + scale * (tail + exp(r) - 1).
    let r2 = r * r;
    let c = d::EXP_POLY;
    let tmp = tail + r + r2 * (c[0] + r * c[1]) + r2 * r2 * (c[2] + r * c[3]);
    if abstop == 0 {
        return specialcase(tmp, sbits, ki);
    }
    let scale = asdouble(sbits);
    scale + scale * tmp
}

/// `x` to the power `y`, 0.54 ULP worst case.
#[allow(unused_assignments)]
pub fn pow(x: f64, y: f64) -> f64 {
    // Assigned in the `zeroinfnan(ix)` branch below exactly as the C does, even
    // though nothing reads it afterwards (the divzero path that would is gated on
    // WANT_ERRNO, which is 0). Kept so the port stays a literal transcription,
    // which is why the module allows the warning for the whole function: an
    // `#[allow]` on the `let` does not reach an assignment inside a branch.
    let mut sign_bias: u32 = 0;
    let mut ix = x.to_bits();
    let mut topx = top12(x);
    let iy = y.to_bits();
    let topy = top12(y);

    let inf_bits = f64::INFINITY.to_bits();
    let one_bits = 1.0f64.to_bits();

    if topx.wrapping_sub(0x001) >= 0x7ff - 0x001
        || (topy & 0x7ff).wrapping_sub(0x3be) >= 0x43e - 0x3be
    {
        // (x < 2^-126 or inf or nan) or (|y| < 2^-65 or |y| >= 2^63 or nan).
        if zeroinfnan(iy) {
            if 2u64.wrapping_mul(iy) == 0 {
                return if issignaling_inline(x) { x + y } else { 1.0 };
            }
            if ix == one_bits {
                return if issignaling_inline(y) { x + y } else { 1.0 };
            }
            if 2u64.wrapping_mul(ix) > 2u64.wrapping_mul(inf_bits)
                || 2u64.wrapping_mul(iy) > 2u64.wrapping_mul(inf_bits)
            {
                return x + y;
            }
            if 2u64.wrapping_mul(ix) == 2u64.wrapping_mul(one_bits) {
                return 1.0;
            }
            if (2u64.wrapping_mul(ix) < 2u64.wrapping_mul(one_bits)) == ((iy >> 63) == 0) {
                return 0.0; // |x|<1 && y==inf or |x|>1 && y==-inf.
            }
            return y * y;
        }
        if zeroinfnan(ix) {
            let mut x2 = x * x;
            if (ix >> 63) != 0 && checkint(iy) == 1 {
                x2 = -x2;
                sign_bias = 1;
            }
            // WANT_ERRNO is 0, so the divzero branch is not taken.
            // Without the barrier some versions of clang hoist the 1/x2 and
            // thus division by zero exception can be signaled spuriously.
            return if (iy >> 63) != 0 {
                opt_barrier_double(1.0 / x2)
            } else {
                x2
            };
        }
        // Here x and y are non-zero finite.
        if (ix >> 63) != 0 {
            // Finite x < 0.
            let yint = checkint(iy);
            if yint == 0 {
                return math_invalid(x);
            }
            if yint == 1 {
                sign_bias = SIGN_BIAS;
            }
            ix &= 0x7fff_ffff_ffff_ffff;
            topx &= 0x7ff;
        }
        if (topy & 0x7ff).wrapping_sub(0x3be) >= 0x43e - 0x3be {
            // sign_bias == 0 here because y is not odd.
            if ix == one_bits {
                return 1.0;
            }
            if (topy & 0x7ff) < 0x3be {
                // |y| < 2^-65, x^y ~= 1 + y*log(x).
                return if ix > one_bits { 1.0 + y } else { 1.0 - y };
            }
            return if (ix > one_bits) == (topy < 0x800) {
                math_oflow(0)
            } else {
                math_uflow(0)
            };
        }
        if topx == 0 {
            // Normalize subnormal x so the exponent becomes negative.
            ix = (opt_barrier_double(x) * asdouble(P52)).to_bits();
            ix &= 0x7fff_ffff_ffff_ffff;
            ix = ix.wrapping_sub(52u64 << 52);
        }
    }

    let mut lo = 0.0;
    let hi = log_inline(ix, &mut lo);
    let yhi = asdouble(iy & (!0u64 << 27));
    let ylo = y - yhi;
    let lhi = asdouble(hi.to_bits() & (!0u64 << 27));
    let llo = hi - lhi + lo;
    let ehi = yhi * lhi;
    let elo = ylo * lhi + y * llo; // |elo| < |ehi| * 2^-25.
    let _ = topx;
    exp_inline(ehi, elo, sign_bias)
}

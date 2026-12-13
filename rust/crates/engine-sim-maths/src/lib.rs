//! The transcendental functions, once.
//!
//! The original is a Windows application calling the C runtime's `sin`, `cos`,
//! `exp`, `pow`, `tan`, `tanh` and `acos`. Those are three different sets of
//! answers: glibc's, the UCRT's, and musl's, and glibc has changed its own over
//! the years. Any of them is fine on its own -- but a recorded engine trace is
//! only reproducible if the same function produces the same bits wherever the
//! engine runs, and 44 508 samples of audio turn a one-ULP difference into a
//! different take of the same engine within a tenth of a second
//! (`docs/toolchain-performance.md` §9).
//!
//! So the port does not call the C runtime for these seven, and neither does the
//! oracle. Both call the functions in this crate, which are the pure-Rust port of
//! musl's implementations, vendored at `rust/vendor/libm-0.2.16` (configured with
//! `default-features = false` and `force-soft-floats`). Nothing in that build
//! dispatches on the instruction set, reads a table that depends on the host, or
//! is derived from the C library of the machine that built it.
//!
//! Bit-identity between port and oracle is not argued, it is structural: the
//! oracle is linked against the `staticlib` built from this crate, so the
//! functions it calls *are* these functions -- see `tools/parity/stage_reference.sh`
//! and the `engine_sim_maths_abi` marker it checks for. One implementation, one
//! set of bits, on Linux and on Windows.
//!
//! Six of the seven are musl's. `powf` is not: the single-precision `powf` in
//! musl and in glibc are not the same function, and the gap showed up as 23 of
//! 256 samples of a rendered colour (`crates/engine-sim-app/tests/powf_gap.rs`).
//! It is now the pure-Rust port of ARM optimized-routines `powf` at v26.07
//! (`tools/parity/arm-powf`, `src/powf.rs`), which is the implementation the
//! host's `libm` was actually running, and the gap is zero.
//!
//! `sqrt` is deliberately not here: the square root is exactly rounded by IEEE
//! 754, every conforming implementation returns the same bits for every input,
//! and the port and the oracle both compile it to the hardware instruction.
//!
//! Replacing a platform library is a decision with a price and it was measured
//! before it was taken: 5 446-18 442 calls per second of audio, about 0.1 % of a
//! render (§8), against a recording that means the same thing on every machine.

// A `staticlib` needs a panic handler and a stack unwinder, and a `no_std`
// library cannot carry either without one of them fighting the port's own. The
// port links the `rlib`, so nothing extra reaches it; only the archive handed to
// the C++ oracle pays for the standard library, and it is built once per gate.
pub use libm::{acos, cos, exp, sin, tan, tanh};

mod pow;
mod pow_data;
mod powf;
mod powf_data;
pub use pow::pow;
pub use powf::powf;

/// The seven functions, as methods, for code that is generic over the width.
///
/// ```
/// use engine_sim_maths::Maths;
/// assert_eq!(Maths::sin(0.0_f64), 0.0);
/// assert_eq!(Maths::powf(2.0_f64, 3.0), 8.0);
/// assert_eq!(Maths::exp(0.0_f32), 1.0);
/// ```
///
/// The trait exists because the inherent methods on `f32` and `f64` would win
/// over a trait in scope, silently keeping the platform library. Every call site
/// in the port therefore names the trait explicitly (`Maths::sin(x)`), which is
/// also what makes `grep` able to prove there are no exceptions.
pub trait Maths: Copy {
    fn sin(self) -> Self;
    fn cos(self) -> Self;
    fn tan(self) -> Self;
    fn tanh(self) -> Self;
    fn acos(self) -> Self;
    fn exp(self) -> Self;
    fn powf(self, exponent: Self) -> Self;
}

impl Maths for f64 {
    fn sin(self) -> Self {
        libm::sin(self)
    }
    fn cos(self) -> Self {
        libm::cos(self)
    }
    fn tan(self) -> Self {
        libm::tan(self)
    }
    fn tanh(self) -> Self {
        libm::tanh(self)
    }
    fn acos(self) -> Self {
        libm::acos(self)
    }
    fn exp(self) -> Self {
        libm::exp(self)
    }
    fn powf(self, exponent: Self) -> Self {
        crate::pow(self, exponent)
    }
}

impl Maths for f32 {
    fn sin(self) -> Self {
        libm::sinf(self)
    }
    fn cos(self) -> Self {
        libm::cosf(self)
    }
    fn tan(self) -> Self {
        libm::tanf(self)
    }
    fn tanh(self) -> Self {
        libm::tanhf(self)
    }
    fn acos(self) -> Self {
        libm::acosf(self)
    }
    fn exp(self) -> Self {
        libm::expf(self)
    }
    fn powf(self, exponent: Self) -> Self {
        crate::powf(self, exponent)
    }
}

/// Bumped when the results of any function above change.
///
/// The parity scripts refuse to compare numbers produced by different values of
/// this constant, because two versions of the same function are two different
/// engines.
pub const ABI: u32 = 2;

/// Exported so a linked oracle can prove which implementation it got.
#[no_mangle]
pub extern "C" fn engine_sim_maths_abi() -> u32 {
    ABI
}

/// The C entry points the reference is linked against.
///
/// These shadow the C runtime's symbols for the oracle only: the archive is
/// linked before the C library, so its definitions win and the original's
/// `std::sin(x)` becomes `libm::sin(x)`, with no change to the original sources.
pub mod c {
    #[no_mangle]
    pub extern "C" fn sin(x: f64) -> f64 {
        libm::sin(x)
    }

    #[no_mangle]
    pub extern "C" fn cos(x: f64) -> f64 {
        libm::cos(x)
    }

    #[no_mangle]
    pub extern "C" fn tan(x: f64) -> f64 {
        libm::tan(x)
    }

    #[no_mangle]
    pub extern "C" fn tanh(x: f64) -> f64 {
        libm::tanh(x)
    }

    #[no_mangle]
    pub extern "C" fn acos(x: f64) -> f64 {
        libm::acos(x)
    }

    #[no_mangle]
    pub extern "C" fn exp(x: f64) -> f64 {
        libm::exp(x)
    }

    #[no_mangle]
    pub extern "C" fn pow(x: f64, y: f64) -> f64 {
        crate::pow(x, y)
    }

    // `std::sin(x); std::cos(x)` on the same argument becomes one call to the C
    // library's fused `sincos` -- GCC does it at -O2 for both widths, and none
    // of `-fno-builtin`, `-fno-builtin-sin` or `-fno-builtin-sincos` stops the
    // float form. Since the original computes crank geometry exactly that way,
    // the fused entry point has to be ours as well, or the oracle would quietly
    // keep glibc for those call sites while the port used musl.
    #[no_mangle]
    pub extern "C" fn sincos(x: f64, s: *mut f64, c: *mut f64) {
        unsafe {
            *s = libm::sin(x);
            *c = libm::cos(x);
        }
    }

    #[no_mangle]
    pub extern "C" fn sincosf(x: f32, s: *mut f32, c: *mut f32) {
        unsafe {
            *s = libm::sinf(x);
            *c = libm::cosf(x);
        }
    }

    // The original computes some of its filters in `float`; the oracle's `sinf`
    // has to be this `sinf` for the same reason its `sin` is.
    #[no_mangle]
    pub extern "C" fn sinf(x: f32) -> f32 {
        libm::sinf(x)
    }

    #[no_mangle]
    pub extern "C" fn cosf(x: f32) -> f32 {
        libm::cosf(x)
    }

    #[no_mangle]
    pub extern "C" fn tanf(x: f32) -> f32 {
        libm::tanf(x)
    }

    #[no_mangle]
    pub extern "C" fn tanhf(x: f32) -> f32 {
        libm::tanhf(x)
    }

    #[no_mangle]
    pub extern "C" fn acosf(x: f32) -> f32 {
        libm::acosf(x)
    }

    #[no_mangle]
    pub extern "C" fn expf(x: f32) -> f32 {
        libm::expf(x)
    }

    #[no_mangle]
    pub extern "C" fn powf(x: f32, y: f32) -> f32 {
        crate::powf(x, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abi_marker_matches_constant() {
        assert_eq!(engine_sim_maths_abi(), ABI);
        assert_eq!(ABI, 2);
    }

    #[test]
    fn maths_trait_f64_and_f32_match_c_shims_bit_for_bit() {
        for &x in &[-1.5_f64, -0.7, -0.1, 0.0, 0.25, 0.75, 1.25, 3.14159] {
            assert_eq!(Maths::sin(x).to_bits(), c::sin(x).to_bits());
            assert_eq!(Maths::cos(x).to_bits(), c::cos(x).to_bits());
            assert_eq!(Maths::tan(x).to_bits(), c::tan(x).to_bits());
            assert_eq!(Maths::tanh(x).to_bits(), c::tanh(x).to_bits());
            assert_eq!(Maths::exp(x).to_bits(), c::exp(x).to_bits());

            let mut s64 = 0.0_f64;
            let mut c64 = 0.0_f64;
            c::sincos(x, &mut s64, &mut c64);
            assert_eq!(s64.to_bits(), c::sin(x).to_bits());
            assert_eq!(c64.to_bits(), c::cos(x).to_bits());

            let xf = x as f32;
            assert_eq!(Maths::sin(xf).to_bits(), c::sinf(xf).to_bits());
            assert_eq!(Maths::cos(xf).to_bits(), c::cosf(xf).to_bits());
            assert_eq!(Maths::tan(xf).to_bits(), c::tanf(xf).to_bits());
            assert_eq!(Maths::tanh(xf).to_bits(), c::tanhf(xf).to_bits());
            assert_eq!(Maths::exp(xf).to_bits(), c::expf(xf).to_bits());

            let mut s32 = 0.0_f32;
            let mut c32 = 0.0_f32;
            c::sincosf(xf, &mut s32, &mut c32);
            assert_eq!(s32.to_bits(), c::sinf(xf).to_bits());
            assert_eq!(c32.to_bits(), c::cosf(xf).to_bits());
        }

        for &x in &[-1.0_f64, -0.5, 0.0, 0.5, 1.0] {
            assert_eq!(Maths::acos(x).to_bits(), c::acos(x).to_bits());
            let xf = x as f32;
            assert_eq!(Maths::acos(xf).to_bits(), c::acosf(xf).to_bits());
        }

        for &(b, e) in &[(0.5_f64, 2.5), (2.0, -3.0), (10.0, 0.25), (1.001, 40.0)] {
            assert_eq!(Maths::powf(b, e).to_bits(), c::pow(b, e).to_bits());
            let bf = b as f32;
            let ef = e as f32;
            assert_eq!(Maths::powf(bf, ef).to_bits(), c::powf(bf, ef).to_bits());
        }
    }

    #[test]
    fn maths_boundary_and_domain_cases() {
        assert_eq!(Maths::acos(1.0_f64), 0.0);
        assert_eq!(Maths::acos(1.0_f32), 0.0);
        assert!(Maths::acos(1.5_f64).is_nan());
        assert!(Maths::acos(-1.5_f32).is_nan());
        assert_eq!(Maths::exp(0.0_f64), 1.0);
        assert_eq!(Maths::exp(0.0_f32), 1.0);
        assert_eq!(Maths::tanh(100.0_f64), 1.0);
        assert_eq!(Maths::tanh(-100.0_f64), -1.0);
        assert_eq!(Maths::tanh(100.0_f32), 1.0);
        assert_eq!(Maths::tanh(-100.0_f32), -1.0);
    }
}

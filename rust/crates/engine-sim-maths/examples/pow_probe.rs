//! How fast could a portable `pow` be, and how accurate does it have to be?
//!
//! Three candidates over the domain the engine uses, same 4 M arguments:
//!
//!   libm      today's `pow` (fdlibm arithmetic, no FMA, portable)
//!   exp2*log2 `exp2(y * log2(x))` -- the obvious shortcut
//!   floor     a 5 ns lowerr bound nobody would ship, to size the gap
use std::hint::black_box;
use std::time::Instant;

fn ulp(a: f64, b: f64) -> u32 {
    if a.to_bits() == b.to_bits() || (a.is_nan() && b.is_nan()) {
        return 0;
    }
    let x = a.to_bits() as i64;
    let y = b.to_bits() as i64;
    (x - y).unsigned_abs() as u32
}

fn main() {
    const N: usize = 4_000_000;

    // The engine's domain: pressures and volumes raised to ratios between -4 and
    // 4. Bases are positive and modest; that is what the gas and fuel equations
    // produce.
    let mut args = Vec::with_capacity(N);
    let mut state = 0x2545_f491_4f6c_dd1du64;
    for _ in 0..N {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let base = 1e-6 + ((state >> 11) as f64 / 9_007_199_254_740_992.0) * 2.0e6;
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let exponent = ((state >> 11) as f64 / 9_007_199_254_740_992.0) * 8.0 - 4.0;
        args.push((base, exponent));
    }

    // `libm` first, and keep its answers as the reference.
    let mut reference = Vec::with_capacity(N);
    let start = Instant::now();
    for &(x, y) in &args {
        reference.push(black_box(engine_sim_maths::pow(black_box(x), black_box(y))));
    }
    let libm_ns = start.elapsed().as_nanos() as f64 / N as f64;

    // `exp2(y * log2 x)`, written against the platform's log2/exp2 so the number
    // is about the algorithm, not about who wrote the polynomial.
    let mut worst = 0u32;
    let mut over_two = 0usize;
    let start = Instant::now();
    for (i, &(x, y)) in args.iter().enumerate() {
        let value = black_box(black_box(y) * black_box(x.log2())).exp2();
        let error = ulp(reference[i], value);
        worst = worst.max(error);
        if error > 2 {
            over_two += 1;
        }
    }
    let shortcut_ns = start.elapsed().as_nanos() as f64 / N as f64;

    // A deliberately wrong `pow` that costs almost nothing: the gap between this
    // and `libm` is what a real implementation could at best recover.
    let start = Instant::now();
    let mut sink = 0.0;
    for &(x, y) in &args {
        let p = black_box(y) * black_box(x.log2());
        let bits = ((p * 4503599627370496.0) as i64 + 1023) << 52;
        sink += f64::from_bits(bits as u64);
    }
    let floor_ns = start.elapsed().as_nanos() as f64 / N as f64;

    println!("libm pow            {:6.1} ns/call", libm_ns);
    println!("exp2(y*log2 x)      {:6.1} ns/call   worst {:3} ULP, {:+.2}% over 2 ULP",
        shortcut_ns, worst, 100.0 * over_two as f64 / N as f64);
    println!("floor (wrong answer){:6.1} ns/call   ({:.3e} sanity)", floor_ns, sink);
    println!("speedup available   {:6.2}x", libm_ns / floor_ns);
}

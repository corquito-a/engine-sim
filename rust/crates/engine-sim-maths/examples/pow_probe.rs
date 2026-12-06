//! How fast is each `pow`, and how far do its answers move?
//!
//! Four rows over the domain the engine uses, same 4 M arguments:
//!
//!   musl      the fdlibm port the project used before (libm::pow)
//!   ours      the ARM optimized-routines port now in engine-sim-maths
//!   exp2*log2 `exp2(y * log2(x))` -- the obvious shortcut, for the record
//!   floor     a deliberately wrong `pow`, to size the gap
//!
//! The second question matters as much as the first: `ours` is allowed to be
//! faster only because it is a different function, and the recorded fixtures
//! have to be re-recorded once, deliberately.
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
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let base = 1e-6 + ((state >> 11) as f64 / 9_007_199_254_740_992.0) * 2.0e6;
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let exponent = ((state >> 11) as f64 / 9_007_199_254_740_992.0) * 8.0 - 4.0;
        args.push((base, exponent));
    }

    // The musl port first, and keep its answers as the reference.
    let mut reference = Vec::with_capacity(N);
    let start = Instant::now();
    for &(x, y) in &args {
        reference.push(black_box(libm::pow(black_box(x), black_box(y))));
    }
    let musl_ns = start.elapsed().as_nanos() as f64 / N as f64;

    // The new one, measured on its own and then compared against musl.
    let mut values = Vec::with_capacity(N);
    let start = Instant::now();
    for &(x, y) in &args {
        values.push(black_box(engine_sim_maths::pow(black_box(x), black_box(y))));
    }
    let ours_ns = start.elapsed().as_nanos() as f64 / N as f64;
    let worst = values
        .iter()
        .zip(&reference)
        .map(|(&a, &b)| ulp(b, a))
        .max()
        .unwrap_or(0);

    // `exp2(y * log2 x)`, written against the platform's log2/exp2 so the number
    // is about the algorithm, not about who wrote the polynomial.
    let start = Instant::now();
    for &(x, y) in &args {
        black_box(black_box(black_box(y) * black_box(x.log2())).exp2());
    }
    let shortcut_ns = start.elapsed().as_nanos() as f64 / N as f64;
    let mut shortcut_worst = 0u32;
    let mut over_two = 0usize;
    for (i, &(x, y)) in args.iter().enumerate() {
        let error = ulp(reference[i], (y * x.log2()).exp2());
        shortcut_worst = shortcut_worst.max(error);
        if error > 2 {
            over_two += 1;
        }
    }

    // A deliberately wrong `pow` that costs almost nothing: the gap between this
    // and musl is what a real implementation could at best recover.
    let start = Instant::now();
    for &(x, y) in &args {
        black_box(black_box(x) * black_box(y));
    }
    let floor_ns = start.elapsed().as_nanos() as f64 / N as f64;

    println!("{:<10} {:>7.1} ns/call", "musl", musl_ns);
    println!(
        "{:<10} {:>7.1} ns/call   ({:.2}x faster, {worst} ULP from musl at worst)",
        "ours",
        ours_ns,
        musl_ns / ours_ns
    );
    println!(
        "{:<10} {:>7.1} ns/call   ({shortcut_worst} ULP worst, {:.0}% of calls over 2 ULP)",
        "exp2*log2",
        shortcut_ns,
        100.0 * over_two as f64 / N as f64
    );
    println!(
        "{:<10} {:>7.1} ns/call   (wrong on purpose: the floor)",
        "multiply", floor_ns
    );
}

//! What the portable functions cost against the platform's, per call.
use std::hint::black_box;
use std::time::Instant;

fn main() {
    const N: usize = 20_000_000;
    let mut x = 1.0f64;
    let start = Instant::now();
    let mut acc = 0.0f64;
    for i in 0..N {
        x = 1.0 + (i & 1023) as f64 * 1e-4;
        acc += black_box(engine_sim_maths::pow(black_box(x), black_box(1.4)));
    }
    let ns = start.elapsed().as_nanos() as f64 / N as f64;
    println!("engine-sim-maths pow: {:.1} ns/call  (acc {:.1})", ns, acc);
}

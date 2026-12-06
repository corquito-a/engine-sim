//! The Rust side of the pow parity gate: same protocol as
//! `rust/tools/parity/arm-pow/ref_pow.c` -- hex uint64 pairs in, result bits out.

use std::io::{self, BufRead, Write};

fn main() {
    let stdin = io::stdin();
    let mut out = io::BufWriter::new(io::stdout());
    for line in stdin.lock().lines() {
        let line = line.unwrap();
        let mut parts = line.split_whitespace();
        let (Some(x), Some(y)) = (parts.next(), parts.next()) else {
            continue;
        };
        let (Ok(x), Ok(y)) = (u64::from_str_radix(x, 16), u64::from_str_radix(y, 16)) else {
            continue;
        };
        let r = engine_sim_maths::pow(f64::from_bits(x), f64::from_bits(y));
        writeln!(out, "{:016x}", r.to_bits()).unwrap();
    }
}

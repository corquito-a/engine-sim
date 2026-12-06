//! A stable fingerprint of `pow` over a fixed argument set, for the unit test.
fn main() {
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
        let b = engine_sim_maths::pow(x, y).to_bits();
        for byte in b.to_le_bytes() {
            h ^= u64::from(byte);
            h = h.wrapping_mul(0x100_0000_01b3);
        }
    }
    println!("{h:016x}");
}

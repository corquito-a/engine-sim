//! Every argument and every bit, from the port's side of the maths gate.
//!
//! `tools/parity/maths_reference.cpp` prints the same lines against the archive
//! built from this crate; `run_maths_parity.sh` diffs them. The generator is a
//! SplitMix64 written out in both files, so the two sides agree on the arguments
//! without agreeing on anything else -- if a single output bit differs, the gate
//! says which function and which argument produced it.

fn main() {
    let mut out = String::with_capacity(1 << 22);
    out.push_str(&format!("abi,{}\n", engine_sim_maths::ABI));

    let mut rng = SplitMix64(0x2545_f491_4f6c_dd1d);

    // Angles: the crank sweeps both ways and the trigonometry sees them raw.
    for _ in 0..200_000 {
        let x = rng.unit() * 20_000.0 - 10_000.0;
        line(&mut out, "sin", x, engine_sim_maths::sin(x));
        line(&mut out, "cos", x, engine_sim_maths::cos(x));
        line(&mut out, "tan", x, engine_sim_maths::tan(x));
    }

    // acos: valve and flow angles, so the domain is exactly [-1, 1].
    for _ in 0..50_000 {
        let x = rng.unit() * 2.0 - 1.0;
        line(&mut out, "acos", x, engine_sim_maths::acos(x));
    }

    // exp: the exhaust and intake gas equations, over the pressures they reach.
    for _ in 0..50_000 {
        let x = rng.unit() * 1_400.0 - 700.0;
        line(&mut out, "exp", x, engine_sim_maths::exp(x));
    }

    // tanh: the wall-friction curves.
    for _ in 0..50_000 {
        let x = rng.unit() * 60.0 - 30.0;
        line(&mut out, "tanh", x, engine_sim_maths::tanh(x));
    }

    // pow: areas and volumes raised to 1.4 and friends, plus the dyno's curves.
    for _ in 0..100_000 {
        let x = rng.unit() * 200_000.0;
        let y = rng.unit() * 8.0 - 4.0;
        line2(&mut out, "pow", x, y, engine_sim_maths::pow(x, y));
    }

    // The original computes some filters in `float`; same arguments, one word.
    let mut rng32 = SplitMix64(0x1234_5678_9abc_def0);

    for _ in 0..100_000 {
        let x = (rng32.unit() * 20_000.0 - 10_000.0) as f32;
        line32(&mut out, "sinf", x, engine_sim_maths::Maths::sin(x));
        line32(&mut out, "cosf", x, engine_sim_maths::Maths::cos(x));
        line32(&mut out, "tanf", x, engine_sim_maths::Maths::tan(x));
    }

    for _ in 0..50_000 {
        let x = (rng32.unit() * 2.0 - 1.0) as f32;
        line32(&mut out, "acosf", x, engine_sim_maths::Maths::acos(x));
    }

    for _ in 0..50_000 {
        let x = (rng32.unit() * 1_400.0 - 700.0) as f32;
        line32(&mut out, "expf", x, engine_sim_maths::Maths::exp(x));
    }

    for _ in 0..50_000 {
        let x = (rng32.unit() * 60.0 - 30.0) as f32;
        line32(&mut out, "tanhf", x, engine_sim_maths::Maths::tanh(x));
    }

    for _ in 0..100_000 {
        let x = (rng32.unit() * 200_000.0) as f32;
        let y = (rng32.unit() * 8.0 - 4.0) as f32;
        line32_2(&mut out, "powf", x, y, engine_sim_maths::Maths::powf(x, y));
    }

    print!("{}", out);
}

struct SplitMix64(u64);

impl SplitMix64 {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// A double in [0, 1) with 53 significant bits.
    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 * (1.0 / 9_007_199_254_740_992.0)
    }
}

fn line(out: &mut String, name: &str, x: f64, y: f64) {
    out.push_str(&format!(
        "{},{:016x},{:016x}\n",
        name,
        x.to_bits(),
        y.to_bits()
    ));
}

fn line32(out: &mut String, name: &str, x: f32, y: f32) {
    out.push_str(&format!(
        "{},{:08x},{:08x}\n",
        name,
        x.to_bits(),
        y.to_bits()
    ));
}

fn line32_2(out: &mut String, name: &str, x: f32, e: f32, y: f32) {
    out.push_str(&format!(
        "{},{:08x},{:08x},{:08x}\n",
        name,
        x.to_bits(),
        e.to_bits(),
        y.to_bits()
    ));
}

fn line2(out: &mut String, name: &str, x: f64, e: f64, y: f64) {
    out.push_str(&format!(
        "{},{:016x},{:016x},{:016x}\n",
        name,
        x.to_bits(),
        e.to_bits(),
        y.to_bits()
    ));
}

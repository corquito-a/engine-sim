//! What the hot functions cost per call, without a probe in them.
//!
//!   cargo run --release -p engine-sim-core --example hot_bench
//!   cargo run --release -p engine-sim-core --example hot_bench -- <tuples.tsv>
//!
//! The second form replays a real argument distribution. The file is one line
//! per call, eight hex-encoded `f64`s in `flow_rate`'s argument order:
//!
//!     k_flow p0 p1 t0 t1 hcr choked_flow_limit choked_flow_rate_cached
//!
//! captured by a throwaway patch that wrote the arguments of every `flow_rate`
//! call to `$PROF_TUPLES`. Without a file the arguments are drawn from a
//! synthetic distribution with the same shape (log-uniform pressure ratio below
//! one, `hcr = 1.4`, temperatures 300-1500 K).
//!
//! This exists because the profile and the counters disagreed by a factor of
//! three about how often `flow_rate` is called and how much it costs, and every
//! ceiling in [`docs/performance-round2-options.md`] depends on the answer. A
//! microbenchmark has no probe in it, so it is the one measurement that cannot
//! be distorted by the instrument.

use engine_sim_core::gas::{FlowParameters, GasSystem};

/// A deterministic generator, so a run is comparable with the next one.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        // xorshift64*
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    fn unit(&mut self) -> f64 {
        (self.next() >> 11) as f64 / (1u64 << 53) as f64
    }
}

type Tuple = [f64; 8];

fn synthetic(count: usize) -> Vec<Tuple> {
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut tuples = Vec::with_capacity(count);
    for _ in 0..count {
        let p_0 = 1.0e4 + rng.unit() * 2.0e5;
        // The ratio is what `flow_rate` branches on, and in a real run it sits
        // just under one most of the time: log-uniform over [0.5, 1.0].
        let p_ratio = (0.5_f64.ln() + rng.unit() * 0.5_f64.ln()).exp();
        let p_1 = p_0 * p_ratio;
        let t_0 = 300.0 + rng.unit() * 1200.0;
        let t_1 = 300.0 + rng.unit() * 1200.0;
        tuples.push([1.0e-3, p_0, p_1, t_0, t_1, 1.4, 0.528, 0.0404]);
    }
    tuples
}

fn from_file(path: &str) -> Vec<Tuple> {
    let text = std::fs::read_to_string(path).expect("tuples file");
    let mut tuples = Vec::new();
    for line in text.lines() {
        let mut tuple = [0.0; 8];
        let mut fields = line.split_whitespace();
        let mut complete = true;
        for value in tuple.iter_mut() {
            match fields.next() {
                Some(hex) => *value = f64::from_bits(u64::from_str_radix(hex, 16).expect("hex")),
                None => {
                    complete = false;
                    break;
                }
            }
        }
        if complete {
            tuples.push(tuple);
        }
    }
    tuples
}

/// Median of `rounds` passes, in nanoseconds per call.
///
/// A macro, not a closure: an `impl FnMut` in the loop stops the callee from
/// being inlined into the loop body, and the first version of this file reported
/// an 18 ns `dissipate_excess_velocity` whose real cost is a handful of
/// multiplies. Straight-line loops cannot make that mistake.
macro_rules! bench {
    ($label:expr, $rounds:expr, $count:expr, |$i:ident| $body:block) => {{
        let mut samples: Vec<f64> = Vec::with_capacity($rounds);
        for _ in 0..$rounds {
            let start = std::time::Instant::now();
            let mut sink = 0.0f64;
            for $i in 0..$count {
                sink += std::hint::black_box($body);
            }
            let elapsed = start.elapsed().as_secs_f64();
            std::hint::black_box(sink);
            samples.push(elapsed * 1e9 / $count as f64);
        }
        samples.sort_by(|a, b| a.partial_cmp(b).expect("finite"));
        println!("{}\t{:.2}", $label, samples[samples.len() / 2]);
    }};
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let (tuples, source) = match arguments.first() {
        Some(path) => (from_file(path), format!("replayed from {}", path)),
        None => (synthetic(400_000), "synthetic distribution".to_string()),
    };
    let count = tuples.len();

    // The branch mix, which is what the cost per call depends on.
    let mut unchoked = 0usize;
    let mut forward = 0usize;
    for tuple in &tuples {
        let (_, p0, p1, _, _, hcr, choked_limit, _) = (
            tuple[0], tuple[1], tuple[2], tuple[3], tuple[4], tuple[5], tuple[6], tuple[7],
        );
        let (p_0, p_t) = if p0 > p1 {
            forward += 1;
            (p0, p1)
        } else {
            (p1, p0)
        };
        let p_ratio = p_t / p_0;
        let choked = p_ratio <= choked_limit;
        if !choked {
            unchoked += 1;
        }
        let _ = hcr;
    }

    println!("# hot_bench: {} tuples, {}", count, source);
    println!(
        "# p0 > p1 in {:.1} %, unchoked branch in {:.1} %",
        100.0 * forward as f64 / count as f64,
        100.0 * unchoked as f64 / count as f64
    );
    println!("# kernel\tns_per_call");

    bench!("flow_rate", 9, count, |i| {
        let t = tuples[i];
        GasSystem::flow_rate(t[0], t[1], t[2], t[3], t[4], t[5], t[6], t[7])
    });

    bench!("powf(p_ratio, 1/hcr)", 9, count, |i| {
        let t = tuples[i];
        let (p_0, p_t) = if t[1] > t[2] {
            (t[1], t[2])
        } else {
            (t[2], t[1])
        };
        (t[7]).min(f64::powf(p_t / p_0, 1.0 / t[5]))
    });

    bench!("div + sqrt", 9, count, |i| {
        let t = tuples[i];
        (t[1] / t[3]).sqrt()
    });

    bench!("3 div + 2 add", 9, count, |i| {
        let t = tuples[i];
        t[1] / t[2] + t[3] / t[4] + t[5] / t[7]
    });

    bench!("loop overhead (read)", 9, count, |i| { tuples[i][1] });

    // ---------------------------------------------------------------- state work
    //
    // The cost of one exchange is not `flow_rate` alone: the body reads both
    // systems' pressure, temperature and dynamic pressure, moves momentum, runs
    // two clamps, four bulk kinetic energies and the energy correction. These are
    // the pieces, priced on a system that has been given real momentum.
    let mut a = GasSystem::default();
    a.set_geometry(0.01, 0.02, 0.0, 0.0);
    a.set_volume(5.0e-5);
    a.set_n(4.0e-3);
    a.change_pressure(1.0e5);
    a.change_temperature(800.0);

    let mut b = GasSystem::default();
    b.set_geometry(0.01, 0.02, 0.0, 0.0);
    b.set_volume(2.0e-5);
    b.set_n(1.0e-3);
    b.change_pressure(1.4e5);
    b.change_temperature(600.0);

    let params = FlowParameters {
        dt: 1.0e-5,
        k_flow: 1.0e-3,
        direction_x: 1.0,
        direction_y: 0.0,
        cross_section_area_0: 1.0e-4,
        cross_section_area_1: 1.0e-4,
    };

    // Give both systems momentum, which is where dynamic pressure comes alive.
    for _ in 0..64 {
        GasSystem::flow(&mut a, &mut b, &params);
        GasSystem::flow(&mut b, &mut a, &params);
    }

    println!("# state kernels, on a system holding real momentum");
    bench!("pressure", 9, 400_000, |_i| { a.pressure() });
    bench!("dynamic_pressure", 9, 400_000, |_i| {
        a.dynamic_pressure(1.0, 0.0)
    });
    bench!("temperature", 9, 400_000, |_i| { a.temperature() });
    bench!("bulk_kinetic_energy", 9, 400_000, |_i| {
        a.bulk_kinetic_energy()
    });
    bench!("speed of sound c()", 9, 400_000, |_i| { a.c() });

    // The exchange itself, alternating direction so the momentum keeps moving,
    // and the dissipate that `Chamber::flow` calls after every exchange.
    let mut pair_a = a.clone();
    let mut pair_b = b.clone();
    let mut dissipating = a.clone();
    bench!("GasSystem::flow (per call, both ways)", 9, 200_000, |_i| {
        let value = GasSystem::flow(&mut pair_a, &mut pair_b, &params);
        GasSystem::flow(&mut pair_b, &mut pair_a, &params);
        value
    });

    bench!("dissipate_excess_velocity", 9, 400_000, |_i| {
        dissipating.dissipate_excess_velocity();
        dissipating.state().e_k
    });
}

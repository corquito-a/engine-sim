//! Port of `test/function_test.cpp` (the upstream GoogleTest suite for
//! `Function`), plus deterministic edge checks and C++ bit-exact assertions.

use engine_sim_core::function::{default_gaussian_filter, Function, GaussianFilter};

fn near(actual: f64, expected: f64, tolerance: f64, what: &str) {
    let delta = (actual - expected).abs();
    assert!(
        delta <= tolerance,
        "{what}: actual = {actual:.17e}, expected = {expected:.17e}, delta = {delta:.3e} > {tolerance:.3e}"
    );
}

// FunctionTests.FunctionSanityCheck
#[test]
fn function_sanity_check() {
    let f = Function::new(16, 1.0);
    assert_eq!(f.len(), 0);
}

// FunctionTests.FunctionTriangleFilterTest
#[test]
fn function_triangle_filter_test() {
    let mut f = Function::new(0, 1.0);
    for i in 0..10 {
        f.add_sample(i as f64, (i * 2) as f64);
    }

    near(f.sample_triangle(-1.0), 0.0, 1e-6, "clamped low");
    near(f.sample_triangle(11.0), 18.0, 1e-6, "clamped high");

    for i in 0..10 {
        near(
            f.sample_triangle(i as f64),
            (i * 2) as f64,
            1e-6,
            &format!("sample_triangle({i})"),
        );
    }
}

// FunctionTests.FunctionClosestTest
#[test]
fn function_closest_test() {
    let mut f = Function::new(0, 1.0);
    f.add_sample(0.0, 1.0);
    f.add_sample(2.0, 1.0);
    f.add_sample(3.0, 1.1);
    f.add_sample(1.0, 1.0);
    f.add_sample(5.0, 10.0);
    f.add_sample(4.0, 9.0);

    assert_eq!(f.closest_sample(2.4), 2);
    assert_eq!(f.closest_sample(6.0), 5);
}

// FunctionTests.FunctionRandomAddTest
#[test]
fn function_random_add_test() {
    let mut f = Function::new(0, 1.0);

    // Deterministic LCG mirroring `rand() % 1000` ordering stress.
    let mut state: u64 = 0x5deece66d;
    for i in 0..1000 {
        state = state
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        let x = ((state >> 32) % 1000) as f64;
        f.add_sample(x, i as f64);
    }

    assert_eq!(f.len(), 1000);
    assert!(f.is_ordered());
}

// FunctionTests.FunctionGaussianTest
//
// NOTE: just like `gas_system.rs`'s `is_characterised` tests, upstream's
// loose tolerances (`1.0 +- 0.1` at `2.0`, `9.0 +- 0.3` at `4.0`) predate the
// default `(alpha=1.0, radius=3.0)` filter parameters — verified directly against
// `src/function.cpp` + `src/gaussian_filter.cpp`, C++ actually returns the exact
// bit patterns below (and pinning them actually caught a `/ filter_radius` vs
// `/ self.filter_radius` port divergence in `Function::sample_gaussian`).
#[test]
fn function_gaussian_test() {
    let mut f = Function::new(0, 1.0);
    f.add_sample(0.0, 1.0);
    f.add_sample(2.0, 1.0);
    f.add_sample(3.0, 5.0);
    f.add_sample(1.0, 1.0);
    f.add_sample(5.0, 10.0);
    f.add_sample(4.0, 9.0);

    // Bit-identical to C++ `src/function.cpp` + `engine-sim-maths`.
    assert_eq!(f.sample_triangle(2.5).to_bits(), 0x4008000000000000);
    assert_eq!(f.sample_gaussian(2.0).to_bits(), 0x3ffe993063cfa1df);
    assert_eq!(f.sample_gaussian(2.5).to_bits(), 0x4009f1453d714a08);
    assert_eq!(f.sample_gaussian(4.0).to_bits(), 0x402093615897bf9e);
    assert_eq!(f.sample_gaussian(100.0).to_bits(), 0x4024000000000000);
    assert_eq!(f.sample_gaussian(-100.0).to_bits(), 0x3ff0000000000000);
    near(f.sample_gaussian(100.0), 10.0, 1e-3, "gaussian at +100.0");
    near(f.sample_gaussian(-100.0), 1.0, 1e-3, "gaussian at -100.0");

    let mut prev = f.sample_gaussian(2.0);
    let mut s = 2.001;
    while s <= 3.0 {
        let v = f.sample_gaussian(s);
        assert!(v.is_finite(), "non-finite sample_gaussian at {s}");
        assert!(
            v >= prev - 1e-12,
            "expected monotonic rise across [2.0, 3.0] at {s}: {v} < {prev}"
        );
        prev = v;
        s += 0.001;
    }
}

#[test]
fn function_edge_cases_and_gaussian_filter_bounds() {
    let empty = Function::default();
    assert_eq!(empty.closest_sample(0.0), -1);
    assert_eq!(empty.closest_sample(f64::NAN), 0);
    assert_eq!(empty.domain(), (0.0, 0.0));
    assert_eq!(empty.sample_triangle(0.0), 0.0);
    assert_eq!(empty.sample_gaussian(0.0), 0.0);

    let custom = GaussianFilter::new(1.5, 2.0, 128);
    assert!(custom.evaluate(0.0) > custom.evaluate(1.0));
    assert_eq!(default_gaussian_filter().evaluate(3.0), 0.0);
}

#[test]
fn first_nan_coordinate_does_not_index_an_empty_curve() {
    let mut curve = Function::new(0, 1.0);
    curve.add_sample(f64::NAN, 2.0);
    assert_eq!(curve.len(), 1);
    assert!(curve.domain().0.is_nan());
    assert!(curve.domain().1.is_nan());
    curve.add_sample(1.0, 3.0);
    assert_eq!(curve.len(), 2);
}

#[test]
fn gaussian_filter_out_of_range_and_nan_return_zero() {
    let filter = default_gaussian_filter();
    assert_eq!(filter.evaluate(4.0), 0.0);
    assert_eq!(filter.evaluate(-10.0), 0.0);
    assert_eq!(filter.evaluate(f64::NAN), 0.0);
    assert_eq!(filter.evaluate(f64::INFINITY), 0.0);

    let tiny = GaussianFilter::new(1.0, 0.0, 10);
    assert_eq!(tiny.evaluate(0.0), 0.0);
    assert_eq!(tiny.evaluate(1.0), 0.0);
}

#[test]
fn zero_filter_radius_and_nan_queries_return_finite_values() {
    let mut curve = Function::new(0, 0.0);
    curve.add_sample(0.0, 2.0);
    curve.add_sample(1.0, 5.0);

    assert_eq!(curve.sample_triangle(0.0), 2.0);
    assert_eq!(curve.sample_triangle(0.5), 0.0);
    assert_eq!(curve.sample_triangle(1.0), 5.0);
    assert_eq!(curve.sample_triangle(f64::NAN), 0.0);

    assert_eq!(curve.sample_gaussian(0.0), 2.0);
    assert_eq!(curve.sample_gaussian(0.5), 0.0);
    assert_eq!(curve.sample_gaussian(1.0), 5.0);
    assert_eq!(curve.sample_gaussian(f64::NAN), 0.0);
}

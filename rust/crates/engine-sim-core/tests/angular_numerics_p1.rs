//! P1 independent mathematical, boundary, wrap, phase-mapping, and kinematic-cycle
//! tests for the angular numerics migration (`docs/angular-numerics-validation-plan.md`).
//!
//! Reference values and bit patterns below were computed externally using 70-digit
//! `decimal.Decimal` arithmetic from mathematical pi rather than derived from the
//! implementation under test.

#![allow(clippy::excessive_precision)]

include!("../fixtures/trx520.rs");

use engine_sim_core::drivetrain::Dynamometer;
use engine_sim_core::engine::place_rod;
use engine_sim_core::rolling_road::RollingRoadConfig;
use engine_sim_core::scs::{Constraint, Output, RigidBody, SystemState};
use engine_sim_core::utilities::positive_mod;

// Independent 70-digit Decimal reference values (NOT computed via `constants::pi()`):
// pi      = 3.1415926535897932384626433832795028841971693993751058209749445923078164
// pi / 30 = 0.10471975511965977461542144610931676280...
// pi /180 = 0.01745329251994329576923690768488612713...
const REF_PI_F64: f64 = 3.141592653589793;
const REF_PI_BITS: u64 = 0x4009_21fb_5444_2d18;
const LEGACY_PI_BITS: u64 = 0x4009_21fb_5444_2eea;

const REF_DEG_F64: f64 = 0.017453292519943295;
const REF_DEG_BITS: u64 = 0x3f91_df46_a252_9d39;
const LEGACY_DEG_BITS: u64 = 0x3f91_df46_a252_9e84;

const REF_RPM_EXPR_F64: f64 = 0.10471975511965977;
const REF_RPM_EXPR_BITS: u64 = 0x3fba_cee9_f37b_ebd5;
const REF_RPM_NEAREST_BITS: u64 = 0x3fba_cee9_f37b_ebd6;
const LEGACY_RPM_BITS: u64 = 0x3fba_cee9_f2f8_5a9a;

fn ulp_distance(a: f64, b: f64) -> u64 {
    assert!(a.is_finite() && b.is_finite());
    if a == b {
        return 0;
    }
    let to_ordered = |x: f64| -> i64 {
        let bits = x.to_bits() as i64;
        if bits < 0 {
            i64::MIN - bits
        } else {
            bits
        }
    };
    to_ordered(a).abs_diff(to_ordered(b))
}

fn flat_timing(advance: f64) -> Arc<Function> {
    let mut f = Function::new(3, 25000.0);
    f.add_sample(-10000.0, advance);
    f.add_sample(0.0, advance);
    f.add_sample(10000.0, advance);
    Arc::new(f)
}

fn symmetric_lobe(half_width: f64, max_lift: f64) -> Arc<Function> {
    let mut f = Function::new(3, half_width);
    f.add_sample(-half_width, 0.0);
    f.add_sample(0.0, max_lift);
    f.add_sample(half_width, 0.0);
    Arc::new(f)
}

/// Exact `WIRE.txt` §9 wrap helper: remainder into `[0, period)` with boundary
/// rounding mapped to `+0.0` and `-0.0` canonicalized to `+0.0`.
fn wire_wrap(x: f64, period: f64) -> f64 {
    let mut r = x % period;
    if r < 0.0 {
        r += period;
    }
    if r >= period || r == 0.0 {
        0.0
    } else {
        r
    }
}

#[test]
fn p1_decimal_reference_conversions_and_arithmetic_ordering() {
    // Preserved historical Variant A (Legacy) binary64 constants and documented inaccuracy vs Decimal.
    assert_eq!(constants::LEGACY_PI.to_bits(), LEGACY_PI_BITS);
    assert_eq!((constants::LEGACY_PI / 180.0).to_bits(), LEGACY_DEG_BITS);
    assert_eq!(constants::LEGACY_RPM_COEFF.to_bits(), LEGACY_RPM_BITS);

    let legacy_pi_rel_err = ((constants::LEGACY_PI - REF_PI_F64) / REF_PI_F64).abs();
    let legacy_deg_rel_err = (((constants::LEGACY_PI / 180.0) - REF_DEG_F64) / REF_DEG_F64).abs();
    let legacy_rpm_rel_err =
        ((constants::LEGACY_RPM_COEFF - REF_RPM_EXPR_F64) / REF_RPM_EXPR_F64).abs();
    assert!(legacy_pi_rel_err > 5e-14 && legacy_pi_rel_err < 1e-13);
    assert!(legacy_deg_rel_err > 5e-14 && legacy_deg_rel_err < 1e-13);
    assert!(legacy_rpm_rel_err > 1e-9 && legacy_rpm_rel_err < 2e-9);

    // Adopted Option C (Coherent candidate): nearest PI + derived RPM `(2*PI)/60` + `DEG = PI/180`.
    assert_eq!(constants::PI.to_bits(), REF_PI_BITS);
    assert_eq!(constants::pi().to_bits(), REF_PI_BITS);
    assert_eq!(units::DEG.to_bits(), REF_DEG_BITS);
    assert_eq!(units::deg().to_bits(), REF_DEG_BITS);
    assert_eq!(units::rpm(1.0).to_bits(), REF_RPM_EXPR_BITS);
    assert_eq!(
        ulp_distance(units::rpm(1.0), f64::from_bits(REF_RPM_NEAREST_BITS)),
        1
    );
    assert!(
        ((constants::pi() - REF_PI_F64) / REF_PI_F64).abs() <= 1e-15,
        "Variant C pi exceeded tight tolerance"
    );
    assert!(
        ((units::deg() - REF_DEG_F64) / REF_DEG_F64).abs() <= 1e-15,
        "Variant C deg exceeded tight tolerance"
    );
    assert!(
        ((units::rpm(1.0) - REF_RPM_EXPR_F64) / REF_RPM_EXPR_F64).abs() <= 1e-15,
        "Variant C rpm exceeded tight tolerance"
    );

    // Independent 70-digit Decimal expectations for representative RPM -> rad/s.
    let rpm_cases: &[(f64, u64)] = &[
        (1.0, 0x3fba_cee9_f37b_ebd5),
        (200.0, 0x4034_f1a6_c638_d03e),
        (500.0, 0x404a_2e10_77c7_044e),
        (1000.0, 0x405a_2e10_77c7_044e),
        (3000.0, 0x4073_a28c_59d5_433b),
        (6000.0, 0x4083_a28c_59d5_433b),
        (6500.0, 0x4085_456d_6151_b37f),
        (9000.0, 0x408d_73d2_86bf_e4d8),
        (12000.0, 0x4093_a28c_59d5_433b),
        (18000.0, 0x409d_73d2_86bf_e4d8),
    ];
    for &(rpm_val, expected_bits) in rpm_cases {
        let expected = f64::from_bits(expected_bits);
        for sign in [1.0, -1.0] {
            let r = sign * rpm_val;
            let got = units::rpm(r);
            let want = sign * expected;
            assert_eq!(got.to_bits(), want.to_bits(), "rpm({r}) bit mismatch");
            let back = units::to_rpm(got);
            assert!(
                ulp_distance(back, r) <= 1,
                "to_rpm(rpm({r})) drifted > 1 ULP: got {back}"
            );
        }
    }

    // Arithmetic ordering: inverse uses exact `/ C` rather than `* (1.0 / C)`.
    // At 11.0 RPM, `/ C` produces `0x4025_ffff_ffff_ffff`, while `* (1.0 / C)` gives `11.0`.
    let w11 = units::rpm(11.0);
    assert_eq!(units::to_rpm(w11).to_bits(), 0x4025_ffff_ffff_ffff);
    assert_ne!(
        (w11 / REF_RPM_EXPR_F64).to_bits(),
        (w11 * (1.0 / REF_RPM_EXPR_F64)).to_bits()
    );

    // Independent 70-digit Decimal expectations for degree -> radian conversions.
    let deg_cases: &[(f64, u64)] = &[
        (1.0, 0x3f91_df46_a252_9d39),
        (12.0, 0x3fca_cee9_f37b_ebd6),
        (18.0, 0x3fd4_1b2f_769c_f0e0),
        (25.0, 0x3fdb_ecde_5da1_15a9),
        (30.0, 0x3fe0_c152_382d_7365),
        (45.0, 0x3fe9_21fb_5444_2d18),
        (90.0, 0x3ff9_21fb_5444_2d18),
        (100.0, 0x3ffb_ecde_5da1_15a9),
        (180.0, 0x4009_21fb_5444_2d18),
        (360.0, 0x4019_21fb_5444_2d18),
        (720.0, 0x4029_21fb_5444_2d18),
    ];
    for &(deg_val, expected_bits) in deg_cases {
        let expected = f64::from_bits(expected_bits);
        for sign in [1.0, -1.0] {
            let got = units::angle(sign * deg_val, units::deg());
            assert!(
                ulp_distance(got, sign * expected) <= 1,
                "angle({} deg) drifted: got 0x{:016x}, want 0x{:016x}",
                sign * deg_val,
                got.to_bits(),
                (sign * expected).to_bits()
            );
        }
    }

    // Independent 70-digit Decimal expectations for bore cross-sectional areas and
    // arithmetic ordering equivalence between CylinderBank (`pi*d*d/4`) and
    // CombustionChamber (`pi*(d/2)*(d/2)`).
    let bore_cases: &[(f64, u64)] = &[
        (0.05, 0x3f60_15bf_9217_271a),
        (0.072, 0x3f70_ad48_0dd7_49b7),
        (0.086, 0x3f77_caf9_2b73_592b),
        (0.096, 0x3f7d_a5d5_6df0_830e),
        (0.0995, 0x3f7f_d958_fa23_03c9),
        (0.1, 0x3f80_15bf_9217_271a),
        (0.10325, 0x3f81_25c0_5787_1fac),
    ];
    for &(bore, nearest_bits) in bore_cases {
        let bank = CylinderBank::new(CylinderBankParameters {
            angle: 0.0,
            bore,
            deck_height: 0.25,
            cylinder_count: 1,
            position_x: 0.0,
            position_y: 0.0,
            display_depth: 0.4,
            index: 0,
        });
        let bank_area = bank.bore_surface_area();
        let r = bore / 2.0;
        let chamber_area = constants::pi() * r * r;
        assert_eq!(
            bank_area.to_bits(),
            chamber_area.to_bits(),
            "bore={bore}: power-of-2 division ordering should match bit-for-bit"
        );
        assert!(
            ulp_distance(bank_area, f64::from_bits(nearest_bits)) <= 1,
            "bore={bore}: area deviated > 1 ULP from 70-digit Decimal nearest"
        );
    }
}

#[test]
fn p1_zero_signed_zero_negative_rotation_extremes_and_nonfinite_contracts() {
    // +0.0 vs -0.0 preservation in conversions vs magnitude stripping in Engine accessors.
    assert_eq!(units::rpm(0.0).to_bits(), 0.0_f64.to_bits());
    assert_eq!(units::rpm(-0.0).to_bits(), (-0.0_f64).to_bits());
    assert_eq!(units::to_rpm(0.0).to_bits(), 0.0_f64.to_bits());
    assert_eq!(units::to_rpm(-0.0).to_bits(), (-0.0_f64).to_bits());

    let mut sim = build_simulator();
    let crank_body = sim.engine.crankshafts[0].body.get();

    for zero in [0.0_f64, -0.0_f64] {
        sim.solver.bodies[crank_body].v_theta = zero;
        assert_eq!(sim.engine.get_rpm(&sim.solver.bodies).to_bits(), 0);
        assert_eq!(sim.engine.get_speed(&sim.solver.bodies).to_bits(), 0);
        assert!(sim.engine.is_spinning_cw(&sim.solver.bodies));
    }

    // Negative rotation (CW = normal) vs positive rotation (CCW = reverse):
    // Engine::get_rpm/get_speed are magnitudes, while ignition & dyno depend on sign.
    let w3000 = units::rpm(3000.0);
    sim.solver.bodies[crank_body].v_theta = -w3000;
    let cw_rpm = sim.engine.get_rpm(&sim.solver.bodies);
    let cw_speed = sim.engine.get_speed(&sim.solver.bodies);
    assert!(sim.engine.is_spinning_cw(&sim.solver.bodies));

    sim.solver.bodies[crank_body].v_theta = w3000;
    let ccw_rpm = sim.engine.get_rpm(&sim.solver.bodies);
    let ccw_speed = sim.engine.get_speed(&sim.solver.bodies);
    assert!(!sim.engine.is_spinning_cw(&sim.solver.bodies));

    assert_eq!(cw_rpm.to_bits(), ccw_rpm.to_bits());
    assert_eq!(cw_speed.to_bits(), ccw_speed.to_bits());
    assert!(ulp_distance(cw_rpm, 3000.0) <= 1);

    let mut asym_timing = Function::new(2, 500.0);
    asym_timing.add_sample(-400.0, 0.05);
    asym_timing.add_sample(400.0, 0.40);
    let ig = IgnitionModule::new(1, Arc::new(asym_timing), 1000.0, 0.05);
    assert!((ig.get_timing_advance(-w3000) - 0.40).abs() < 1e-12);
    assert!((ig.get_timing_advance(w3000) - 0.05).abs() < 1e-12);

    // Dynamometer v_bias & torque-limit signs depend on rotational direction (`v_theta < 0`).
    let mut dyno = Dynamometer {
        body: 0,
        rotation_speed: w3000,
        enabled: true,
        hold: false,
        ..Default::default()
    };
    let state = SystemState::default();
    let mut out_cw = Output::default();
    let mut out_ccw = Output::default();
    dyno.calculate(
        &mut out_cw,
        &state,
        &[RigidBody {
            v_theta: -1.0,
            ..Default::default()
        }],
    );
    dyno.calculate(
        &mut out_ccw,
        &state,
        &[RigidBody {
            v_theta: 1.0,
            ..Default::default()
        }],
    );
    assert_eq!(out_cw.v_bias[0], w3000);
    assert_eq!(out_ccw.v_bias[0], -w3000);
    assert_eq!(out_cw.limits[0][0], 0.0);
    assert!(out_cw.limits[0][1] > 0.0);
    assert!(out_ccw.limits[0][0] < 0.0);
    assert_eq!(out_ccw.limits[0][1], 0.0);

    // Extreme finite values.
    let subnormal = f64::from_bits(1);
    assert!(units::rpm(subnormal).is_finite());
    assert!(units::rpm(f64::MIN_POSITIVE).is_finite());
    assert!(units::rpm(f64::MAX).is_finite());
    assert!(units::rpm(-f64::MAX).is_finite());
    let max_safe_w = f64::MAX * constants::RPM_COEFF;
    assert!(units::to_rpm(max_safe_w).is_finite());
    assert_eq!(units::to_rpm(f64::MAX), f64::INFINITY);
    assert_eq!(units::to_rpm(-f64::MAX), f64::NEG_INFINITY);

    // Nonfinite rejection where API contracts promise rejection.
    let custom_nan = f64::from_bits(0x7ff8_0000_0000_0042);
    for bad in [f64::NAN, custom_nan, f64::INFINITY, f64::NEG_INFINITY] {
        assert!(!sim.start_frame(bad), "start_frame must reject {bad}");
        assert_eq!(sim.simulation_steps(), 0);

        sim.solver.bodies[crank_body].theta = bad;
        assert!(
            sim.cam_angle_degrees().is_nan(),
            "cam_angle_degrees must return NaN for nonfinite crank angle {bad}"
        );

        let mut cfg = RollingRoadConfig::default();
        cfg.roller_radius_m = bad;
        assert!(cfg.validate().is_err());

        let mut f = Function::new(2, 1.0);
        f.add_sample(0.0, 1.0);
        f.add_sample(1.0, 2.0);
        if bad.is_nan() {
            assert_eq!(f.sample_triangle(bad), 0.0);
        } else if bad == f64::INFINITY {
            assert_eq!(f.sample_triangle(bad), 2.0);
        } else {
            assert_eq!(f.sample_triangle(bad), 1.0);
        }

        let gf = engine_sim_core::function::default_gaussian_filter();
        assert_eq!(gf.evaluate(bad), 0.0);
    }

    // Engine::get_volumetric_efficiency returns NaN on nonfinite/nonpositive displacement.
    sim.engine.displacement = f64::NAN;
    assert!(sim
        .engine
        .get_volumetric_efficiency(&sim.solver.bodies)
        .is_nan());
    sim.engine.displacement = 0.0;
    assert!(sim
        .engine
        .get_volumetric_efficiency(&sim.solver.bodies)
        .is_nan());

    // Connecting-rod geometry reachability & documented `Engine::place_rod` defect:
    // `Engine::place_rod` omits `/ rod.length` in `acos(ddx)`, yielding NaN if |ddx| > 1.0.
    let crank = Arc::new(Crankshaft::new(CrankshaftParameters {
        crank_throw: 1.5,
        rod_journals: 1,
        ..Default::default()
    }));
    let bank = Arc::new(CylinderBank::new(CylinderBankParameters {
        angle: 0.0,
        bore: 0.1,
        deck_height: 5.0,
        cylinder_count: 1,
        index: 0,
        ..Default::default()
    }));
    let unreachable_rod = ConnectingRod::new(ConnectingRodParameters {
        length: 1.0,
        crankshaft: Some(crank.clone()),
        piston_bank: Some(bank.clone()),
        piston_cylinder_index: 0,
        ..Default::default()
    });
    assert!(place_rod(&unreachable_rod, &bank, 0.0).is_none());

    let oversized_rod = ConnectingRod::new(ConnectingRodParameters {
        length: 3.0,
        crankshaft: Some(crank),
        piston_bank: Some(bank.clone()),
        piston_cylinder_index: 0,
        ..Default::default()
    });
    let (_, _, raw_theta, s) =
        place_rod(&oversized_rod, &bank, 0.0).expect("geometrically reachable");
    assert!(s > 0.0);
    assert!(
        raw_theta.is_nan(),
        "expected documented Engine::place_rod acos(ddx) without /rod.length to NaN when |ddx|>1"
    );
}

#[test]
fn p1_nextafter_boundaries_wrap_crossings_and_inherited_anomalies() {
    let pi = constants::pi();
    let two_pi = 2.0 * pi;
    let four_pi = 4.0 * pi;

    let crank = Crankshaft::new(CrankshaftParameters {
        rod_journals: 1,
        tdc: 0.0,
        ..Default::default()
    });
    crank.body.set(0);
    let cam = Camshaft::new(CamshaftParameters {
        lobes: 1,
        lobe_profile: symmetric_lobe(0.5, 0.01),
        advance: 0.0,
        base_radius: 0.01,
    });

    // Adjacent representable floats (`nextafter`) around 0, pi, 2*pi, 4*pi and multi-turn.
    let anchors = [
        0.0,
        pi,
        two_pi,
        four_pi,
        -two_pi,
        -four_pi,
        8.0 * pi,
        -8.0 * pi,
        100.0 * pi,
        -100.0 * pi,
    ];
    for &center in &anchors {
        for x in [center.next_down(), center, center.next_up()] {
            let bodies = [RigidBody {
                theta: x,
                ..Default::default()
            }];
            let cyc = crank.get_cycle_angle(0.0, &bodies);
            assert!(cyc.is_finite() && (0.0..=four_pi).contains(&cyc));
            // Documented IEEE-754 boundary rounding when `-x` falls in `(-2.22e-16, 0)`:
            if x == 0.0_f64.next_up() {
                assert_eq!(
                    cyc, four_pi,
                    "tiny negative remainder rounds + 4*pi to 4*pi"
                );
            } else if x == 0.0 {
                // `-(+0.0) + 0.0 == +0.0` under IEEE-754 RNE.
                assert_eq!(cyc.to_bits(), 0.0_f64.to_bits());
            } else if x > 0.0 && (-x % four_pi) == 0.0 {
                // Exact positive multiple of `4*pi`: `-x % 4*pi` produces `-0.0`.
                assert!(cyc == 0.0 && cyc.is_sign_negative());
            } else {
                assert!(cyc < four_pi, "theta={x:e} gave cyc={cyc:e} == 4*pi");
            }

            let cam_a = cam.get_angle(x);
            assert!(cam_a.is_finite() && (0.0..=two_pi).contains(&cam_a));
            if x == 0.0_f64.next_down() {
                // Subnormal `-5e-324 * 0.5` underflows to `-0.0`!
                assert!(cam_a == 0.0 && cam_a.is_sign_negative());
            } else if x == 0.0 {
                assert_eq!(cam_a.to_bits(), 0.0_f64.to_bits());
            } else {
                assert!(cam_a < two_pi);
            }

            let lift = cam.sample_lobe(x);
            assert!(lift.is_finite() && lift >= 0.0);

            // Exact `WIRE.txt` §9 canonical wrap stays strictly in `[0, period)` without -0.0.
            let canonical_4pi = wire_wrap(-x, four_pi);
            assert!(
                canonical_4pi >= 0.0
                    && canonical_4pi < four_pi
                    && !canonical_4pi.is_sign_negative(),
                "canonical wrap out of range at {x:e}: {canonical_4pi:e}"
            );
        }
    }

    // Also verify Camshaft::get_angle(-1e-16) hits the `2*pi` rounding edge!
    assert_eq!(cam.get_angle(-1e-16), two_pi);

    // Documented positive_mod subnormal underflow anomaly at -0.0.next_down() (-5e-324).
    let neg_sub = (-0.0_f64).next_down();
    assert_eq!(positive_mod(neg_sub, four_pi), neg_sub);
    assert_eq!(positive_mod(-1e-300, four_pi), 0.0);
    let step_below_4pi = four_pi - four_pi.next_down();
    assert_eq!(positive_mod(-step_below_4pi, four_pi), four_pi.next_down());

    // Cam lobe continuity across nextafter(0) and symmetric tails across nextafter(pi).
    let lift_neg_eps = cam.sample_lobe(0.0_f64.next_down());
    let lift_zero = cam.sample_lobe(0.0);
    let lift_pos_eps = cam.sample_lobe(0.0_f64.next_up());
    assert!((lift_zero - 0.01).abs() < 1e-15);
    assert!((lift_neg_eps - lift_zero).abs() < 1e-15);
    assert!((lift_pos_eps - lift_zero).abs() < 1e-15);
    assert_eq!(cam.sample_lobe(pi.next_down()), 0.0);
    assert_eq!(cam.sample_lobe(pi), 0.0);
    assert_eq!(cam.sample_lobe(pi.next_up()), 0.0);

    // Ignition exact boundary crossing (`next_down(a) -> a -> next_up(a)`): single trigger.
    let target = 2.0 * pi;
    let mut ig = IgnitionModule::new(1, flat_timing(0.0), 1000.0, 0.05);
    ig.set_firing_order(0, target);
    ig.enabled = true;

    // CW (v_theta < 0, cycle_angle increasing): fires when crossing into `[target, ...)`.
    ig.reset(target.next_down());
    ig.update(0.0001, target, -50.0);
    assert!(
        !ig.get_ignition_event(0),
        "half-open [r0, r1) must not fire when r1 == target"
    );
    ig.update(0.0001, target.next_up(), -50.0);
    assert!(
        ig.get_ignition_event(0),
        "must fire exactly once when stepping off target"
    );

    // CCW (v_theta > 0, cycle_angle decreasing): fires when crossing `[target, r0)`.
    ig.reset(target.next_up());
    ig.reset_ignition_events();
    ig.update(0.0001, target, 50.0);
    assert!(
        ig.get_ignition_event(0),
        "CCW half-open [r1, r0) fires upon reaching target"
    );
    ig.reset_ignition_events();
    ig.update(0.0001, target.next_down(), 50.0);
    assert!(
        !ig.get_ignition_event(0),
        "must not duplicate trigger on subsequent step past target"
    );

    // Wrap crossings: [0, r1) on CW wrap and [r1, 4*pi) on CCW wrap fire cleanly;
    // explicitly record inherited C++ wrap bug for [r0, 4*pi) CW and [0, r0) CCW.
    let mut ig_wrap = IgnitionModule::new(3, flat_timing(0.0), 1000.0, 0.05);
    ig_wrap.set_firing_order(0, 0.0);
    ig_wrap.set_firing_order(1, 0.02);
    ig_wrap.set_firing_order(2, four_pi - 0.1);
    ig_wrap.enabled = true;

    ig_wrap.reset(four_pi - 0.2);
    ig_wrap.update(0.001, 0.05, -50.0);
    assert!(
        ig_wrap.get_ignition_event(0),
        "exact 0/4pi fires CW across wrap"
    );
    assert!(ig_wrap.get_ignition_event(1), "post-wrap [0, r1) fires CW");
    assert!(
        !ig_wrap.get_ignition_event(2),
        "documented C++ wrap bug drops [r0, 4*pi) during CW wrap"
    );

    ig_wrap.reset(0.05);
    ig_wrap.reset_ignition_events();
    ig_wrap.update(0.001, four_pi - 0.2, 50.0);
    assert!(
        ig_wrap.get_ignition_event(2),
        "pre-wrap [r1, 4*pi) fires CCW across wrap"
    );
    assert!(
        !ig_wrap.get_ignition_event(1),
        "documented C++ wrap bug drops [0, r0) during CCW wrap"
    );

    // Bounded 20-cycle (40 crank turns) multi-turn bidirectional ignition & valve-lift sweeps.
    // Use realistic 25 deg advance (or 90 deg increments away from 4*pi wrap ambiguity)
    // and exact divisor steps of 4*pi so 20 cycles produce exact 1 event/cycle/cylinder.
    for &(dir_label, v_theta) in &[("CW", -units::rpm(3000.0)), ("CCW", units::rpm(3000.0))] {
        let mut ig_multi = IgnitionModule::new(4, flat_timing(25.0 * units::deg()), 1000.0, 0.05);
        for c in 0..4 {
            ig_multi.set_firing_order(c, (c as f64 / 4.0) * four_pi);
        }
        ig_multi.enabled = true;

        let steps_per_cycle = 180usize;
        let total_cycles = 20usize;
        let d_angle = four_pi / steps_per_cycle as f64;
        let mut theta = 0.0_f64;
        let crank_multi = Crankshaft::new(CrankshaftParameters {
            rod_journals: 1,
            tdc: 0.0,
            ..Default::default()
        });
        crank_multi.body.set(0);
        let init_bodies = [RigidBody {
            theta,
            ..Default::default()
        }];
        ig_multi.reset(crank_multi.get_cycle_angle(0.0, &init_bodies));

        let mut counts = [0usize; 4];
        for _ in 0..(steps_per_cycle * total_cycles) {
            theta += if v_theta < 0.0 { -d_angle } else { d_angle };
            let bodies = [RigidBody {
                theta,
                ..Default::default()
            }];
            let cyc = wire_wrap(crank_multi.get_cycle_angle(0.0, &bodies), four_pi);
            ig_multi.reset_ignition_events();
            ig_multi.update(1e-4, cyc, v_theta);
            for (c, count) in counts.iter_mut().enumerate() {
                if ig_multi.get_ignition_event(c) {
                    *count += 1;
                }
            }
        }
        assert_eq!(
            counts, [total_cycles; 4],
            "{dir_label} 20-cycle sweep missed or duplicated ignition events: {counts:?}"
        );
    }

    // Bounded 20-cycle valve-lift sweep across CW and CCW directions.
    let mut cam_valve = Camshaft::new(CamshaftParameters {
        lobes: 1,
        lobe_profile: symmetric_lobe(60.0 * units::deg(), 0.01),
        advance: 0.0,
        base_radius: 0.01,
    });
    cam_valve.set_lobe_centerline(0, 180.0 * units::deg());
    for dir in [-1.0_f64, 1.0_f64] {
        let steps_per_cycle = 720usize;
        let total_cycles = 20usize;
        let d_crank = dir * (four_pi / steps_per_cycle as f64);
        let mut opens = 0usize;
        let mut closes = 0usize;
        let mut prev_open = cam_valve.valve_lift(0, 0.0) > 0.0;
        assert!(!prev_open, "valve must start closed at crank=0");
        for step in 1..=(steps_per_cycle * total_cycles) {
            let lift = cam_valve.valve_lift(0, step as f64 * d_crank);
            let is_open = lift > 0.0;
            if is_open && !prev_open {
                opens += 1;
            } else if !is_open && prev_open {
                closes += 1;
            }
            prev_open = is_open;
        }
        assert_eq!(opens, total_cycles);
        assert_eq!(closes, total_cycles);
    }
}

#[test]
fn p1_exhaust_phase_mapping_distinct_from_rpm_magnitude() {
    let pi = constants::pi();
    let two_pi = 2.0 * pi;
    let four_pi = 4.0 * pi;

    let mut sim = build_simulator();
    let crank_body = sim.engine.crankshafts[0].body.get();
    let tdc = sim.engine.crankshafts[0].tdc;
    let omega = units::rpm(3000.0);

    // Verify `Engine::get_rpm` / `get_speed` lose rotational sign, while explicit
    // exhaust phase equations (`WIRE.txt` §9) track signed rotation & crank mod 2pi.
    sim.solver.bodies[crank_body].v_theta = -omega;
    let rpm_cw = sim.engine.get_rpm(&sim.solver.bodies);
    let signed_rpm_cw = -sim.solver.bodies[crank_body].v_theta * (60.0 / two_pi);

    sim.solver.bodies[crank_body].v_theta = omega;
    let rpm_ccw = sim.engine.get_rpm(&sim.solver.bodies);
    let signed_rpm_ccw = -sim.solver.bodies[crank_body].v_theta * (60.0 / two_pi);

    assert_eq!(rpm_cw.to_bits(), rpm_ccw.to_bits());
    assert!(signed_rpm_cw > 0.0 && signed_rpm_ccw < 0.0);
    assert!(ulp_distance(signed_rpm_cw, 3000.0) <= 1);
    assert!(ulp_distance(signed_rpm_ccw, -3000.0) <= 1);

    // Walk 10 turns CW then CCW; verify `crank_angle == wrap(cycle_phase, 2*pi)` and
    // cycle progression direction reverses cleanly.
    let step = two_pi / 36.0;
    let mut prev_cw_phase = None;
    for k in 1..=360 {
        let theta = tdc - (k as f64) * step;
        sim.solver.bodies[crank_body].theta = theta;
        let raw_theta = sim.engine.crankshafts[0].get_angle(&sim.solver.bodies);
        let cycle_phase = wire_wrap(-raw_theta, four_pi);
        let crank_phase = wire_wrap(-raw_theta, two_pi);
        assert!(
            (wire_wrap(cycle_phase, two_pi) - crank_phase).abs() <= 1e-13,
            "exhaust phase wrap(cycle, 2pi) diverged at k={k}"
        );
        if let Some(prev) = prev_cw_phase {
            if cycle_phase > 0.5 && prev < four_pi - 0.5 {
                assert!(cycle_phase > prev, "CW must advance cycle phase");
            }
        }
        prev_cw_phase = Some(cycle_phase);
    }

    // Firing TDC (`0`) vs Overlap TDC (`2*pi` crank = `180 deg` cam) via `cam_angle_degrees()`.
    sim.solver.bodies[crank_body].theta = tdc;
    assert!(sim.cam_angle_degrees() <= 1e-12);
    sim.solver.bodies[crank_body].theta = tdc - two_pi;
    assert!((sim.cam_angle_degrees() - 180.0).abs() <= 1e-10);
}

#[test]
fn p1_bounded_repeated_kinematic_cycles_and_events() {
    let label = "Option_C_CoherentCandidate";
    let four_pi = 4.0 * constants::pi();

    let mut sim = build_simulator();
    sim.simulation_frequency = 10000.0;
    sim.set_dyno_enabled(true);
    sim.set_dyno_hold(true);
    sim.set_dyno_rotation_speed(units::rpm(3000.0));
    sim.engine.set_throttle(1.0);
    sim.engine.ignition.enabled = true;

    // Place crank at 3000 RPM CW and reset ignition to establish steady periodic tracking.
    let crank_body = sim.engine.crankshafts[0].body.get();
    sim.solver.bodies[crank_body].v_theta = -units::rpm(3000.0);
    let init_cycle = sim.engine.crankshafts[0].get_cycle_angle(0.0, &sim.solver.bodies);
    sim.engine.ignition.reset(init_cycle);
    let mut ig_observer = IgnitionModule::new(
        1,
        sim.engine.ignition.timing_curve.clone(),
        sim.engine.ignition.rev_limit,
        sim.engine.ignition.limiter_duration,
    );
    ig_observer.set_firing_order(0, sim.engine.ignition.plugs[0].angle);
    ig_observer.enabled = true;
    ig_observer.reset(init_cycle);

    let steps = 4000usize; // 0.4 s at 10 kHz = 10 full 4-stroke (4*pi) cycles
    let timestep = sim.get_timestep();
    let mut prev_cycle = init_cycle;
    let mut tdc_wraps = 0usize;
    let mut ignition_count = 0usize;
    let mut lit_events = 0usize;
    let mut intake_opens = 0usize;
    let mut exhaust_opens = 0usize;
    let mut prev_intake_open = false;
    let mut prev_exhaust_open = false;

    for step in 0..steps {
        sim.step(1);
        let crank = &sim.engine.crankshafts[0];
        let body = &sim.solver.bodies[crank.body.get()];
        assert!(
            body.theta.is_finite() && body.v_theta.is_finite(),
            "{label}: nonfinite crank at step {step}"
        );

        // Rod geometry kinematic residual check on rotated crank-pin to piston-wrist-pin distance.
        let rod = &sim.engine.rods[0];
        let piston = &sim.engine.pistons[0];
        let (lx, ly) = crank.rod_journal_position_local(rod.journal as usize);
        let (jx, jy) = body.local_to_world(lx, ly);
        let pb = &sim.solver.bodies[piston.body];
        let (wx, wy) = pb.local_to_world(0.0, piston.wrist_pin_location);
        let dist = ((wx - jx).powi(2) + (wy - jy).powi(2)).sqrt();
        assert!(
            (dist - rod.length).abs() < 1e-4,
            "{label}: kinematic rod link residual {} at step {step}",
            (dist - rod.length).abs()
        );

        let cyc = crank.get_cycle_angle(0.0, &sim.solver.bodies);
        if cyc < prev_cycle && (prev_cycle - cyc) > four_pi * 0.5 {
            tdc_wraps += 1;
        }
        prev_cycle = cyc;

        // `Simulator::simulate_step_internal` resets ignition events at the end of every
        // step; track both the mirror `IgnitionModule` across `sim.step(1)` and real
        // combustion events once intake fuel priming arrives.
        ig_observer.reset_ignition_events();
        ig_observer.update(timestep, cyc, body.v_theta);
        if ig_observer.get_ignition_event(0) {
            ignition_count += 1;
        }
        if sim.engine.chambers[0].pop_lit_last_frame() {
            lit_events += 1;
        }

        let crank_ang = crank.get_angle(&sim.solver.bodies);
        let head = &sim.engine.heads[0];
        let in_open = head.intake_valve_lift(0, crank_ang, false) > 0.0;
        let ex_open = head.exhaust_valve_lift(0, crank_ang, false) > 0.0;
        if in_open && !prev_intake_open {
            intake_opens += 1;
        }
        if ex_open && !prev_exhaust_open {
            exhaust_opens += 1;
        }
        prev_intake_open = in_open;
        prev_exhaust_open = ex_open;
    }

    assert!(
        (9..=10).contains(&tdc_wraps),
        "{label}: unexpected 4*pi wrap count {tdc_wraps}"
    );
    assert!(
        (9..=10).contains(&ignition_count),
        "{label}: unexpected ignition count {ignition_count}"
    );
    assert!(
        lit_events >= 1 && sim.engine.chambers[0].n_burnt_fuel > 0.0,
        "{label}: expected real combustion events (lit={lit_events}, burnt={})",
        sim.engine.chambers[0].n_burnt_fuel
    );
    assert!(
        (9..=10).contains(&intake_opens) && (9..=10).contains(&exhaust_opens),
        "{label}: unexpected valve crossings intake={intake_opens} exhaust={exhaust_opens}"
    );
}

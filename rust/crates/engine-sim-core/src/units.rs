//! Port of `include/units.h`.
//!
//! The original is a set of `constexpr` scaling factors plus trivial
//! `constexpr` conversions. They are dimensionless multipliers applied to
//! `double`, so the port is a straight 1:1 mapping into `f64` constants and
//! conversion functions. Angular conversions ([`DEG`], [`deg`], [`rpm`],
//! [`to_rpm`]) derive coherently from [`crate::constants::PI`].
//!
//! ```
//! use engine_sim_core::units;
//! let rad_s = units::rpm(3000.0);
//! assert!((units::to_rpm(rad_s) - 3000.0).abs() < 1e-12);
//! assert!((units::to_psia(units::psia(14.7)) - 14.7).abs() < 1e-12);
//! ```

use crate::constants;

// ---------------------------------------------------------------- force
pub const N: f64 = 1.0;
pub const LBF: f64 = N * 4.4482216152605;

// ---------------------------------------------------------------- mass
pub const KG: f64 = 1.0;
pub const G: f64 = KG / 1000.0;
pub const LB: f64 = 0.45359237 * KG;

// ---------------------------------------------------------------- distance
pub const M: f64 = 1.0;
pub const CM: f64 = M / 100.0;
pub const MM: f64 = M / 1000.0;
pub const KM: f64 = M * 1000.0;
pub const INCH: f64 = CM * 2.54;
pub const FOOT: f64 = INCH * 12.0;
pub const THOU: f64 = INCH / 1000.0;
pub const MILE: f64 = M * 1609.344;

// ---------------------------------------------------------------- time
pub const SEC: f64 = 1.0;
pub const MINUTE: f64 = 60.0 * SEC;
pub const HOUR: f64 = 60.0 * MINUTE;

// ---------------------------------------------------------------- torque
pub const NM: f64 = N * M;
pub const FT_LB: f64 = FOOT * LBF;

// ---------------------------------------------------------------- power
pub const W: f64 = NM / SEC;
pub const KW: f64 = W * 1000.0;
pub const HP: f64 = 550.0 * FT_LB / SEC;

// ---------------------------------------------------------------- volume
pub const M3: f64 = 1.0;
pub const CC: f64 = CM * CM * CM;
pub const ML: f64 = CC;
pub const L: f64 = ML * 1000.0;
pub const CUBIC_FEET: f64 = FOOT * FOOT * FOOT;
pub const CUBIC_INCHES: f64 = INCH * INCH * INCH;
pub const GAL: f64 = 3.785411784 * L;

// ---------------------------------------------------------------- molecular
pub const MOL: f64 = 1.0;
// SI molecular prefixes.
pub const KMOL: f64 = MOL * 1000.0;
pub const MMOL: f64 = MOL / 1000.0;
pub const LBMOL: f64 = MOL * 453.59237;

// ---------------------------------------------------------------- flow rate (moles)
pub const MOL_PER_SEC: f64 = MOL / SEC;
// Ideal-gas molar flow at 60 °F and 1 atm, in mol/s per standard ft³/min.
pub const SCFM: f64 = 101325.0 * CUBIC_FEET / (constants::R * 288.7055555555555 * MINUTE);

// ---------------------------------------------------------------- area
pub const M2: f64 = 1.0;
pub const CM2: f64 = CM * CM;

// ---------------------------------------------------------------- pressure
pub const PA: f64 = 1.0;
pub const KPA: f64 = PA * 1000.0;
pub const MPA: f64 = PA * 1_000_000.0;
pub const ATM: f64 = 101.325 * KPA;
pub const MBAR: f64 = PA * 100.0;
pub const BAR: f64 = MBAR * 1000.0;
pub const PSI: f64 = LBF / (INCH * INCH);
pub const PSIG: f64 = PSI;
pub const IN_HG: f64 = PA * 3386.3886666666713;
// Conventional inch of water, 249.08891 Pa.
pub const IN_H2O: f64 = 249.08891 * PA;

// ---------------------------------------------------------------- temperature
pub const K: f64 = 1.0;
pub const K0: f64 = 273.15;
pub const C: f64 = K;
pub const F: f64 = (5.0 / 9.0) * K;
pub const F0: f64 = -459.67;

// ---------------------------------------------------------------- energy
pub const J: f64 = 1.0;
pub const KJ: f64 = J * 1000.0;
pub const MJ: f64 = J * 1_000_000.0;

// ---------------------------------------------------------------- angles
pub const RAD: f64 = 1.0;
pub const DEG: f64 = RAD * (constants::PI / 180.0);

/// Degree-to-radian conversion coherent with [`constants::PI`].
pub const fn deg() -> f64 {
    DEG
}

/// `units::AirMolecularMass` — kg/mol.
pub const AIR_MOLECULAR_MASS: f64 = mass(28.97, G) / MOL;

// ------------------------------------------------------------ conversions

pub const fn distance(v: f64, unit: f64) -> f64 {
    v * unit
}

pub const fn area(v: f64, unit: f64) -> f64 {
    v * unit
}

pub const fn torque(v: f64, unit: f64) -> f64 {
    v * unit
}

pub const fn rpm(rpm: f64) -> f64 {
    rpm * constants::RPM_COEFF
}

pub const fn to_rpm(rad_s: f64) -> f64 {
    rad_s / constants::RPM_COEFF
}

pub const fn pressure(v: f64, unit: f64) -> f64 {
    v * unit
}

/// Absolute psi to absolute pascals (no atmospheric offset).
pub const fn psia(p: f64) -> f64 {
    pressure(p, PSI)
}

pub const fn to_psia(p: f64) -> f64 {
    p / PSI
}

pub const fn mass(v: f64, unit: f64) -> f64 {
    v * unit
}

pub const fn force(v: f64, unit: f64) -> f64 {
    v * unit
}

pub const fn volume(v: f64, unit: f64) -> f64 {
    v * unit
}

pub const fn flow(v: f64, unit: f64) -> f64 {
    v * unit
}

/// `units::convert(v, unit0, unit1)`
pub const fn convert_units(v: f64, unit0: f64, unit1: f64) -> f64 {
    v * (unit0 / unit1)
}

/// `units::convert(v, unit)`
pub const fn convert(v: f64, unit: f64) -> f64 {
    v / unit
}

pub const fn celcius(t_c: f64) -> f64 {
    t_c * C + K0
}

pub const fn kelvin(t: f64) -> f64 {
    t * K
}

pub const fn fahrenheit(t_f: f64) -> f64 {
    F * (t_f - F0)
}

pub const fn to_absolute_fahrenheit(t: f64) -> f64 {
    t / F
}

pub const fn angle(v: f64, unit: f64) -> f64 {
    v * unit
}

pub const fn energy(v: f64, unit: f64) -> f64 {
    v * unit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn molecular_prefixes_follow_si_definitions() {
        // Check the public scaling values themselves, not just a round trip:
        // inverse conversions alone can hide equally wrong forward factors.
        assert_eq!(KMOL.to_bits(), 1000.0_f64.to_bits());
        assert_eq!(MMOL.to_bits(), 0.001_f64.to_bits());
        assert_eq!(convert_units(1.0, KMOL, MOL), 1000.0);
        assert_eq!(convert_units(1.0, MOL, MMOL), 1000.0);
        assert_eq!(convert_units(1.0, KMOL, MMOL), 1_000_000.0);
    }

    #[test]
    fn standard_flow_and_absolute_pressure_have_explicit_reference_values() {
        assert!((LBF - 4.4482216152605).abs() < 1e-14);
        assert!((PSI - 6894.757293168361).abs() < 1e-9);
        assert!((IN_H2O - 249.08891).abs() < 1e-10);
        assert!((HP - 745.6998715822702).abs() < 1e-10);
        assert!(
            (SCFM - 101325.0 * 0.028316846592 / (8.31446261815324 * 288.7055555555555 * 60.0))
                .abs()
                < 1e-14
        );
        assert_eq!(psia(0.0), 0.0);
        assert!((psia(14.6959487755) - ATM).abs() < 1e-6);
        assert!((to_psia(ATM) - 14.6959487755).abs() < 1e-8);
    }

    #[test]
    fn scaling_factors_match_reference() {
        // values cross-checked against the C++ constants
        assert_eq!(ATM, 101_325.0);
        assert_eq!(AIR_MOLECULAR_MASS, 0.02897);
        assert_eq!(celcius(25.0), 298.15);
        // `convert(v, unit)` expresses v *in* that unit.
        assert!((convert(ATM, ATM) - 1.0).abs() < 1e-15);
        assert!((convert(1.0, ATM) - 1.0 / 101_325.0).abs() < 1e-20);
    }
}

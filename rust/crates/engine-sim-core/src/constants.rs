//! Port of `include/constants.h`.

/// `constants::pi` (`Option C` coherent binary64 nearest `std::f64::consts::PI`, `0x4009_21fb_5444_2d18`).
pub const PI: f64 = 3.141592653589793;

/// Historical upstream C++ `constants::pi` literal (`Variant A` legacy baseline, `0x4009_21fb_5444_2eea`).
pub const LEGACY_PI: f64 = 3.14159265359;

/// Nearest-`f64` `PI`-derived RPM-to-rad/s coefficient (`Option C`, `(2.0 * PI) / 60.0`).
pub const RPM_COEFF: f64 = (2.0 * PI) / 60.0;

/// Historical upstream C++ RPM-to-rad/s coefficient (`Variant A` / `Variant B`, `include/units.h`).
pub const LEGACY_RPM_COEFF: f64 = 0.104719755;

/// Universal gas constant, J/(mol·K) — `constants::R`
pub const R: f64 = 8.31446261815324;

/// `constants::root_2`
pub const ROOT_2: f64 = 1.41421356237309504880168872420969807856967187537694807317667973799;

/// `constants::e`
pub const E: f64 = 2.71828182845904523536028747135266249775724709369995;

pub const fn pi() -> f64 {
    PI
}

pub const fn rpm_coeff() -> f64 {
    RPM_COEFF
}

pub const fn deg_rad() -> f64 {
    PI / 180.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coherent_constants_match_expected_binary64_bits() {
        assert_eq!(PI.to_bits(), std::f64::consts::PI.to_bits());
        assert_eq!(pi().to_bits(), 0x4009_21fb_5444_2d18);
        assert_eq!(RPM_COEFF.to_bits(), ((2.0 * PI) / 60.0).to_bits());
        assert_eq!(rpm_coeff().to_bits(), 0x3fba_cee9_f37b_ebd5);
        assert_eq!(deg_rad().to_bits(), (PI / 180.0).to_bits());
        assert_eq!(LEGACY_PI.to_bits(), 0x4009_21fb_5444_2eea);
        assert_eq!(LEGACY_RPM_COEFF.to_bits(), 0x3fba_cee9_f2f8_5a9a);
    }
}

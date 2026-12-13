//! Port of `include/fuel.h` / `src/fuel.cpp`.

use std::sync::Arc;

use crate::constants;
use crate::function::Function;
use crate::units;
use engine_sim_maths::Maths;

/// `Fuel::Parameters`
#[derive(Clone)]
pub struct FuelParameters {
    pub molecular_mass: f64,
    pub energy_density: f64,
    pub density: f64,
    pub turbulence_to_flame_speed_ratio: Arc<Function>,
    pub molecular_afr: f64,
    pub burning_efficiency_randomness: f64,
    pub max_burning_efficiency: f64,
    pub max_dilution_effect: f64,
    pub max_turbulence_effect: f64,
    pub low_efficiency_attenuation: f64,
}

/// `Fuel`
#[derive(Clone)]
pub struct Fuel {
    molecular_mass: f64,
    energy_density: f64,
    density: f64,
    turbulence_to_flame_speed_ratio: Arc<Function>,
    molecular_afr: f64,
    burning_efficiency_randomness: f64,
    max_burning_efficiency: f64,
    max_dilution_effect: f64,
    max_turbulence_effect: f64,
    low_efficiency_attenuation: f64,
}

impl Fuel {
    pub fn new(params: FuelParameters) -> Self {
        Self {
            molecular_mass: params.molecular_mass,
            energy_density: params.energy_density,
            density: params.density,
            turbulence_to_flame_speed_ratio: params.turbulence_to_flame_speed_ratio,
            molecular_afr: params.molecular_afr,
            burning_efficiency_randomness: params.burning_efficiency_randomness,
            max_burning_efficiency: params.max_burning_efficiency,
            max_dilution_effect: params.max_dilution_effect,
            max_turbulence_effect: params.max_turbulence_effect,
            low_efficiency_attenuation: params.low_efficiency_attenuation,
        }
    }

    pub fn molecular_mass(&self) -> f64 {
        self.molecular_mass
    }

    pub fn energy_density(&self) -> f64 {
        self.energy_density
    }

    pub fn density(&self) -> f64 {
        self.density
    }

    pub fn molecular_afr(&self) -> f64 {
        self.molecular_afr
    }

    pub fn burning_efficiency_randomness(&self) -> f64 {
        self.burning_efficiency_randomness
    }

    pub fn max_burning_efficiency(&self) -> f64 {
        self.max_burning_efficiency
    }

    pub fn max_dilution_effect(&self) -> f64 {
        self.max_dilution_effect
    }

    pub fn max_turbulence_effect(&self) -> f64 {
        self.max_turbulence_effect
    }

    /// `Fuel::m_turbulenceToFlameSpeedRatio`
    pub fn turbulence_to_flame_speed_ratio(&self) -> &Function {
        &self.turbulence_to_flame_speed_ratio
    }

    pub fn low_efficiency_attenuation(&self) -> f64 {
        self.low_efficiency_attenuation
    }

    /// `Fuel::flameSpeed`
    pub fn flame_speed(
        &self,
        turbulence: f64,
        molecular_afr: f64,
        t: f64,
        p: f64,
        _firing_pressure: f64,
        _motoring_pressure: f64,
    ) -> f64 {
        let s_l = self.laminar_burning_velocity(molecular_afr, t, p);
        let p_adjustment = 1.0;

        self.turbulence_to_flame_speed_ratio
            .sample_triangle((turbulence / s_l) * p_adjustment)
            * s_l
    }

    /// `Fuel::laminarBurningVelocity`
    pub fn laminar_burning_velocity(&self, molecular_afr: f64, t: f64, p: f64) -> f64 {
        // Assuming fuel is gasoline
        const ER_M: f64 = 1.21;
        let b_m = units::distance(30.5, units::CM) / units::SEC;
        let b_er = -units::distance(54.9, units::CM) / units::SEC;
        let er = molecular_afr / self.molecular_afr;
        let alpha = 2.4 - 0.271 * Maths::powf(er, 3.51);
        let beta = -0.357 + 0.14 * Maths::powf(er, 2.77);

        let s_l_0 = b_m + b_er * (er - ER_M) * (er - ER_M);
        let t_ratio = t / units::kelvin(298.0);
        let p_ratio = p / units::pressure(1.0, units::ATM);

        s_l_0 * Maths::powf(t_ratio, alpha) * Maths::powf(p_ratio, beta)
    }
}

/// Deterministic replacement for the C++ `rand()` used by the combustion
/// efficiency model.
///
/// The original calls the C library's global `rand()`, whose sequence is
/// implementation-defined, so the ignition efficiency (and therefore the exact
/// energy released) is not reproducible across platforms even in C++. This port
/// makes the sequence explicit and seedable; a zero seed reproduces the common
/// MSVC sequence start behaviour only loosely, so parity tests pin the seed on
/// both sides.
#[derive(Clone, Debug)]
pub struct Rng {
    state: u64,
}

pub const RAND_MAX: f64 = 2147483647.0;

impl Default for Rng {
    fn default() -> Self {
        Self { state: 1 }
    }
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        Self { state: seed | 1 }
    }

    /// Returns a value in `[0, 1]` equivalent to `rand() / RAND_MAX`.
    pub fn next_unit(&mut self) -> f64 {
        // 31-bit LCG with the same modulus as glibc's `rand()`.
        self.state = self.state.wrapping_mul(1103515245).wrapping_add(12345) & 0x7fff_ffff;
        self.state as f64 / RAND_MAX
    }
}

/// Unused import guard: `constants` is referenced by the C++ original's
/// companion macros in downstream modules.
#[allow(dead_code)]
fn _assert_constants() -> f64 {
    constants::R
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_fuel() -> Fuel {
        let mut curve = Function::new(5, 6.0);
        curve.add_sample(0.0, 1.0);
        curve.add_sample(5.0, 3.5);
        curve.add_sample(10.0, 6.0);
        curve.add_sample(20.0, 11.0);
        Fuel::new(FuelParameters {
            molecular_mass: units::mass(100.0, units::G) / units::MOL,
            energy_density: units::energy(48.1, units::KJ) / units::G,
            density: units::mass(0.755, units::KG) / units::L,
            turbulence_to_flame_speed_ratio: Arc::new(curve),
            molecular_afr: 25.0,
            burning_efficiency_randomness: 0.25,
            max_burning_efficiency: 0.92,
            max_dilution_effect: 1.5,
            max_turbulence_effect: 2.0,
            low_efficiency_attenuation: 0.4,
        })
    }

    #[test]
    fn fuel_parameters_getters_roundtrip() {
        let fuel = test_fuel();
        assert_eq!(
            fuel.molecular_mass(),
            units::mass(100.0, units::G) / units::MOL
        );
        assert_eq!(
            fuel.energy_density(),
            units::energy(48.1, units::KJ) / units::G
        );
        assert_eq!(fuel.density(), units::mass(0.755, units::KG) / units::L);
        assert_eq!(fuel.molecular_afr(), 25.0);
        assert_eq!(fuel.burning_efficiency_randomness(), 0.25);
        assert_eq!(fuel.max_burning_efficiency(), 0.92);
        assert_eq!(fuel.max_dilution_effect(), 1.5);
        assert_eq!(fuel.max_turbulence_effect(), 2.0);
        assert_eq!(fuel.low_efficiency_attenuation(), 0.4);
        assert_eq!(fuel.turbulence_to_flame_speed_ratio().len(), 4);
    }

    #[test]
    fn laminar_burning_velocity_peaks_at_reference_er_and_scales_with_state() {
        let fuel = test_fuel();
        let ref_afr = 1.21 * fuel.molecular_afr();
        let s_l_ref = fuel.laminar_burning_velocity(
            ref_afr,
            units::kelvin(298.0),
            units::pressure(1.0, units::ATM),
        );
        assert!(
            (s_l_ref - units::distance(30.5, units::CM) / units::SEC).abs() < 1e-12,
            "reference S_L at ER=1.21, 298 K, 1 atm should equal b_m = 0.305 m/s, got {s_l_ref}"
        );

        let lean = fuel.laminar_burning_velocity(
            0.8 * fuel.molecular_afr(),
            units::kelvin(298.0),
            units::pressure(1.0, units::ATM),
        );
        let rich = fuel.laminar_burning_velocity(
            1.6 * fuel.molecular_afr(),
            units::kelvin(298.0),
            units::pressure(1.0, units::ATM),
        );
        assert!(lean < s_l_ref && rich < s_l_ref);

        let hot = fuel.laminar_burning_velocity(
            ref_afr,
            units::kelvin(600.0),
            units::pressure(1.0, units::ATM),
        );
        let pressurized = fuel.laminar_burning_velocity(
            ref_afr,
            units::kelvin(298.0),
            units::pressure(10.0, units::ATM),
        );
        assert!(hot > s_l_ref);
        assert!(pressurized < s_l_ref);
    }

    #[test]
    fn flame_speed_applies_turbulence_ratio_curve() {
        let fuel = test_fuel();
        let ref_afr = 1.21 * fuel.molecular_afr();
        let t = units::kelvin(298.0);
        let p = units::pressure(1.0, units::ATM);
        let s_l = fuel.laminar_burning_velocity(ref_afr, t, p);
        let turbulence = 5.0 * s_l;
        let expected = fuel
            .turbulence_to_flame_speed_ratio()
            .sample_triangle(turbulence / s_l)
            * s_l;
        let actual = fuel.flame_speed(turbulence, ref_afr, t, p, 0.0, 0.0);
        assert!((actual - expected).abs() < 1e-12);
        assert!(actual > s_l);
    }

    #[test]
    fn rng_is_deterministic_handles_zero_seed_and_stays_in_unit_interval() {
        let mut a = Rng::new(0);
        let mut b = Rng::default();
        let mut c = Rng::new(42);
        let seq_a: Vec<f64> = (0..256).map(|_| a.next_unit()).collect();
        let seq_b: Vec<f64> = (0..256).map(|_| b.next_unit()).collect();
        let seq_c: Vec<f64> = (0..256).map(|_| c.next_unit()).collect();

        assert_eq!(seq_a, seq_b);
        assert_ne!(seq_a, seq_c);
        assert!(seq_a.iter().all(|&v| (0.0..=1.0).contains(&v)));
        assert!(seq_c.iter().all(|&v| (0.0..=1.0).contains(&v)));
    }
}

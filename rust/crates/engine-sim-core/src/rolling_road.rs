//! Opt-in rolling-road extension (not an upstream C++ parity path).
//!
//! The existing vehicle body is a gear-reflected angular coordinate. For a
//! tyre radius r and total ratio g, road speed = omega_virtual * r/g. A roller
//! and driven-wheel inertia can be reflected into that same coordinate without
//! adding solver rows/bodies to the disabled/reference simulation.
use crate::scs::{Constraint, ConstraintForces, Output, RigidBody, SystemState, MAX_BODY_COUNT};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RollingRoadConfig {
    pub roller_radius_m: f64,
    pub roller_inertia_kg_m2: f64,
    /// Sum of the driven wheels' rotational inertias; no fictitious vehicle mass.
    pub driven_wheel_inertia_kg_m2: f64,
    pub maximum_absorber_torque_nm: f64,
    /// Roller surface-speed ramp. This is not a crank-RPM/torque feedback loop.
    pub sweep_acceleration_m_s2: f64,
}
impl Default for RollingRoadConfig {
    fn default() -> Self {
        Self {
            roller_radius_m: 0.3,
            roller_inertia_kg_m2: 60.,
            driven_wheel_inertia_kg_m2: 4.,
            maximum_absorber_torque_nm: 4000.,
            sweep_acceleration_m_s2: 1.,
        }
    }
}
impl RollingRoadConfig {
    pub fn validate(self) -> Result<Self, String> {
        let values = [
            self.roller_radius_m,
            self.roller_inertia_kg_m2,
            self.driven_wheel_inertia_kg_m2,
            self.maximum_absorber_torque_nm,
            self.sweep_acceleration_m_s2,
        ];
        if values.iter().any(|v| !v.is_finite() || *v <= 0.) {
            return Err("rolling-road parameters must be finite and positive".into());
        }
        // Keep reflected inertia and controller limits in a representable domain.
        if !(0.01..=10.).contains(&self.roller_radius_m)
            || !(0.001..=1e6).contains(&self.roller_inertia_kg_m2)
            || !(0.001..=1e5).contains(&self.driven_wheel_inertia_kg_m2)
            || self.maximum_absorber_torque_nm > 1e7
            || self.sweep_acceleration_m_s2 > 100.
        {
            return Err("rolling-road parameters exceed supported bounds".into());
        }
        Ok(self)
    }
    pub fn equivalent_mass(self, tyre_radius: f64) -> f64 {
        self.roller_inertia_kg_m2 / (self.roller_radius_m * self.roller_radius_m)
            + self.driven_wheel_inertia_kg_m2 / (tyre_radius * tyre_radius)
    }
}

/// Frame-averaged measurements, watts except where noted. Crank power is the
/// power delivered at the crank-to-clutch interface, NOT indicated combustion
/// power. Wheel power is at tyre/roller contact, excluding driven-wheel storage.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RoadMeasurement {
    pub seconds: f64,
    pub crank_torque_nm: f64,
    pub crank_power_w: f64,
    pub wheel_power_w: f64,
    pub absorber_power_w: f64,
    pub clutch_heat_w: f64,
    pub wheel_storage_w: f64,
    pub roller_storage_w: f64,
    /// Power balance residual: crank - clutch heat - wheel storage - wheel power.
    pub balance_error_w: f64,
    pub surface_speed_m_s: f64,
    pub target_surface_speed_m_s: f64,
}

#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Meter {
    pub seconds: f64,
    pub crank_torque_impulse: f64,
    pub crank_work: f64,
    pub delivered_work: f64,
    pub absorber_work: f64,
    pub wheel_delta_energy: f64,
    pub roller_delta_energy: f64,
}
impl Meter {
    pub fn reading(self, speed: f64, target: f64) -> RoadMeasurement {
        if self.seconds <= 0. {
            return RoadMeasurement::default();
        }
        let dt = self.seconds;
        let wheel = (self.absorber_work + self.roller_delta_energy) / dt;
        let heat = (self.crank_work - self.delivered_work) / dt;
        RoadMeasurement {
            seconds: dt,
            crank_torque_nm: self.crank_torque_impulse / dt,
            crank_power_w: self.crank_work / dt,
            wheel_power_w: wheel,
            absorber_power_w: self.absorber_work / dt,
            clutch_heat_w: heat,
            wheel_storage_w: self.wheel_delta_energy / dt,
            roller_storage_w: self.roller_delta_energy / dt,
            balance_error_w: (self.delivered_work - self.wheel_delta_energy) / dt - wheel,
            surface_speed_m_s: speed,
            target_surface_speed_m_s: target,
        }
    }
}

pub(crate) struct Session {
    pub saved_drag: Box<dyn Constraint>,
    pub factor: f64,
    pub hold: bool,
}

/// One-sided speed absorber: it may brake a roller running above its target,
/// but cannot motor it to catch up. Target advances independently of measured
/// engine torque. A saturated/underpowered run is visible, not fed back into a
/// collapsing RPM target.
#[derive(Clone, Debug)]
pub(crate) struct Absorber {
    pub body: usize,
    pub factor: f64,
    pub config: RollingRoadConfig,
    pub target_speed: f64,
    pub forces: ConstraintForces,
}
impl Constraint for Absorber {
    fn constraint_count(&self) -> usize {
        1
    }
    fn bodies(&self) -> [i32; MAX_BODY_COUNT] {
        [self.body as i32, -1]
    }
    fn calculate(&mut self, o: &mut Output, state: &SystemState, _: &[RigidBody]) {
        o.j[0][2] = 1.;
        o.ks[0] = 10.;
        o.kd[0] = 1.;
        o.c[0] = 0.;
        let negative = state.v_theta[self.body] < 0.;
        o.v_bias[0] = if negative {
            self.target_speed / self.factor
        } else {
            -self.target_speed / self.factor
        };
        let limit =
            self.config.maximum_absorber_torque_nm * self.factor / self.config.roller_radius_m;
        o.limits[0][0] = if negative { 0. } else { -limit };
        o.limits[0][1] = if negative { limit } else { 0. };
    }
    fn forces(&self) -> &ConstraintForces {
        &self.forces
    }
    fn forces_mut(&mut self) -> &mut ConstraintForces {
        &mut self.forces
    }
    fn as_any(&self) -> &dyn std::any::Any {
        self
    }
    fn as_any_mut(&mut self) -> &mut dyn std::any::Any {
        self
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn absorber_cannot_motor_in_either_direction_or_under_delivered_target() {
        use crate::scs::RigidBodySystem;
        for omega in [-20., 0., 20.] {
            let mut system = RigidBodySystem::new();
            let body = system.add_rigid_body(RigidBody {
                m: 10.,
                i: 10.,
                v_theta: omega,
                ..Default::default()
            });
            system.add_constraint(Box::new(Absorber {
                body,
                factor: 0.1,
                config: RollingRoadConfig::default(),
                target_speed: 10.,
                forces: Default::default(),
            }));
            let before = 0.5 * 10. * omega * omega;
            for _ in 0..20 {
                system.process(0.001, 1, &mut |_| {});
            }
            let after = 0.5 * 10. * system.bodies[body].v_theta.powi(2);
            assert!(
                (after - before).abs() < 1e-10,
                "a brake cannot catch an under-speed roller up to target"
            );
        }
        for omega in [-20., 20.] {
            let mut system = RigidBodySystem::new();
            let body = system.add_rigid_body(RigidBody {
                m: 10.,
                i: 10.,
                v_theta: omega,
                ..Default::default()
            });
            system.add_constraint(Box::new(Absorber {
                body,
                factor: 0.1,
                config: RollingRoadConfig::default(),
                target_speed: 0.,
                forces: Default::default(),
            }));
            let before = 0.5 * 10. * omega * omega;
            system.process(0.001, 1, &mut |_| {});
            let after = 0.5 * 10. * system.bodies[body].v_theta.powi(2);
            assert!(after < before);
        }
    }
    #[test]
    fn validates_configuration_and_reflection_preserves_physical_energy() {
        let c = RollingRoadConfig::default();
        assert!(c.validate().is_ok());
        for bad in [0., -1., f64::NAN, f64::INFINITY] {
            assert!(RollingRoadConfig {
                roller_radius_m: bad,
                ..c
            }
            .validate()
            .is_err());
        }
        let tyre = 0.32;
        let speed = 20.;
        let expected = 0.5 * c.roller_inertia_kg_m2 * (speed / c.roller_radius_m).powi(2)
            + 0.5 * c.driven_wheel_inertia_kg_m2 * (speed / tyre).powi(2);
        for ratio in [14., 8., 4., 2.] {
            let factor = tyre / ratio;
            let energy = 0.5 * c.equivalent_mass(tyre) * factor * factor * (speed / factor).powi(2);
            assert!((energy - expected).abs() < 1e-8);
        }
    }
    #[test]
    fn work_accounting_distinguishes_absorber_storage_and_clutch_heat() {
        let m = Meter {
            seconds: 2.,
            crank_torque_impulse: 200.,
            crank_work: 10000.,
            delivered_work: 9000.,
            absorber_work: 6000.,
            wheel_delta_energy: 1000.,
            roller_delta_energy: 2000.,
        };
        let r = m.reading(10., 12.);
        assert_eq!(r.crank_power_w, 5000.);
        assert_eq!(r.clutch_heat_w, 500.);
        assert_eq!(r.wheel_power_w, 4000.);
        assert_eq!(r.absorber_power_w, 3000.);
        assert_eq!(r.wheel_storage_w, 500.);
        assert_eq!(r.roller_storage_w, 1000.);
        assert_eq!(r.balance_error_w, 0.);
    }
}

use crate::simulator::Simulator;
#[derive(Clone, Copy)]
pub(crate) struct StepSample {
    crank_omega: f64,
    driven_omega: f64,
    factor: f64,
}
impl Simulator {
    /// Opt into the extension without enabling any load. Legacy CLI/goldens do
    /// not call this. Configuration is validated before changing any state.
    pub fn configure_rolling_road(&mut self, config: RollingRoadConfig) -> Result<(), String> {
        let config = config.validate()?;
        if self.road_session.is_some() {
            return Err("disable the rolling road before reconfiguration".into());
        }
        let t = self
            .transmission
            .lock()
            .map_err(|_| "transmission lock poisoned")?;
        if self.engine.crankshafts.is_empty()
            || self.road_drag_constraint >= self.solver.constraints.len()
            || self.transmission_constraint >= self.solver.constraints.len()
            || self.vehicle_mass_body >= self.solver.bodies.len()
            || t.gear_ratios.is_empty()
            || t.gear < -1
            || (t.gear >= 0 && t.gear as usize >= t.gear_ratios.len())
            || !self.vehicle.mass.is_finite()
            || self.vehicle.mass <= 0.
            || !(0.01..=10.).contains(&self.vehicle.tire_radius)
            || !(0.01..=1000.).contains(&self.vehicle.diff_ratio)
            || !self.solver.bodies[self.vehicle_mass_body].i.is_finite()
            || self.solver.bodies[self.vehicle_mass_body].i <= 0.
            || !self.solver.bodies[self.vehicle_mass_body]
                .v_theta
                .is_finite()
            || !self.vehicle.tire_radius.is_finite()
            || self.vehicle.tire_radius <= 0.
            || !self.vehicle.diff_ratio.is_finite()
            || self.vehicle.diff_ratio <= 0.
            || t.gear_ratios.iter().any(|g| {
                !g.is_finite()
                    || *g <= 0.
                    || !(1e-6..=1e3)
                        .contains(&(self.vehicle.tire_radius / (*g * self.vehicle.diff_ratio)))
            })
        {
            return Err(
                "rolling road requires a valid attached vehicle and forward gearbox".into(),
            );
        }
        if self.solver.constraints[self.dyno_constraint]
            .as_any()
            .downcast_ref::<crate::drivetrain::Dynamometer>()
            .is_some_and(|d| d.enabled)
        {
            return Err("disable the crank dynamometer before selecting rolling-road mode".into());
        }
        let mass = config.equivalent_mass(self.vehicle.tire_radius);
        if !mass.is_finite() || mass <= 0. || mass > 1e10 {
            return Err("invalid equivalent roller mass".into());
        }
        drop(t);
        self.road_config = Some(config);
        self.road_meter = Meter::default();
        self.road_error = None;
        Ok(())
    }
    pub fn rolling_road_configured(&self) -> bool {
        self.road_config.is_some()
    }
    pub fn rolling_road_active(&self) -> bool {
        self.road_session.is_some()
    }
    pub fn rolling_road_error(&self) -> Option<&str> {
        self.road_error.as_deref()
    }
    /// Current roller target expressed at the selected gearbox's input coordinate.
    pub fn rolling_road_target_input_speed(&self) -> f64 {
        let Some(s) = &self.road_session else {
            return 0.;
        };
        self.solver.constraints[self.road_drag_constraint]
            .as_any()
            .downcast_ref::<Absorber>()
            .map_or(0., |a| a.target_speed / s.factor)
    }

    pub fn set_rolling_road_enabled(&mut self, enabled: bool) -> Result<(), String> {
        let config = self.road_config.ok_or("rolling road is not configured")?;
        if enabled == self.road_session.is_some() {
            return Ok(());
        }
        let mut t = self
            .transmission
            .lock()
            .map_err(|_| "transmission lock poisoned")?;
        let body = &mut self.solver.bodies[self.vehicle_mass_body];
        if !enabled {
            let session = self.road_session.take().expect("active session");
            let speed = body.v_theta * session.factor;
            body.i = self.vehicle.mass * session.factor * session.factor;
            body.m = self.vehicle.mass;
            body.v_theta = speed / session.factor;
            self.solver.constraints[self.road_drag_constraint] = session.saved_drag;
            t.rolling_road_mass = None;
        } else {
            let ratio = t.gear_ratios[if t.gear >= 0 { t.gear as usize } else { 0 }]
                * self.vehicle.diff_ratio;
            let factor = self.vehicle.tire_radius / ratio;
            // Mounting changes the load, not tyre speed. Setup energy exchange
            // is outside the run meter and is not reported as drivetrain loss.
            let speed = body.v_theta * (body.i / self.vehicle.mass).sqrt();
            let mass = config.equivalent_mass(self.vehicle.tire_radius);
            body.i = mass * factor * factor;
            body.m = mass;
            body.v_theta = speed / factor;
            let absorber = Absorber {
                body: self.vehicle_mass_body,
                factor,
                config,
                target_speed: speed.abs(),
                forces: Default::default(),
            };
            let saved_drag = std::mem::replace(
                &mut self.solver.constraints[self.road_drag_constraint],
                Box::new(absorber),
            );
            self.road_session = Some(Session {
                saved_drag,
                factor,
                hold: self.road_hold,
            });
            t.rolling_road_mass = Some(mass);
        }
        self.road_meter = Meter::default();
        Ok(())
    }
    pub fn set_rolling_road_hold(&mut self, hold: bool) {
        self.road_hold = hold;
        if let Some(session) = self.road_session.as_mut() {
            if hold && !session.hold {
                let speed =
                    self.solver.bodies[self.vehicle_mass_body].v_theta.abs() * session.factor;
                if let Some(a) = self.solver.constraints[self.road_drag_constraint]
                    .as_any_mut()
                    .downcast_mut::<Absorber>()
                {
                    a.target_speed = speed;
                }
            }
            session.hold = hold;
        }
    }
    pub fn measured_surface_speed(&self) -> f64 {
        if let Some(s) = &self.road_session {
            self.solver.bodies[self.vehicle_mass_body].v_theta.abs() * s.factor
        } else {
            self.vehicle.get_speed(&self.solver.bodies)
        }
    }
    pub fn crank_output(&self) -> Option<(f64, f64)> {
        let m = self.road_meter;
        (self.road_config.is_some() && m.seconds > 0.)
            .then(|| (m.crank_torque_impulse / m.seconds, m.crank_work / m.seconds))
    }
    pub fn rolling_road_measurement(&self) -> Option<RoadMeasurement> {
        let s = self.road_session.as_ref()?;
        let a = self.solver.constraints[self.road_drag_constraint]
            .as_any()
            .downcast_ref::<Absorber>()?;
        Some(self.road_meter.reading(
            self.solver.bodies[self.vehicle_mass_body].v_theta.abs() * s.factor,
            a.target_speed,
        ))
    }
    pub(crate) fn road_sync_gear(&mut self) {
        let Some(session) = self.road_session.as_mut() else {
            return;
        };
        let t = self.transmission.lock().unwrap();
        if t.gear < 0 {
            return;
        }
        let factor =
            self.vehicle.tire_radius / (t.gear_ratios[t.gear as usize] * self.vehicle.diff_ratio);
        if session.factor != factor {
            session.factor = factor;
            let a = self.solver.constraints[self.road_drag_constraint]
                .as_any_mut()
                .downcast_mut::<Absorber>()
                .unwrap();
            a.factor = factor;
            a.target_speed = self.solver.bodies[self.vehicle_mass_body].v_theta.abs() * factor;
            self.road_meter = Meter::default();
        }
    }
    pub(crate) fn road_before_step(&mut self, dt: f64) -> Option<StepSample> {
        self.road_config?;
        self.road_sync_gear();
        let mut factor = 0.;
        if let Some(session) = self.road_session.as_mut() {
            let t = self.transmission.lock().unwrap();
            let a = self.solver.constraints[self.road_drag_constraint]
                .as_any_mut()
                .downcast_mut::<Absorber>()
                .unwrap();
            if t.gear >= 0 {
                if !session.hold && t.clutch_pressure >= 0.95 {
                    a.target_speed += a.config.sweep_acceleration_m_s2 * dt;
                }
            }
            factor = session.factor;
        }
        Some(StepSample {
            crank_omega: self.solver.bodies[self.engine.crankshafts[0].body.get()].v_theta,
            driven_omega: self.solver.bodies[self.vehicle_mass_body].v_theta,
            factor,
        })
    }
    pub(crate) fn road_after_step(&mut self, s: StepSample, dt: f64) {
        let crank = self.solver.bodies[self.engine.crankshafts[0].body.get()].v_theta;
        let driven = self.solver.bodies[self.vehicle_mass_body].v_theta;
        let forces = self.solver.constraints[self.transmission_constraint].forces();
        let crank_t = forces.f_t[0][0];
        let driven_t = forces.f_t[0][1];
        let wc = 0.5 * (s.crank_omega + crank);
        let wv = 0.5 * (s.driven_omega + driven);
        let m = &mut self.road_meter;
        m.seconds += dt;
        m.crank_torque_impulse += -crank_t * wc.signum() * dt;
        m.crank_work += -crank_t * wc * dt;
        m.delivered_work += driven_t * wv * dt;
        if let Some(config) = self.road_config.filter(|_| self.road_session.is_some()) {
            let brake = self.solver.constraints[self.road_drag_constraint]
                .forces()
                .f_t[0][0];
            m.absorber_work += -brake * wv * dt;
            let delta =
                0.5 * (driven * driven - s.driven_omega * s.driven_omega) * s.factor * s.factor;
            let r_tire = self.vehicle.tire_radius;
            let r_roll = config.roller_radius_m;
            m.wheel_delta_energy += delta * config.driven_wheel_inertia_kg_m2 / (r_tire * r_tire);
            m.roller_delta_energy += delta * config.roller_inertia_kg_m2 / (r_roll * r_roll);
        }
    }
}

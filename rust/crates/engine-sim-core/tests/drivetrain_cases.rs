//! The drivetrain table: the formulas driven directly, case by case.
//!
//! `DRIVE` proves that a script's vehicle and transmission are *wired* to the
//! engine it publishes. It cannot show that the formulas inside them are right:
//! a script only ever reaches one mass, one ratio set, one throttle and one sign
//! of every velocity, and the corners -- a gear out of range, a locked clutch at
//! zero pressure, the dynamometer held at both ends, the starter disconnected --
//! are exactly the ones a drive never visits.
//!
//! So this is a table instead. Every value below is computed by the port's
//! classes and by the original's (`tools/parity/drivetrain_reference.cpp`), and
//! the two are compared bit for bit by `tools/parity/run_drivetrain_parity.sh`.
//! The result is recorded as a fixture, so the same table also runs inside
//! `cargo test` (`tests/drivetrain_parity.rs`) on a machine with no `g++`.
//!
//! Every input is an exact binary fraction built from integers -- `250 + 5k`,
//! `0.25 * (1 + k)`, `(k - 20) * 0.75` -- so the two languages cannot disagree
//! about what they were asked before the formulas are even reached.

#![allow(dead_code)]

use engine_sim_core::drivetrain::{
    Dynamometer, Governor, GovernorParameters, StarterMotor, Transmission, Vehicle,
    VehicleDragConstraint,
};
use engine_sim_core::parts::{Throttle, ThrottleConditions};
use engine_sim_core::scs::{Constraint, Output, RigidBody, RigidBodySystem, SystemState};
use std::sync::Arc;

const GEARS: [f64; 5] = [3.0, 2.25, 1.5, 1.0, 0.75];
const MAX_CLUTCH_TORQUE: f64 = 1356.0;
const DT: f64 = 1.0 / 128.0;

fn emit(out: &mut Vec<String>, group: &str, k: usize, field: &str, value: f64) {
    out.push(format!(
        "{},{:04},{},{:016x}",
        group,
        k,
        field,
        value.to_bits()
    ));
}

fn rotating(inertia: f64, v_theta: f64) -> RigidBody {
    RigidBody {
        i: inertia,
        v_theta,
        ..Default::default()
    }
}

// The table's inputs. Keep these in step with `drivetrain_reference.cpp`.
fn mass(k: usize) -> f64 {
    250.0 + 5.0 * (k % 40) as f64
}

fn inertia(k: usize) -> f64 {
    0.25 * (1 + k % 17) as f64
}

fn spin(k: usize) -> f64 {
    ((k % 41) as f64 - 20.0) * 0.75
}

/// Build a `SystemState` from `bodies`. `Dynamometer::calculate` reads
/// `bodies[body].v_theta` directly (matching the original's
/// `m_bodies[0]->v_theta`), so `state` and `bodies` agree here and across
/// multi-stepped solver trajectories.
fn state_from(bodies: &[RigidBody]) -> SystemState {
    let mut state = SystemState::default();
    state.v_theta = bodies.iter().map(|body| body.v_theta).collect();
    state
}

fn car(mass: f64) -> Vehicle {
    Vehicle::new(mass, 0.34, 2.5, 3.25, 0.5, 15.0)
}

/// Every case, in the order both sides walk them.
pub fn lines() -> Vec<String> {
    let mut out = Vec::new();

    // 1. `Vehicle::getSpeed` -- kinetic energy in the rotating mass, back out as
    //    a road speed. 200 cases across mass, inertia and both signs of spin.
    for k in 0..200 {
        let vehicle = car(mass(k));
        vehicle.add_to_system(0);
        let bodies = [rotating(inertia(k), spin(k))];
        emit(&mut out, "speed", k, "value", vehicle.get_speed(&bodies));
    }

    // 2. `Vehicle::linearForceToVirtualTorque` -- the same ratio the other way.
    for k in 0..200 {
        let vehicle = car(mass(k));
        vehicle.add_to_system(0);
        let bodies = [rotating(inertia(k), spin(k))];
        let force = ((k % 37) as f64 - 18.0) * 25.0;
        emit(
            &mut out,
            "force",
            k,
            "value",
            vehicle.linear_force_to_virtual_torque(force, &bodies),
        );
    }

    // 3. `Vehicle::update` -- distance is an accumulation, so it is three steps
    //    of the same speed rather than a snapshot.
    for k in 0..100 {
        let vehicle = car(mass(k));
        vehicle.add_to_system(0);
        let bodies = [rotating(inertia(k), spin(k))];
        for _ in 0..3 {
            vehicle.update(DT, &bodies);
        }
        emit(
            &mut out,
            "distance",
            k,
            "value",
            vehicle.get_travelled_distance(),
        );
    }

    // 4. `Transmission::changeGear` -- the energy-conserving inertia rescale. The
    //    gear sweeps -2 ..= 5, so it covers both guards (`< -1`, `>= count`), the
    //    neutral case that changes nothing, five real ratios, and spin of both
    //    signs, which is where the `new_v_theta` branch is.
    for k in 0..200 {
        let vehicle = Arc::new(car(mass(k)));
        let mut transmission = Transmission::new(GEARS.to_vec(), MAX_CLUTCH_TORQUE);
        transmission.add_to_system(0, 1, vehicle);

        let mut bodies = [RigidBody::default(), rotating(inertia(k), spin(k))];
        let gear = (k % 8) as i32 - 2;
        transmission.change_gear(gear, &mut bodies);

        emit(&mut out, "gear", k, "i", bodies[1].i);
        emit(&mut out, "gear", k, "v_theta", bodies[1].v_theta);
        emit(&mut out, "gear", k, "m", bodies[1].m);
        emit(&mut out, "gear", k, "p_x", bodies[1].p_x);
        emit(&mut out, "gear", k, "gear", transmission.gear as f64);
    }

    // 5. `Transmission::update` and the clutch constraint it feeds -- the torque
    //    window, from pressure zero (locked) to pressure beyond wide open.
    for k in 0..100 {
        let vehicle = Arc::new(car(mass(k)));
        let mut transmission = Transmission::new(GEARS.to_vec(), MAX_CLUTCH_TORQUE);
        transmission.add_to_system(0, 1, vehicle);

        // Through `changeGear`, not the field: it is the only way in, and its
        // guard is part of what the table is for (a gear of 5 leaves it neutral).
        let mut bodies = [rotating(inertia(k), spin(k)), rotating(inertia(k), spin(k))];
        transmission.change_gear((k % 7) as i32 - 1, &mut bodies);
        transmission.clutch_pressure = (k % 11) as f64 / 4.0;
        transmission.update(DT);

        let mut output = Output::default();
        Constraint::calculate(
            &mut transmission,
            &mut output,
            &SystemState::default(),
            &bodies,
        );

        emit(&mut out, "clutch", k, "min", output.limits[0][0]);
        emit(&mut out, "clutch", k, "max", output.limits[0][1]);
        emit(&mut out, "clutch", k, "c", output.c[0]);
        emit(&mut out, "clutch", k, "j2", output.j[0][2]);
    }

    // 6. `Dynamometer::calculate` -- enabled, held and the sign of the crank,
    //    which is the pair of branches that swap the min and max torque.
    for k in 0..64 {
        let mut dyno = Dynamometer {
            body: 0,
            rotation_speed: ((k >> 3) % 3) as f64 * 100.0 - 100.0,
            enabled: k & 1 != 0,
            hold: (k >> 1) & 1 != 0,
            ..Default::default()
        };

        let bodies = [rotating(inertia(k), spin(k))];
        let state = state_from(&bodies);
        let mut output = Output::default();
        Constraint::calculate(&mut dyno, &mut output, &state, &bodies);

        emit(&mut out, "dyno", k, "v_bias", output.v_bias[0]);
        emit(&mut out, "dyno", k, "limit0", output.limits[0][0]);
        emit(&mut out, "dyno", k, "limit1", output.limits[0][1]);
        emit(&mut out, "dyno", k, "c", output.c[0]);
        emit(&mut out, "dyno", k, "j2", output.j[0][2]);
        emit(&mut out, "dyno", k, "ks", output.ks[0]);
    }

    // 7. `Dynamometer::getTorque` -- the sign rule over the solved constraint
    //    force, at rest and either side of it.
    for k in 0..16 {
        let mut dyno = Dynamometer::default();
        dyno.body = 0;
        dyno.forces.f_t[0][0] = ((k % 5) as f64 - 2.0) * 10.0;

        let bodies = [rotating(inertia(k), ((k % 3) as f64 - 1.0) * 50.0)];
        emit(
            &mut out,
            "dyno_torque",
            k,
            "value",
            dyno.get_torque(&bodies),
        );
    }

    // 8. `StarterMotor::calculate` -- one second of cranking on both sides of
    //    zero, engaged and not, including its own default speed.
    for k in 0..32 {
        let mut starter = StarterMotor {
            body: 0,
            enabled: k & 1 != 0,
            ..Default::default()
        };
        match (k >> 1) % 3 {
            1 => starter.rotation_speed = 100.0,
            2 => starter.rotation_speed = -100.0,
            _ => {}
        }

        let bodies = [rotating(inertia(k), spin(k))];
        let mut output = Output::default();
        Constraint::calculate(&mut starter, &mut output, &SystemState::default(), &bodies);

        emit(&mut out, "starter", k, "v_bias", output.v_bias[0]);
        emit(&mut out, "starter", k, "limit0", output.limits[0][0]);
        emit(&mut out, "starter", k, "limit1", output.limits[0][1]);
    }

    // 9. `VehicleDragConstraint::calculate` -- the one drivetrain formula that
    //    carries a physical constant (the air density it builds out of the molar
    //    mass, one atmosphere and 25 °C), so a wrong constant shows up here.
    for k in 0..100 {
        let vehicle = Arc::new(car(mass(k)));
        vehicle.add_to_system(1);

        let mut drag = VehicleDragConstraint::new(1, vehicle);
        let bodies = [RigidBody::default(), rotating(inertia(k), spin(k))];
        let mut output = Output::default();
        Constraint::calculate(&mut drag, &mut output, &SystemState::default(), &bodies);

        emit(&mut out, "drag", k, "limit0", output.limits[0][0]);
        emit(&mut out, "drag", k, "limit1", output.limits[0][1]);
        emit(&mut out, "drag", k, "v_bias", output.v_bias[0]);
    }

    // 10. `Governor::setSpeedControl` and `Governor::update` -- the 0.5 * min_speed
    //     stall reset, velocity clamp, throttle clamp, and gamma shaping.
    for k in 0..64 {
        let gamma = match k % 3 {
            0 => 0.25,
            1 => 1.0,
            _ => 2.0,
        };
        let mut governor = Governor::new(GovernorParameters {
            min_speed: 128.0,
            max_speed: 384.0,
            min_velocity: -4.0,
            max_velocity: 4.0,
            k_s: 1.0 / 1024.0,
            k_d: 192.0,
            gamma,
        });
        let s = (k % 9) as f64 / 8.0;
        governor.set_speed_control(s);

        let base_speed = ((k / 9) % 8) as f64 * 64.0 - 32.0;
        for step in 0..4 {
            let speed = (base_speed + step as f64 * 16.0).abs();
            let throttle = governor
                .update(DT, &ThrottleConditions { speed })
                .unwrap_or(0.0);
            emit(&mut out, "governor", k * 4 + step, "throttle", throttle);
            emit(
                &mut out,
                "governor",
                k * 4 + step,
                "velocity",
                governor.velocity,
            );
            emit(
                &mut out,
                "governor",
                k * 4 + step,
                "current_throttle",
                governor.current_throttle,
            );
        }
    }

    // 11. Stepped two-body clutch + gear shift + vehicle drag trajectory.
    //     Engages the clutch gradually in 1st gear, shifts under load to 2nd and
    //     3rd gear (testing energy-conserving inertia rescaling mid-run), then
    //     releases to neutral so the drag constraint decelerates the vehicle.
    {
        let vehicle = Arc::new(car(1000.0));
        let mut sys = RigidBodySystem::new();
        let crank = sys.add_rigid_body(RigidBody {
            m: 1.0,
            i: 0.5,
            v_theta: -150.0,
            ..Default::default()
        });
        let rot = sys.add_rigid_body(RigidBody {
            m: 1.0,
            i: 1.0,
            v_theta: 0.0,
            ..Default::default()
        });
        vehicle.add_to_system(rot);

        let mut transmission = Transmission::new(GEARS.to_vec(), MAX_CLUTCH_TORQUE);
        transmission.add_to_system(crank, rot, vehicle.clone());
        transmission.change_gear(0, &mut sys.bodies);
        sys.add_constraint(Box::new(transmission));
        let tx_idx = 0;

        sys.add_constraint(Box::new(VehicleDragConstraint::new(rot, vehicle.clone())));

        for step in 0..64 {
            {
                let tx = sys.constraints[tx_idx]
                    .as_any_mut()
                    .downcast_mut::<Transmission>()
                    .unwrap();
                match step {
                    0..=15 => tx.clutch_pressure = (step + 1) as f64 / 16.0,
                    16 => tx.change_gear(1, &mut sys.bodies),
                    32 => tx.change_gear(2, &mut sys.bodies),
                    48 => tx.change_gear(-1, &mut sys.bodies),
                    _ => {}
                }
                tx.update(DT);
            }

            sys.process(DT, 1, &mut |state| {
                state.t[crank] += -40.0;
            });
            vehicle.update(DT, &sys.bodies);

            let clutch_ft = sys.constraints[tx_idx].forces().f_t[0][0];
            emit(
                &mut out,
                "clutch_traj",
                step,
                "crank_v_theta",
                sys.bodies[crank].v_theta,
            );
            emit(
                &mut out,
                "clutch_traj",
                step,
                "rot_v_theta",
                sys.bodies[rot].v_theta,
            );
            emit(
                &mut out,
                "clutch_traj",
                step,
                "vehicle_speed",
                vehicle.get_speed(&sys.bodies),
            );
            emit(
                &mut out,
                "clutch_traj",
                step,
                "distance",
                vehicle.get_travelled_distance(),
            );
            emit(&mut out, "clutch_traj", step, "clutch_ft", clutch_ft);
        }
    }

    // 12. Stepped crank + dynamometer trajectory with `steps = 4` crossing zero.
    //     Multi-substep `process(DT, 4)` holds `bodies[0].v_theta` steady across
    //     sub-steps while `state.v_theta[0]` advances, exercising the `bodies` vs
    //     `state` rule in `Dynamometer::calculate` for both `hold = false/true`
    //     and intra-step zero crossings (scenario 2).
    for scenario in 0..3 {
        let hold = scenario >= 1;
        let initial_v_theta = match scenario {
            0 => 120.0,
            1 => -120.0,
            _ => -10.0,
        };
        let driving_torque = match scenario {
            0 => -250.0,
            1 => 250.0,
            _ => 2000.0,
        };

        let mut sys = RigidBodySystem::new();
        let crank = sys.add_rigid_body(RigidBody {
            m: 1.0,
            i: 0.5,
            v_theta: initial_v_theta,
            ..Default::default()
        });
        let mut dyno = Dynamometer {
            body: crank as i32,
            rotation_speed: 80.0,
            enabled: true,
            hold,
            max_torque: if scenario == 2 {
                100.0
            } else {
                Dynamometer::default().max_torque
            },
            ..Default::default()
        };
        dyno.connect_crankshaft(crank);
        sys.add_constraint(Box::new(dyno));

        for step in 0..24 {
            sys.process(DT, 4, &mut |state| {
                state.t[crank] += driving_torque;
            });

            let dyno_torque = sys.constraints[0].output_torque(&sys.bodies);
            let ft = sys.constraints[0].forces().f_t[0][0];
            let k = scenario * 24 + step;
            emit(
                &mut out,
                "dyno_traj",
                k,
                "v_theta",
                sys.bodies[crank].v_theta,
            );
            emit(&mut out, "dyno_traj", k, "dyno_torque", dyno_torque);
            emit(&mut out, "dyno_traj", k, "ft", ft);
        }
    }

    out
}

#[test]
fn the_table_is_the_size_the_plan_asks_for() {
    let cases: std::collections::BTreeSet<&str> = lines()
        .iter()
        .map(|line| {
            let fields: Vec<&str> = line.split(',').collect();
            Box::leak(format!("{},{}", fields[0], fields[1]).into_boxed_str()) as &str
        })
        .collect();

    assert!(
        cases.len() >= 1000,
        "the plan asks for at least a thousand cases, this table has {}",
        cases.len()
    );
}

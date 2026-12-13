// Reference implementation half of the drivetrain parity check.
//
// Drives the *original* `Vehicle`, `Transmission`, `ClutchConstraint`,
// `Dynamometer`, `StarterMotor` and `VehicleDragConstraint` through the table in
// `crates/engine-sim-core/tests/drivetrain_cases.rs`, and prints
//
//     <group>,<case>,<field>,<16 hex digits of the f64 bit pattern>
//
// one line per value. `examples/drivetrain_dump.rs` prints the same lines from
// the port; `run_drivetrain_parity.sh` compares them and records the fixture.
//
// `DRIVE` only ever reaches one mass, one ratio set and one sign of every
// velocity. This reaches the corners instead: a gear out of range on both ends,
// neutral, a clutch at zero pressure, the dynamometer held at both ends of the
// crank, the starter disconnected, and the drag constraint at rest.
//
// Two things need the trick the rest of the harnesses use: `Vehicle` keeps the
// body it measures behind a protected member and `Transmission` cannot be given
// a vehicle without an `Engine`, so both are subclassed. Everything else is
// driven through its public interface.

#include "transmission.h"
#include "vehicle.h"
#include "vehicle_drag_constraint.h"
#include "dynamometer.h"
#include "starter_motor.h"
#include "governor.h"
#include "engine.h"

#include "scs.h"
#include "optimized_nsv_rigid_body_system.h"
#include "gauss_seidel_sle_solver.h"

#include <cstdio>
#include <cstring>

namespace {

const double kGears[5] = { 3.0, 2.25, 1.5, 1.0, 0.75 };
const double kMaxClutchTorque = 1356.0;
const double kDt = 1.0 / 128.0;

void emit(const char *group, int k, const char *field, double value) {
    unsigned long long bits = 0;
    std::memcpy(&bits, &value, sizeof(bits));
    std::printf("%s,%04d,%s,%016llx\n", group, k, field, bits);
}

// -- the table's inputs; keep in step with `tests/drivetrain_cases.rs` ---------

double mass(int k) { return 250.0 + 5.0 * (k % 40); }
double inertia(int k) { return 0.25 * (1 + k % 17); }
double spin(int k) { return ((k % 41) - 20.0) * 0.75; }

atg_scs::RigidBody rotating(double I, double v_theta) {
    atg_scs::RigidBody body;
    body.v_theta = v_theta;
    body.I = I;
    return body;
}

Vehicle car(double mass) {
    Vehicle vehicle;
    Vehicle::Parameters parameters;
    parameters.mass = mass;
    parameters.dragCoefficient = 0.34;
    parameters.crossSectionArea = 2.5;
    parameters.diffRatio = 3.25;
    parameters.tireRadius = 0.5;
    parameters.rollingResistance = 15.0;
    vehicle.initialize(parameters);
    return vehicle;
}

/// `Vehicle::addToSystem` wants a system it never reads; `Transmission` cannot be
/// attached to a vehicle without an engine, so its protected pair is set here.
class HarnessTransmission : public Transmission {
    public:
        void attach(Vehicle *vehicle, atg_scs::RigidBody *rotatingMass) {
            m_vehicle = vehicle;
            m_rotatingMass = rotatingMass;
        }

        atg_scs::ClutchConstraint *clutch() { return &m_clutchConstraint; }
};

class HarnessGovernorEngine : public Engine {
    public:
        double speed = 0.0;
        double lastThrottle = 0.0;

        virtual double getSpeed() const override { return speed; }
        virtual void setThrottle(double throttle) override { lastThrottle = throttle; }
};

class TorqueGenerator : public atg_scs::ForceGenerator {
    public:
        int bodyIndex = 0;
        double torque = 0.0;

        virtual void apply(atg_scs::SystemState *system) override {
            system->t[bodyIndex] += torque;
        }
};

} // namespace

int main() {
    atg_scs::SystemState state;
    atg_scs::Constraint::Output output;

    // 1. `Vehicle::getSpeed`
    for (int k = 0; k < 200; ++k) {
        Vehicle vehicle = car(mass(k));
        atg_scs::RigidBody body = rotating(inertia(k), spin(k));
        vehicle.addToSystem(nullptr, &body);
        emit("speed", k, "value", vehicle.getSpeed());
    }

    // 2. `Vehicle::linearForceToVirtualTorque`
    for (int k = 0; k < 200; ++k) {
        Vehicle vehicle = car(mass(k));
        atg_scs::RigidBody body = rotating(inertia(k), spin(k));
        vehicle.addToSystem(nullptr, &body);
        const double force = ((k % 37) - 18.0) * 25.0;
        emit("force", k, "value", vehicle.linearForceToVirtualTorque(force));
    }

    // 3. `Vehicle::update`, three steps
    for (int k = 0; k < 100; ++k) {
        Vehicle vehicle = car(mass(k));
        atg_scs::RigidBody body = rotating(inertia(k), spin(k));
        vehicle.addToSystem(nullptr, &body);
        for (int i = 0; i < 3; ++i) {
            vehicle.update(kDt);
        }
        emit("distance", k, "value", vehicle.getTravelledDistance());
    }

    // 4. `Transmission::changeGear`
    for (int k = 0; k < 200; ++k) {
        Vehicle vehicle = car(mass(k));
        atg_scs::RigidBody bodies[2];
        bodies[1] = rotating(inertia(k), spin(k));

        HarnessTransmission transmission;
        Transmission::Parameters parameters;
        parameters.GearCount = 5;
        parameters.GearRatios = kGears;
        parameters.MaxClutchTorque = kMaxClutchTorque;
        transmission.initialize(parameters);
        transmission.attach(&vehicle, &bodies[1]);

        const int gear = (k % 8) - 2;
        transmission.changeGear(gear);

        emit("gear", k, "i", bodies[1].I);
        emit("gear", k, "v_theta", bodies[1].v_theta);
        emit("gear", k, "m", bodies[1].m);
        emit("gear", k, "p_x", bodies[1].p_x);
        emit("gear", k, "gear", (double)transmission.getGear());
    }

    // 5. `Transmission::update` and the clutch constraint's window
    for (int k = 0; k < 100; ++k) {
        Vehicle vehicle = car(mass(k));
        atg_scs::RigidBody bodies[2];
        bodies[0] = rotating(inertia(k), spin(k));
        bodies[1] = rotating(inertia(k), spin(k));

        HarnessTransmission transmission;
        Transmission::Parameters parameters;
        parameters.GearCount = 5;
        parameters.GearRatios = kGears;
        parameters.MaxClutchTorque = kMaxClutchTorque;
        transmission.initialize(parameters);
        transmission.attach(&vehicle, &bodies[1]);
        transmission.changeGear((k % 7) - 1);
        transmission.setClutchPressure((k % 11) / 4.0);
        transmission.update(kDt);

        std::memset(&output, 0, sizeof(output));
        transmission.clutch()->setBody1(&bodies[0]);
        transmission.clutch()->setBody2(&bodies[1]);
        transmission.clutch()->calculate(&output, &state);

        emit("clutch", k, "min", output.limits[0][0]);
        emit("clutch", k, "max", output.limits[0][1]);
        emit("clutch", k, "c", output.C[0]);
        emit("clutch", k, "j2", output.J[0][2]);
    }

    // 6. `Dynamometer::calculate`
    for (int k = 0; k < 64; ++k) {
        atg_scs::RigidBody body = rotating(inertia(k), spin(k));

        Dynamometer dyno;
        dyno.m_bodies[0] = &body;
        dyno.m_rotationSpeed = ((k >> 3) % 3) * 100.0 - 100.0;
        dyno.m_enabled = (k & 1) != 0;
        dyno.m_hold = ((k >> 1) & 1) != 0;

        std::memset(&output, 0, sizeof(output));
        dyno.calculate(&output, &state);

        emit("dyno", k, "v_bias", output.v_bias[0]);
        emit("dyno", k, "limit0", output.limits[0][0]);
        emit("dyno", k, "limit1", output.limits[0][1]);
        emit("dyno", k, "c", output.C[0]);
        emit("dyno", k, "j2", output.J[0][2]);
        emit("dyno", k, "ks", output.ks[0]);
    }

    // 7. `Dynamometer::getTorque`
    for (int k = 0; k < 16; ++k) {
        atg_scs::RigidBody body = rotating(inertia(k), ((k % 3) - 1.0) * 50.0);

        Dynamometer dyno;
        dyno.m_bodies[0] = &body;
        dyno.F_t[0][0] = ((k % 5) - 2.0) * 10.0;

        emit("dyno_torque", k, "value", dyno.getTorque());
    }

    // 8. `StarterMotor::calculate`
    for (int k = 0; k < 32; ++k) {
        atg_scs::RigidBody body = rotating(inertia(k), spin(k));

        StarterMotor starter;
        starter.m_bodies[0] = &body;
        starter.m_enabled = (k & 1) != 0;
        switch ((k >> 1) % 3) {
            case 1: starter.m_rotationSpeed = 100.0; break;
            case 2: starter.m_rotationSpeed = -100.0; break;
            default: break;
        }

        std::memset(&output, 0, sizeof(output));
        starter.calculate(&output, &state);

        emit("starter", k, "v_bias", output.v_bias[0]);
        emit("starter", k, "limit0", output.limits[0][0]);
        emit("starter", k, "limit1", output.limits[0][1]);
    }

    // 9. `VehicleDragConstraint::calculate`
    for (int k = 0; k < 100; ++k) {
        Vehicle vehicle = car(mass(k));
        atg_scs::RigidBody bodies[2];
        bodies[1] = rotating(inertia(k), spin(k));
        vehicle.addToSystem(nullptr, &bodies[1]);

        VehicleDragConstraint drag;
        drag.initialize(&bodies[1], &vehicle);

        std::memset(&output, 0, sizeof(output));
        drag.calculate(&output, &state);

        emit("drag", k, "limit0", output.limits[0][0]);
        emit("drag", k, "limit1", output.limits[0][1]);
        emit("drag", k, "v_bias", output.v_bias[0]);
    }

    // 10. `Governor::setSpeedControl` and `Governor::update`
    for (int k = 0; k < 64; ++k) {
        const double gamma = (k % 3 == 0) ? 0.25 : ((k % 3 == 1) ? 1.0 : 2.0);
        Governor::Parameters params;
        params.minSpeed = 128.0;
        params.maxSpeed = 384.0;
        params.minVelocity = -4.0;
        params.maxVelocity = 4.0;
        params.k_s = 1.0 / 1024.0;
        params.k_d = 192.0;
        params.gamma = gamma;

        struct ExposedGovernor : public Governor {
            double vel() const { return m_velocity; }
            double cur() const { return m_currentThrottle; }
        } governor;
        governor.initialize(params);
        const double s = (double)(k % 9) / 8.0;
        governor.setSpeedControl(s);

        HarnessGovernorEngine fakeEngine;
        const double baseSpeed = (double)((k / 9) % 8) * 64.0 - 32.0;
        for (int step = 0; step < 4; ++step) {
            fakeEngine.speed = std::abs(baseSpeed + (double)step * 16.0);
            governor.update(kDt, &fakeEngine);
            emit("governor", k * 4 + step, "throttle", fakeEngine.lastThrottle);
            emit("governor", k * 4 + step, "velocity", governor.vel());
            emit("governor", k * 4 + step, "current_throttle", governor.cur());
        }
    }

    // 11. Stepped two-body clutch + gear shift + vehicle drag trajectory.
    {
        Vehicle vehicle = car(1000.0);
        atg_scs::RigidBody crank;
        crank.m = 1.0;
        crank.I = 0.5;
        crank.v_theta = -150.0;

        atg_scs::RigidBody rot;
        rot.m = 1.0;
        rot.I = 1.0;
        rot.v_theta = 0.0;

        atg_scs::OptimizedNsvRigidBodySystem sys;
        atg_scs::GaussSeidelSleSolver sle;
        sys.initialize(&sle);
        sys.addRigidBody(&crank);
        sys.addRigidBody(&rot);

        vehicle.addToSystem(&sys, &rot);

        HarnessTransmission transmission;
        Transmission::Parameters parameters;
        parameters.GearCount = 5;
        parameters.GearRatios = kGears;
        parameters.MaxClutchTorque = kMaxClutchTorque;
        transmission.initialize(parameters);
        transmission.attach(&vehicle, &rot);
        transmission.clutch()->setBody1(&crank);
        transmission.clutch()->setBody2(&rot);
        transmission.changeGear(0);
        sys.addConstraint(transmission.clutch());

        VehicleDragConstraint drag;
        drag.initialize(&rot, &vehicle);
        sys.addConstraint(&drag);

        TorqueGenerator drive;
        drive.bodyIndex = 0;
        drive.torque = -40.0;
        sys.addForceGenerator(&drive);

        for (int step = 0; step < 64; ++step) {
            if (step < 16) {
                transmission.setClutchPressure((double)(step + 1) / 16.0);
            }
            else if (step == 16) {
                transmission.changeGear(1);
            }
            else if (step == 32) {
                transmission.changeGear(2);
            }
            else if (step == 48) {
                transmission.changeGear(-1);
            }
            transmission.update(kDt);

            sys.process(kDt, 1);
            vehicle.update(kDt);

            emit("clutch_traj", step, "crank_v_theta", crank.v_theta);
            emit("clutch_traj", step, "rot_v_theta", rot.v_theta);
            emit("clutch_traj", step, "vehicle_speed", vehicle.getSpeed());
            emit("clutch_traj", step, "distance", vehicle.getTravelledDistance());
            emit("clutch_traj", step, "clutch_ft", transmission.clutch()->F_t[0][0]);
        }
    }

    // 12. Stepped crank + dynamometer trajectory with `steps = 4` crossing zero.
    for (int scenario = 0; scenario < 3; ++scenario) {
        const bool hold = (scenario >= 1);
        const double initialVTheta =
            (scenario == 0) ? 120.0 : ((scenario == 1) ? -120.0 : -10.0);
        const double drivingTorque =
            (scenario == 0) ? -250.0 : ((scenario == 1) ? 250.0 : 2000.0);

        atg_scs::RigidBody crank;
        crank.m = 1.0;
        crank.I = 0.5;
        crank.v_theta = initialVTheta;

        atg_scs::OptimizedNsvRigidBodySystem sys;
        atg_scs::GaussSeidelSleSolver sle;
        sys.initialize(&sle);
        sys.addRigidBody(&crank);

        Dynamometer dyno;
        dyno.m_bodies[0] = &crank;
        dyno.m_rotationSpeed = 80.0;
        dyno.m_enabled = true;
        dyno.m_hold = hold;
        if (scenario == 2) {
            dyno.m_maxTorque = 100.0;
        }
        sys.addConstraint(&dyno);

        TorqueGenerator drive;
        drive.bodyIndex = 0;
        drive.torque = drivingTorque;
        sys.addForceGenerator(&drive);

        for (int step = 0; step < 24; ++step) {
            sys.process(kDt, 4);

            const int k = scenario * 24 + step;
            emit("dyno_traj", k, "v_theta", crank.v_theta);
            emit("dyno_traj", k, "dyno_torque", dyno.getTorque());
            emit("dyno_traj", k, "ft", dyno.F_t[0][0]);
        }
    }

    return 0;
}

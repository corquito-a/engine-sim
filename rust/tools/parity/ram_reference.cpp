// Independent C++ reference for gas_system.rs gas_velocity_produces_ram_effect.
#include "gas_system.h"
#include "units.h"
#include "constants.h"
#include <cmath>
#include <cstdio>
#include <cstring>

int main() {
    const double cylinderArea = constants::pi * (2.0 * units::inch) * (2.0 * units::inch);
    const double runnerArea = constants::pi * (0.5 * units::inch) * (0.5 * units::inch);
    const GasSystem::Mix mix{};
    GasSystem cylinder, runner, atmosphere;
    cylinder.initialize(units::atm, 118.0 * units::cc, units::celcius(25.0), mix);
    cylinder.setGeometry(10.0 * units::cm, units::cm, 1.0, 0.0);
    runner.initialize(units::atm, 320.0 * units::cc, units::celcius(25.0), mix);
    runner.setGeometry(5.0 * units::inch, std::sqrt(runnerArea), 1.0, 0.0);
    atmosphere.initialize(units::atm, 10000.0 * units::m3, units::celcius(25.0), mix);
    GasSystem::FlowParameters params;
    params.dt = 1.0 / (16.0 * 4000.0);
    params.direction_x = 1.0;
    params.direction_y = 0.0;
    const double speed = 3000.0, stroke = 4.0 * units::inch;
    double max_n = 0.0, max_n_angle = 0.0, max_v = 0.0, max_v_angle = 0.0;
    for (int i = 1; i <= 10000; ++i) {
        const double t = i * params.dt;
        const double height = 0.25 * units::inch + stroke / 2.0
            + (stroke / 2.0) * -std::cos(2.0 * constants::pi * (t * (speed / 60.0)));
        cylinder.setVolume(height * cylinderArea);
        if (i == 1) cylinder.changePressure(units::atm - cylinder.pressure());
        params.system_0 = &runner;
        params.system_1 = &cylinder;
        params.crossSectionArea_0 = runnerArea;
        params.crossSectionArea_1 = cylinderArea;
        params.k_flow = GasSystem::k_28inH2O(230.0);
        GasSystem::flow(params);
        params.system_0 = &atmosphere;
        params.system_1 = &runner;
        params.crossSectionArea_0 = 1000.0;
        params.crossSectionArea_1 = cylinderArea;
        params.k_flow = GasSystem::k_carb(500.0);
        GasSystem::flow(params);
        cylinder.updateVelocity(params.dt, 1.0);
        runner.updateVelocity(params.dt, 0.1);
        cylinder.dissipateExcessVelocity();
        runner.dissipateExcessVelocity();
        const double angle = 360.0 * (t * (speed / 60.0));
        if (cylinder.n() > max_n) { max_n = cylinder.n(); max_n_angle = angle; }
        if (cylinder.volume() > max_v) { max_v = cylinder.volume(); max_v_angle = angle; }
    }
    unsigned long long bits;
    std::memcpy(&bits, &max_n, sizeof(bits));
    std::printf("%.17g %016llx %.17g %.17g\n", max_n, bits, max_n_angle, max_v_angle);
}

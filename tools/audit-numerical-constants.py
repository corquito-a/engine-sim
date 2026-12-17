#!/usr/bin/env python3
"""Read-only, standard-library numerical audit. Run from any working directory.

This reports discrepancies; it deliberately does not bless legacy values as correct,
modify production code, or substitute for engine/audio/convergence validation.
"""
from decimal import Decimal as D, localcontext
from pathlib import Path
import math
import re

ROOT = Path(__file__).resolve().parents[1]


def main():
    constants = (ROOT / 'rust/crates/engine-sim-core/src/constants.rs').read_text()
    units = (ROOT / 'rust/crates/engine-sim-core/src/units.rs').read_text()
    script = (ROOT / 'es/constants/units.mr').read_text()

    def literal(text, name):
        match = re.search(r'pub const ' + name + r': f64 = ([0-9.eE+-]+);', text)
        if not match:
            raise ValueError('Source layout changed: ' + name)
        return match.group(1)

    # Source guards prevent silently reporting these expressions after a fix.
    expressions = [(units, 'pub const KMOL: f64 = MOL * 1000.0;'),
                   (units, 'pub const MMOL: f64 = MOL / 1000.0;'),
                   (units, 'pub const LBF: f64 = N * 4.4482216152605;'),
                   (units, 'pub const HP: f64 = 550.0 * FT_LB / SEC;'),
                   (units, 'pub const SCFM: f64 = 101325.0 * CUBIC_FEET / (constants::R * 288.7055555555555 * MINUTE);'),
                   (units, 'pub const DEG: f64 = RAD * (constants::PI / 180.0);'),
                   (units, 'rpm * constants::RPM_COEFF'),
                   (constants, 'pub const RPM_COEFF: f64 = (2.0 * PI) / 60.0;')]
    for text, expression in expressions:
        if expression not in text:
            raise ValueError('Re-audit changed source: ' + expression)
    psi = re.search(r'output psi:\s*([^;]+);', script)
    if psi is None or re.sub(r'\s+', '', psi.group(1)) != 'lbf/(inch*inch)':
        raise ValueError('Re-audit changed script PSI expression')

    with localcontext() as ctx:
        ctx.prec = 70
        lb, gravity, inch, foot = map(D, ('.45359237', '9.80665', '.0254', '.3048'))
        lbf = lb * gravity
        gas_r = D('1.380649e-23') * D('6.02214076e23')
        rows = [('Rust KMOL (fixed)', D('1000'), D('1000')),
                ('Rust MMOL (fixed)', D('.001'), D('.001')),
                ('script KMOL', D('1000'), D('1000')),
                ('script MMOL', D('.001'), D('.001')),
                ('LBF', D('4.4482216152605'), lbf),
                ('core PSI', D('4.4482216152605') / inch**2, lbf / inch**2),
                ('script PSI', D('4.4482216152605') / inch**2, lbf / inch**2),
                ('FT_LB', foot * D('4.4482216152605'), foot * lbf),
                ('HP', 550 * foot * D('4.4482216152605'), 550 * foot * lbf)]
        print('Quantity | source arithmetic | independent definition | relative error (%)')
        for name, old, expected in rows:
            print(f'{name} | {old:.17g} | {expected:.17g} | {(old/expected-1)*100:.12g}')
        print('R equals exact SI k_B*N_A decimal:', D(literal(constants, 'R')) == gas_r)
        print('ROOT_2 correctly rounded f64:', float(literal(constants, 'ROOT_2')) == float(D(2).sqrt()))
        print('E correctly rounded f64:', float(literal(constants, 'E')) == float(D(1).exp()))
        mol_per_ft3 = D('101325') * foot**3 / (gas_r * D('288.7055555555555'))
        implied_t = D('101325') * foot**3 / (gas_r * mol_per_ft3)
        print(f'SCFM implied standard temperature at 1 atm: {implied_t:.16f} K')
    pi = float(literal(constants, 'PI'))
    legacy_pi = float(literal(constants, 'LEGACY_PI'))
    legacy_rpm = float(literal(constants, 'LEGACY_RPM_COEFF'))
    print('PI active minus nearest f64:', pi - math.pi)
    print('PI legacy minus nearest f64:', legacy_pi - math.pi)
    print('RPM active minus 2*pi/60:', ((2.0 * pi) / 60.0) - (2.0 * math.pi / 60.0))
    print('RPM legacy minus 2*pi/60:', legacy_rpm - 2 * math.pi / 60)
    # This is a grid diagnostic, not a supremum bound or an executable core test.
    def erf_fit(x):
        return math.copysign(1 - (1 / (1 + .278393*abs(x) + .230389*abs(x)**2 + .000972*abs(x)**3 + .078108*abs(x)**4))**4, x)
    worst = max((abs(erf_fit(i/10000)-math.erf(i/10000)), i/10000) for i in range(60001))
    print('erf positive [0,6] grid max (absolute error, x):', worst)
    print('erf at -1: fit, reference:', erf_fit(-1), math.erf(-1))


if __name__ == '__main__':
    main()

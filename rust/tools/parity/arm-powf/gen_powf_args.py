#!/usr/bin/env python3
"""Argument sets for the powf parity gate: printed as "x_bits y_bits" hex pairs.

Three groups, because they fail differently:

  engine    -- positive bases and moderate exponents, the domain the engine uses
  wide      -- arbitrary bit patterns across the whole float range
  special   -- zeros, infinities, NaNs, subnormals, negative bases, and the
               awkward neighbourhoods (bases near 1, exponents that overflow or
               underflow the result, odd/even integer exponents on negatives)

The f32 lattice is small enough that the specials matter more than they do at
f64: every exponent that overflows or underflows is a single bit pattern.
"""

import random
import struct
import sys


def bits(x: float) -> int:
    return struct.unpack("<I", struct.pack("<f", x))[0]


def from_bits(u: int) -> float:
    return struct.unpack("<f", struct.pack("<I", u))[0]


def main() -> int:
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 1_000_000
    rng = random.Random(20260101)

    def emit(xbits, ybits):
        sys.stdout.write(f"{xbits:08x} {ybits:08x}\n")

    # engine: base in [1e-6, 2e6], exponent in [-4, 4]
    for _ in range(count):
        emit(bits(rng.uniform(1e-6, 2e6)), bits(rng.uniform(-4.0, 4.0)))
    # engine, constant exponents the engine actually uses
    for k in (1.4, 1.5, 1.3, 0.5, 2.0, 1.0, -1.0, 3.0):
        for _ in range(count // 8):
            emit(bits(rng.uniform(1e-6, 2e6)), bits(k))
    # wide: any finite/inf/nan pattern
    for _ in range(count):
        emit(rng.getrandbits(32), rng.getrandbits(32))
    # wide, but with a sane exponent, which is where real code lives
    for _ in range(count // 2):
        emit(rng.getrandbits(31), bits(rng.uniform(-1000.0, 1000.0)))

    specials = [
        0.0, -0.0, 1.0, -1.0, 2.0, -2.0, 0.5, -0.5, 3.0, -3.0,
        float("inf"), float("-inf"), float("nan"),
        from_bits(0x7FC00001),          # quiet NaN, payload 1
        from_bits(0x7F800001),          # signalling NaN
        from_bits(0x7FBFFFFF),          # signalling NaN with sign clear
        from_bits(0x00000001),          # min subnormal
        from_bits(0x007FFFFF),          # max subnormal
        from_bits(0x00800000),          # min normal
        from_bits(0x7F7FFFFF),          # max finite
        from_bits(0x3F7FFFFF),          # 1 - 1ulp
        from_bits(0x3F800001),          # 1 + 1ulp
        float.fromhex("0x1.fffffep-1"),
        float.fromhex("0x1p-126"),
        float.fromhex("0x1p-149"),
        2.0 ** 100, -(2.0 ** 100),
        1e38, 1e-38, 1e18, 1e-18, 1.0 / 3.0,
        float.fromhex("0x1.fffffffa3aae2p+6"),  # the overflow threshold itself
        float.fromhex("0x1.fffffffa3aae3p+6"),
        float.fromhex("0x1.fffffffd1d571p+6"),
        126.0, 127.0, 128.0, -126.0, -127.0, -149.0, -150.0,
    ]
    for x in specials:
        for y in specials:
            emit(bits(x), bits(y))

    # near 1 with large exponents: the classic hard zone
    for _ in range(count // 4):
        x = bits(1.0 + rng.uniform(-1e-4, 1e-4))
        emit(x, bits(rng.uniform(-1e6, 1e6)))

    # every exponent bit pattern for a handful of bases: catches the overflow,
    # underflow and sign-bias edges exhaustively
    for x in (0.5, 0.9, 1.1, 2.0, -2.0, -0.5, 3.0, float.fromhex("0x1p-130")):
        for _ in range(count // 64):
            emit(bits(x), rng.getrandbits(32))
    return 0


if __name__ == "__main__":
    sys.exit(main())

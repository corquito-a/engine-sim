#!/usr/bin/env python3
"""Argument sets for the pow parity gate: printed as "x_bits y_bits" hex pairs.

Three groups, because they fail differently:

  engine   -- positive bases and moderate exponents, the domain the engine uses
  wide     -- arbitrary bit patterns across the whole double range
  special  -- zeros, infinities, NaNs, subnormals, negative bases, and the
              awkward neighbourhoods (bases near 1, huge exponents)
"""

import random
import struct
import sys


def bits(x: float) -> int:
    return struct.unpack("<Q", struct.pack("<d", x))[0]


def main() -> int:
    count = int(sys.argv[1]) if len(sys.argv) > 1 else 1_000_000
    rng = random.Random(20260101)

    def emit(xbits, ybits):
        sys.stdout.write(f"{xbits:016x} {ybits:016x}\n")

    # engine: base in [1e-6, 2e6], exponent in [-4, 4]
    for _ in range(count):
        emit(bits(rng.uniform(1e-6, 2e6)), bits(rng.uniform(-4.0, 4.0)))
    # engine, constant exponents the engine actually uses
    for k in (1.4, 1.5, 1.3, 0.5, 2.0, 1.0, -1.0, 3.0):
        for _ in range(count // 8):
            emit(bits(rng.uniform(1e-6, 2e6)), bits(k))
    # wide: any finite/inf/nan pattern
    for _ in range(count):
        emit(rng.getrandbits(64), rng.getrandbits(64))
    # wide, but with a sane exponent, which is where real code lives
    for _ in range(count // 2):
        emit(rng.getrandbits(63), bits(rng.uniform(-1000.0, 1000.0)))

    specials = [
        0.0, -0.0, 1.0, -1.0, 2.0, -2.0, 0.5, -0.5,
        float("inf"), float("-inf"), float("nan"),
        struct.unpack("<d", struct.pack("<Q", 0x7FF8000000000001))[0],
        struct.unpack("<d", struct.pack("<Q", 0x7FF0000000000001))[0],
        struct.unpack("<d", struct.pack("<Q", 1))[0],          # min subnormal
        struct.unpack("<d", struct.pack("<Q", 0x000FFFFFFFFFFFFF))[0],
        struct.unpack("<d", struct.pack("<Q", 0x0010000000000000))[0],
        struct.unpack("<d", struct.pack("<Q", 0x7FEFFFFFFFFFFFFF))[0],
        float.fromhex("0x1.fffffffffffffp-1"),
        float.fromhex("0x1.0000000000001p+0"),
        float.fromhex("0x1.fffffffffffffp+1023"),
        float.fromhex("0x1p-1022"), float.fromhex("0x1p-1074"),
        2.0 ** 63, -(2.0 ** 63),
        1e308, 1e-308, 1e16, 1e-16, 3.0, 1.0 / 3.0,
    ]
    for x in specials:
        for y in specials:
            emit(bits(x), bits(y))

    # near 1 with large exponents: the classic hard zone
    for _ in range(count // 4):
        x = 1.0 + rng.uniform(-1e-9, 1e-9)
        emit(bits(x), bits(rng.uniform(-1e8, 1e8)))
    return 0


if __name__ == "__main__":
    sys.exit(main())

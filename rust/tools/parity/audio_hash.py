#!/usr/bin/env python3
"""Hashes the synthesizer samples a script trace carries.

    audio_hash.py <trace> [<trace>...]

Prints one line:

    <samples> <sha256 of every sample> <sha256 of window 0> <sha256 of window 1> ...

The windows are 44 100 samples wide, which is one second of playback, so a
failure can name the second of audio that moved instead of only saying that a
two-second render differs somewhere. Several traces are hashed as one stream in
the order given, which is how the ladder -- eight short renders at eight speeds
-- becomes one row of the baseline.

A trace row looks like

    37,audio4211,3f50624dd2f1a9fc

the third field being the bit pattern of the i16 sample widened to a double, so
the hash is over the samples themselves (two bytes each, little-endian) and not
over their decimal spelling. The trace compares the two implementations on its
own; this is what compares today's build against the recorded baseline.
"""

import hashlib
import struct
import sys

WINDOW = 44100


def samples_from(path):
    """Every `audio<i>` value in one trace, as i16 samples."""
    with open(path, "r", encoding="utf-8", errors="strict") as trace:
        for number, line in enumerate(trace, start=1):
            fields = line.rstrip("\n").split(",")

            if len(fields) != 3 or not fields[1].startswith("audio"):
                continue

            value = struct.unpack(">d", bytes.fromhex(fields[2]))[0]
            sample = int(value)

            # The trace carries `sample as f64`; anything else is a change to
            # what the synthesizer is asked to produce, and hashing it as a
            # whole number would hide that.
            if value != sample:
                raise SystemExit(
                    "%s:%d: audio sample %r is not a whole number" % (path, number, value)
                )

            if not -32768 <= sample <= 32767:
                raise SystemExit(
                    "%s:%d: audio sample %d does not fit an i16" % (path, number, sample)
                )

            yield sample


def main(argv):
    if not argv:
        raise SystemExit(__doc__.split("\n\n")[1].strip())

    stream = bytearray()

    for path in argv:
        for sample in samples_from(path):
            stream += struct.pack("<h", sample)

    whole = hashlib.sha256(stream).hexdigest()

    windows = [
        hashlib.sha256(stream[start:start + 2 * WINDOW]).hexdigest()
        for start in range(0, len(stream), 2 * WINDOW)
    ]

    print(" ".join([str(len(stream) // 2), whole] + windows))


if __name__ == "__main__":
    main(sys.argv[1:])

#!/usr/bin/env python3
"""Compare two captures made by capture-numerical-engines.py, without pass/fail thresholds."""
import array
import csv
import json
import math
import pathlib
import sys
import wave

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "build/numerical-all-engines"


def samples(path):
    with wave.open(str(path), "rb") as wav:
        params = (wav.getnchannels(), wav.getsampwidth(), wav.getframerate())
        if params != (1, 2, 44100):
            raise ValueError(f"unexpected WAV format {params} in {path}")
        values = array.array("h")
        values.frombytes(wav.readframes(wav.getnframes()))
        if sys.byteorder != "little":
            values.byteswap()
        return values


def main():
    if len(sys.argv) != 3:
        raise SystemExit("usage: compare-numerical-engines.py <before-phase> <after-phase>")
    before, after = (OUT / name for name in sys.argv[1:])
    left = json.loads((before / "results.json").read_text())
    right = json.loads((after / "results.json").read_text())
    lcases = {r["case"]: r for r in left}
    rcases = {r["case"]: r for r in right}
    if len(lcases) != len(left) or len(rcases) != len(right) or lcases.keys() != rcases.keys():
        raise ValueError("capture cases differ or contain duplicate names")
    output = []
    for case, a in lcases.items():
        b = rcases[case]
        if a.get("exit") != 0 or b.get("exit") != 0 or "error" in a or "error" in b:
            raise ValueError(f"unsuccessful capture: {case}")
        with (before / (case + ".csv")).open() as f:
            rows_a = list(csv.DictReader(f))
        with (after / (case + ".csv")).open() as f:
            rows_b = list(csv.DictReader(f))
        if len(rows_a) != len(rows_b) or any(x["time_s"] != y["time_s"] for x, y in zip(rows_a, rows_b)):
            raise ValueError(f"unaligned telemetry: {case}")
        keys = list(rows_a[0])
        if keys != list(rows_b[0]):
            raise ValueError(f"different columns: {case}")
        max_abs = {k: max(abs(float(x[k]) - float(y[k])) for x, y in zip(rows_a, rows_b)) for k in keys}
        x = samples(before / (case + ".wav"))
        y = samples(after / (case + ".wav"))
        if len(x) != len(y) or not x:
            raise ValueError(f"unaligned audio: {case}")
        rms = math.sqrt(sum((a0-b0)**2 for a0, b0 in zip(x, y)) / len(x))
        output.append({"case": case, "engine": a["engine"], "throttle": a["throttle"],
                       "csv_equal": a["csv_sha256"] == b["csv_sha256"],
                       "wav_equal": a["wav_sha256"] == b["wav_sha256"],
                       "max_abs_telemetry_delta": max_abs,
                       "final_rpm_before": float(a["final"]["rpm"]),
                       "final_rpm_after": float(b["final"]["rpm"]),
                       "audio_difference_rms_pcm16": rms})
    print(json.dumps(output, indent=2))


if __name__ == "__main__":
    main()

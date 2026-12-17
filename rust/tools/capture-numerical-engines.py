#!/usr/bin/env python3
"""Capture bounded telemetry and PCM for the packaged engines (not a realism test)."""
import argparse
import csv
import hashlib
import json
import math
import pathlib
import subprocess
import sys
import time
import wave

ROOT = pathlib.Path(__file__).resolve().parents[2]
OUT = ROOT / "build/numerical-all-engines"
LIBRARIES = [
    ("audi/i5", "audi_i5_2_2L"),
    ("bmw/M52B28", "M52B28"),
    ("chevrolet/chev_truck_454", "chev_truck_454"),
    ("chevrolet/engine_03_for_e1", "engine_03_for_e1"),
    ("kohler/kohler_ch750", "kohler_ch750"),
]


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("binary", type=pathlib.Path)
    parser.add_argument("phase")
    parser.add_argument("--es", type=pathlib.Path, default=ROOT / "es")
    parser.add_argument("--dyno", type=float, help="hold speed in RPM")
    args = parser.parse_args()
    if not args.phase.replace("-", "").isalnum() or (args.dyno is not None and args.dyno <= 0):
        parser.error("phase must be alphanumeric or hyphenated, and dyno RPM must be positive")
    binary = args.binary.resolve(strict=True)
    es = args.es.resolve(strict=True)
    phase = args.phase
    wrappers = OUT / "wrappers"
    wrappers.mkdir(parents=True, exist_ok=True)
    entries = [ROOT / "assets/main.mr"]
    for collection in ("atg-video-1", "atg-video-2"):
        entries.extend(sorted((ROOT / "assets/engines" / collection).glob("[0-9]*.mr")))
    for path, node in LIBRARIES:
        wrapper = wrappers / (path.replace("/", "_") + ".mr")
        wrapper.write_text(f'import "engine_sim.mr"\nimport "engines/{path}.mr"\nset_engine({node}())\n')
        entries.append(wrapper)
    folder = OUT / phase
    folder.mkdir(exist_ok=True)
    results = []
    for script in entries:
        for throttle in ("0.25", "1.0"):
            group = ("v1" if "atg-video-1" in str(script) else
                     "v2" if "atg-video-2" in str(script) else
                     "main" if script.name == "main.mr" else "library")
            name = f"{script.stem}-{group}-{throttle}"
            csvpath, wavpath = folder / (name + ".csv"), folder / (name + ".wav")
            cmd = [str(binary), str(script), "--search", str(es),
                   "--search", str(ROOT / "assets"), "--seconds", "3", "--throttle", throttle,
                   "--starter", "1", "--no-async-audio", "--csv", str(csvpath),
                   "--wav", str(wavpath), "--quiet"]
            if args.dyno is not None:
                cmd.extend(["--dyno", str(args.dyno)])
            started = time.monotonic()
            item = {"engine": str(script.relative_to(ROOT)), "throttle": throttle, "case": name}
            try:
                run = subprocess.run(cmd, cwd=ROOT, timeout=120, capture_output=True, text=True)
                item.update(exit=run.returncode, stderr=run.stderr[-4000:],
                            wall_s=round(time.monotonic() - started, 2))
                if run.returncode == 0:
                    with csvpath.open() as stream:
                        rows = list(csv.DictReader(stream))
                    if not rows or any(not math.isfinite(float(v)) for row in rows for v in row.values()):
                        raise ValueError("empty or nonfinite CSV")
                    with wave.open(str(wavpath), "rb") as wav:
                        item["audio_frames"] = wav.getnframes()
                    item.update(frames=len(rows), final=rows[-1],
                                csv_sha256=hashlib.sha256(csvpath.read_bytes()).hexdigest(),
                                wav_sha256=hashlib.sha256(wavpath.read_bytes()).hexdigest())
            except (OSError, ValueError, subprocess.TimeoutExpired, wave.Error) as exc:
                item["error"] = repr(exc)
            results.append(item)
            (folder / "results.json").write_text(json.dumps(results, indent=2) + "\n")
            print(phase, name, "OK" if item.get("exit") == 0 and "error" not in item else "FAILED", flush=True)
    failed = sum(r.get("exit") != 0 or "error" in r for r in results)
    print("total", len(results), "failed", failed, flush=True)
    return bool(failed)


if __name__ == "__main__":
    sys.exit(main())

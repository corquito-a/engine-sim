#!/usr/bin/env python3
"""Apply one candidate patch at a time, prove it exact, then measure it.

This is the harness behind §9 of `docs/performance-round2-options.md`. It exists
because an optimisation claim in this project has two halves, and they have to be
made in this order:

  1. the render is byte-identical to the pristine engine on every asset;
  2. the median of alternating paired timings beats the floor (3 %) on more than
     one asset.

A candidate that fails (1) is never timed: a number from a build that renders
different audio is a number about a different engine.

What one candidate costs: apply the patch, `cargo build --release`, render three
assets to WAV at 2 s / 60 fps, `cmp` them, then 9 alternating rounds of the CLI's
own `--timing` loop (baseline, candidate, candidate, baseline, ...). Sources are
restored from a snapshot afterwards and the pristine binary is rebuilt at the
end, so no candidate leaks into the next one.

Usage, from `rust/` with the toolchain sourced:

    python3 tools/parity/perf/hunt/run_candidates.py all
    python3 tools/parity/perf/hunt/run_candidates.py pow_memo,unchecked_sweep

Candidate file: `candidates.json` beside this script: four worked examples from
the §9 field. Each entry is

    {"name": str, "area": str, "edits": [{"file": key, "old": str, "new": str,
                                          "first": bool?}],
     "rustflags": str?, "probe": bool?}

`old` must match the file exactly once unless `first` is set, in which case the
first occurrence is replaced — needed for `flow`, which has a second copy in the
test module. `probe: true` marks a candidate that deliberately renders wrong
audio to price something (the `pow` ceiling probe); it is timed but never
compared.

Environment:
    HUNT_DIR    scratch directory for the baseline and the candidates
                (default /tmp/engine-sim-hunt). Big: three WAVs and a binary per
                candidate, ~1 MB each.
    ROUNDS      alternating rounds per asset (default 9; 15 for a verdict on
                something near the floor).

The measurement's own resolution, measured: two builds with identical flags are
byte-identical binaries, and they came out -2.4 % and -0.1 % on radial_9 in
separate 15-round runs. Under ~2.5 points is not a result.
"""

import json
import os
import pathlib
import shutil
import statistics
import subprocess
import sys

ROOT = pathlib.Path(__file__).resolve().parents[5]
RUST = ROOT / "rust"
HUNT = pathlib.Path(os.environ.get("HUNT_DIR", "/tmp/engine-sim-hunt"))
BASE = HUNT / "base"
CAND = HUNT / "cand"
HERE = pathlib.Path(__file__).resolve().parent

FILES = {
    "gas": ROOT / "rust/crates/engine-sim-core/src/gas.rs",
    "chamber": ROOT / "rust/crates/engine-sim-core/src/chamber.rs",
    "scs": ROOT / "rust/crates/engine-sim-core/src/scs.rs",
    "simulator": ROOT / "rust/crates/engine-sim-core/src/simulator.rs",
    "main": ROOT / "rust/crates/engine-sim-cli/src/main.rs",
    "cargo": ROOT / "rust/Cargo.toml",
    "maths_pow": ROOT / "rust/crates/engine-sim-maths/src/pow.rs",
}

ASSETS = {
    "radial_9": "tools/parity/engines/engines_atg-video-2_09_radial_9.mr",
    "merlin_v12": "tools/parity/engines/engines_atg-video-2_11_merlin_v12.mr",
    "main": str(ROOT / "assets/main.mr"),
}

CLI = RUST / "target/release/engine-sim-cli"
ROUNDS = int(os.environ.get("ROUNDS", "9"))


def snapshot():
    BASE.mkdir(parents=True, exist_ok=True)
    for name, path in FILES.items():
        shutil.copy2(path, BASE / f"{name}.rs")


def restore():
    for name, path in FILES.items():
        shutil.copy2(BASE / f"{name}.rs", path)


def env_for(candidate):
    env = dict(os.environ)
    flags = env.get("RUSTFLAGS") or "-C link-self-contained=no -C link-arg=-fuse-ld=bfd"
    if candidate.get("rustflags"):
        flags = flags + " " + candidate["rustflags"]
    env["RUSTFLAGS"] = flags
    env.setdefault("RUSTDOCFLAGS", flags)
    return env


def build(candidate):
    result = subprocess.run(
        ["cargo", "build", "--release", "--offline", "--locked", "-p", "engine-sim-cli"],
        cwd=RUST, env=env_for(candidate), capture_output=True, text=True,
    )
    return None if result.returncode == 0 else result.stderr[-2500:]


def loop_ms(binary, asset):
    """The CLI's own loop time in ms: field 4 of its `timing,` line."""
    out = subprocess.run(
        [str(binary), asset, "--seconds", "2", "--fps", "60", "--throttle", "1",
         "--quiet", "--timing"],
        cwd=RUST, capture_output=True, text=True, check=True,
    ).stderr
    for line in out.splitlines():
        if line.startswith("timing,"):
            return float(line.split(",")[3]) * 1000.0
    raise RuntimeError(out[-400:])


def render(binary, asset, path):
    subprocess.run(
        [str(binary), asset, "--seconds", "2", "--fps", "60", "--throttle", "1",
         "--wav", str(path), "--quiet"],
        cwd=RUST, capture_output=True, text=True, check=True,
    )


def main():
    which = sys.argv[1] if len(sys.argv) > 1 else "all"
    candidates_path = pathlib.Path(os.environ.get("CANDIDATES", str(HERE / "candidates.json")))
    field = json.loads(candidates_path.read_text())
    if which != "all":
        want = set(which.split(","))
        field = [c for c in field if c["name"] in want]

    if not (BASE / "cli-base").exists():
        snapshot()
        restore()
        err = build({})
        assert err is None, err
        shutil.copy2(CLI, BASE / "cli-base")
        (BASE / "wav").mkdir(exist_ok=True)
        for name, asset in ASSETS.items():
            render(BASE / "cli-base", asset, BASE / "wav" / f"{name}.wav")
        print("baseline built and rendered", flush=True)

    base_binary = BASE / "cli-base"
    CAND.mkdir(parents=True, exist_ok=True)
    rows = []
    for candidate in field:
        name = candidate["name"]
        print(f"=== {name} [{candidate['area']}]", flush=True)
        restore()
        try:
            for edit in candidate["edits"]:
                path = FILES[edit["file"]]
                text = path.read_text()
                count = text.count(edit["old"])
                if count == 0:
                    raise SystemExit(f"{name}: anchor in {edit['file']} not found")
                if count > 1 and not edit.get("first"):
                    raise SystemExit(
                        f"{name}: anchor in {edit['file']} matched {count} times")
                path.write_text(text.replace(edit["old"], edit["new"], 1))
            err = build(candidate)
            if err is not None:
                print(f"  BUILD FAILED\n{err}", flush=True)
                rows.append({"name": name, "area": candidate["area"],
                             "status": "build failed"})
                continue
            binary = CAND / f"cli-{name}"
            shutil.copy2(CLI, binary)

            if not candidate.get("probe"):
                wrong = []
                for asset_name, asset in ASSETS.items():
                    out = CAND / f"{name}.{asset_name}.wav"
                    render(binary, asset, out)
                    if out.read_bytes() != (BASE / "wav" / f"{asset_name}.wav").read_bytes():
                        wrong.append(asset_name)
                if wrong:
                    print(f"  NOT EXACT on {', '.join(wrong)} -- not timed", flush=True)
                    rows.append({"name": name, "area": candidate["area"],
                                 "status": f"not exact: {', '.join(wrong)}"})
                    continue

            ratios = {}
            for asset_name, asset in ASSETS.items():
                pair = []
                for round_index in range(ROUNDS):
                    if round_index % 2 == 0:
                        b = loop_ms(base_binary, asset)
                        c = loop_ms(binary, asset)
                    else:
                        c = loop_ms(binary, asset)
                        b = loop_ms(base_binary, asset)
                    pair.append(c / b)
                ratios[asset_name] = statistics.median(pair)
            print("  " + ("probe" if candidate.get("probe") else "exact") + ";  "
                  + "  ".join(f"{k} {100*(v-1):+.1f} %" for k, v in ratios.items()),
                  flush=True)
            rows.append({"name": name, "area": candidate["area"],
                         "status": "probe" if candidate.get("probe") else "exact",
                         **{k: round(100 * (v - 1), 2) for k, v in ratios.items()}})
        except SystemExit as problem:
            print(f"  ANCHOR PROBLEM: {problem}", flush=True)
            rows.append({"name": name, "area": candidate["area"],
                         "status": f"anchor: {problem}"})
        finally:
            restore()

    (CAND / "results.json").write_text(json.dumps(rows, indent=2))
    print(json.dumps(rows, indent=2))
    print("sources restored; rebuilding pristine binary", flush=True)
    err = build({})
    assert err is None, err
    print("pristine build OK")


if __name__ == "__main__":
    main()

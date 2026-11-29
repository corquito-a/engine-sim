#!/usr/bin/env python3
"""Records or checks `audio_baseline.txt`, the committed sample-stream manifest.

    audio_baseline.py record <results> <baseline> --reason "..." [--sha <sha>]
    audio_baseline.py check  <results> <baseline>

`results` is one line per render, as `run_audio_parity.sh` produces it:

    <engine> <mode> <samples> <sha256> <sha256 of window 0> <sha256 of window 1> ...

`check` compares every render against the baseline and, on a mismatch, names the
window -- one second of playback -- where the streams part, so a failure says
which second of which engine moved rather than that "audio differs".

`record` is how the baseline is refreshed, and it will not run without a reason:
the samples are the thing every item 4 change promises not to touch, so a
refresh has to say, in the commit, why the sound is allowed to change. The
reason and the commit it was recorded at are written into the header.
"""

import datetime
import sys


def load_results(path):
    renders = {}

    with open(path, "r", encoding="utf-8") as results:
        for line in results:
            line = line.strip()

            if not line or line.startswith("#"):
                continue

            fields = line.split()
            key = (fields[0], fields[1])
            renders[key] = {
                "samples": int(fields[2]),
                "whole": fields[3],
                "windows": fields[4:],
            }

    return renders


def load_baseline(path):
    renders = {}

    with open(path, "r", encoding="utf-8") as baseline:
        for line in baseline:
            line = line.strip()

            if not line or line.startswith("#"):
                continue

            fields = line.split()
            key = (fields[0], fields[1])
            renders[key] = {
                "samples": int(fields[2]),
                "whole": fields[3],
                "windows": fields[4:],
            }

    return renders


def option(argv, name, required):
    if name in argv:
        index = argv.index(name)

        if index + 1 >= len(argv):
            raise SystemExit("%s needs a value" % name)

        return argv[index + 1]

    if required:
        raise SystemExit("%s is required" % name)

    return None


def record(argv):
    results_path, baseline_path = positions(argv)
    reason = option(argv, "--reason", required=True).strip()
    sha = option(argv, "--sha", required=False) or "(uncommitted)"

    if not reason:
        raise SystemExit("--reason must say why the samples may change")

    renders = load_results(results_path)

    if not renders:
        raise SystemExit("%s has no renders in it" % results_path)

    today = datetime.date.today().isoformat()

    with open(baseline_path, "w", encoding="utf-8") as baseline:
        baseline.write("# The sample streams the synthesizer produces, one sha256 per render.\n")
        baseline.write("#\n")
        baseline.write("# Regenerate with `run_audio_parity.sh --record --reason \"...\"`; the\n")
        baseline.write("# harness refuses to record without one. The whole-stream hash is the\n")
        baseline.write("# promise; the per-second hashes are there so a failure can say which\n")
        baseline.write("# second moved.\n")
        baseline.write("#\n")
        baseline.write("# recorded %s at %s\n" % (today, sha))
        baseline.write("# reason: %s\n" % reason)
        baseline.write("#\n")
        baseline.write("# engine\tmode\tsamples\tsha256\tsecond hashes...\n")

        for (engine, mode), render in renders.items():
            baseline.write(
                "%s\t%s\t%d\t%s\t%s\n"
                % (
                    engine,
                    mode,
                    render["samples"],
                    render["whole"],
                    "\t".join(render["windows"]),
                )
            )

    print("recorded %d renders into %s" % (len(renders), baseline_path))


def positions(argv):
    """The two positional arguments, with the flag values taken out."""
    arguments = []
    index = 0

    while index < len(argv):
        if argv[index] in ("--reason", "--sha"):
            index += 2
            continue

        if argv[index] == "--subset":
            index += 1
            continue

        arguments.append(argv[index])
        index += 1

    if len(arguments) != 2:
        raise SystemExit("usage: audio_baseline.py record|check <results> <baseline>")

    return arguments[0], arguments[1]


def check(argv):
    # `--subset`: the harness was narrowed with `PARITY_ENGINES` while debugging,
    # so the renders the baseline has and this run does not are not a failure.
    subset = "--subset" in argv
    results_path, baseline_path = positions(argv)

    results = load_results(results_path)
    baseline = load_baseline(baseline_path)

    failures = []

    for key in sorted(set(baseline) | set(results)):
        engine, mode = key

        if key not in baseline:
            failures.append("%s %s: rendered but not in the baseline" % key)
            continue

        if key not in results:
            if not subset:
                failures.append("%s %s: in the baseline but not rendered" % key)
            continue

        expected = baseline[key]
        actual = results[key]

        if actual["samples"] != expected["samples"]:
            failures.append(
                "%s %s: %d samples, the baseline has %d"
                % (engine, mode, actual["samples"], expected["samples"])
            )
            continue

        if actual["whole"] == expected["whole"]:
            continue

        # Name the second. A window is 44 100 samples, so window `n` is the
        # audio from `n` seconds to `n + 1`.
        where = "no window differs (the streams are a different length)"

        for index in range(max(len(expected["windows"]), len(actual["windows"]))):
            want = expected["windows"][index] if index < len(expected["windows"]) else "(none)"
            got = actual["windows"][index] if index < len(actual["windows"]) else "(none)"

            if want != got:
                where = "second %d (samples %d..%d)" % (
                    index,
                    index * 44100,
                    min((index + 1) * 44100, actual["samples"]) - 1,
                )
                break

        failures.append("%s %s: %s differs in %s" % (engine, mode, "audio", where))

    if failures:
        for failure in failures:
            print("FAIL: %s" % failure)

        print("FAIL: %d of %d renders differ from the baseline" % (len(failures), len(baseline)))
        return 1

    print("PASS: %d renders match the baseline, every sample" % len(results))
    return 0


def main(argv):
    if not argv:
        raise SystemExit(__doc__.split("\n\n")[1].strip())

    command = argv[0]

    if command == "record":
        record(argv[1:])
        return 0

    if command == "check":
        return check(argv[1:])

    raise SystemExit("unknown command %r" % command)


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

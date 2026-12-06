#!/usr/bin/env python3
"""Keep `docs/plan-item4.md` honest.

A tracking document does not go stale because nobody meant to update it; it goes
stale because nothing notices when it is left behind. This is the thing that
notices. Two checks, both cheap enough to run on every pull request:

  · **Ownership.** A change touching code that a step owns must touch the plan.
    Steps 3-6 rewrite the convolution, the synthesizer and the gas path; a diff
    that reaches into `dsp.rs` and leaves the plan untouched is the exact shape
    of a plan going stale.

  · **Evidence.** A step may only say `done` if it cites a commit, and that
    commit must exist and be an ancestor of HEAD. "Done" cannot be a claim about
    the future or about a branch that was never merged.

Usage:

    check_plan.py --against origin/master     # diff against a ref
    check_plan.py --changed                   # read changed paths on stdin
    check_plan.py                             # document checks only
"""

import argparse
import datetime
import pathlib
import re
import subprocess
import sys

PLAN = pathlib.Path(__file__).resolve().parents[3] / "docs" / "plan-item4.md"

STATES = ("not started", "in progress", "in review", "done")

# Files a step owns. Several steps may own one file: `dsp.rs` carries the maths
# calls (step 1), the shift register (step 3) and the filter kernels (step 4).
OWNERS = {
    "rust/crates/engine-sim-core/src/dsp.rs": {1, 3, 4},
    "rust/crates/engine-sim-core/src/synth.rs": {4, 5},
    "rust/crates/engine-sim-core/src/simulator.rs": {5, 6},
    "rust/crates/engine-sim-core/src/chamber.rs": {6},
    "rust/crates/engine-sim-core/src/gas.rs": {6, "1b"},
    "rust/Cargo.toml": {1},
    "rust/tools/parity/run_audio_parity.sh": {2},
    "rust/tools/parity/audio_baseline.txt": {2},
    "rust/tools/parity/measure_performance.sh": {2},
}

STEP_NAMES = {
    "1": "portable maths",
    "1b": "memoise the constant powers",
    "2": "the measuring stick",
    "3": "bounds checks and the linearised shift register",
    "4": "SIMD across output samples",
    "5": "threads across channels",
    "6": "SIMD across chambers",
}

ROW = re.compile(
    r"^\|\s*(\d+[a-z]?)\s*\|\s*([^|]*?)\s*\|\s*([^|]*?)\s*\|\s*([^|]*?)\s*\|\s*$"
)
VERIFIED = re.compile(
    r"^Last verified:\s*(\d{4}-\d{2}-\d{2})\s+at\s+`?([0-9a-f]{7,40})`?",
    re.MULTILINE,
)

failures = []
warnings = []


def fail(message):
    failures.append(message)


def warn(message):
    warnings.append(message)


def git(*arguments):
    return subprocess.run(
        ["git", *arguments], capture_output=True, text=True
    )


def is_shallow():
    """Whether this clone carries truncated history.

    A shallow clone cannot answer "does this commit exist" about anything older
    than its boundary, so the evidence checks have to say "cannot verify" rather
    than "no" -- otherwise CI, which checkouts shallow by default, would fail the
    document for a fact it simply cannot see.
    """
    return git("rev-parse", "--is-shallow-repository").stdout.strip() == "true"


def has_commit(sha):
    """Whether `sha` is a commit that exists in this clone."""
    return git("cat-file", "-e", f"{sha}^{{commit}}").returncode == 0


def is_ancestor(sha, of="HEAD"):
    return git("merge-base", "--is-ancestor", sha, of).returncode == 0


def check_document(text):
    """The rows, the states, and the evidence behind each `done`."""
    rows = {}
    for line in text.splitlines():
        match = ROW.match(line)
        if not match:
            continue
        step, _what, state, evidence = match.groups()
        if step in rows:
            fail(f"step {step} appears twice in the status table")
        if state not in STATES:
            fail(
                f"step {step}: '{state}' is not a state "
                f"(one of: {', '.join(STATES)})"
            )
            continue
        rows[step] = (state, evidence.strip())

    missing = sorted(set(STEP_NAMES) - set(rows))
    if missing:
        fail(f"the status table has no row for step(s) {missing}")

    for step, (state, evidence) in sorted(rows.items()):
        if state == "done":
            sha = re.search(r"\b[0-9a-f]{7,40}\b", evidence)
            if not sha:
                fail(f"step {step} is done but cites no commit")
                continue
            if not has_commit(sha.group(0)):
                if is_shallow():
                    warn(f"step {step} cites {sha.group(0)}: not in this shallow clone")
                else:
                    fail(f"step {step} cites {sha.group(0)}, which is not a commit")
            elif not is_ancestor(sha.group(0)):
                fail(f"step {step} cites {sha.group(0)}, which is not on this branch")
        elif state in ("in progress", "in review") and evidence in ("", "—", "-"):
            fail(f"step {step} is {state} but the table says nothing about it")

    verified = VERIFIED.search(text)
    if not verified:
        fail("the header has no 'Last verified: <date> at <sha>' line")
    else:
        date, sha = verified.groups()
        try:
            datetime.date.fromisoformat(date)
        except ValueError:
            fail(f"'Last verified' has the date '{date}', which is not YYYY-MM-DD")
        if not has_commit(sha):
            if is_shallow():
                warn(f"'Last verified' cites {sha}: not in this shallow clone")
            else:
                fail(f"'Last verified' cites {sha}, which is not a commit")
        elif not is_ancestor(sha):
            fail(f"'Last verified' cites {sha}, which is not on this branch")


def check_ownership(changed):
    """A diff that reaches into a step's code, and not into the plan."""
    if not changed:
        return
    if "docs/plan-item4.md" in changed:
        return

    touched = {}
    for path in changed:
        for owned, steps in OWNERS.items():
            if path == owned:
                for step in steps:
                    touched.setdefault(step, []).append(path)

    if not touched:
        return

    lines = [
        "this change touches code a plan step owns, but not the plan:",
    ]
    # `key=str`: the step ids mix ints (`4`) and strings (`1b`), and plain
    # `sorted()` raises `TypeError` on `int < str` instead of printing the
    # guidance below -- which is how a gas.rs-only diff used to die.
    for step in sorted(touched, key=str):
        name = STEP_NAMES.get(str(step), "")
        label = f"step {step} ({name})" if name else f"step {step}"
        lines.append(f"  {label}: {', '.join(sorted(touched[step]))}")
    lines.append("")
    lines.append(
        "Update the status table in docs/plan-item4.md — the state, the evidence "
        "(commit or PR), and the numbers if they moved — or say in the pull "
        "request why the step is unaffected."
    )
    fail("\n".join(lines))


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--against", help="diff the working tree against this ref")
    parser.add_argument(
        "--changed", action="store_true", help="read changed paths from stdin"
    )
    arguments = parser.parse_args()

    if not PLAN.exists():
        print(f"FAIL: {PLAN} does not exist", file=sys.stderr)
        return 1

    text = PLAN.read_text()

    changed = []
    if arguments.changed:
        changed = [line.strip() for line in sys.stdin if line.strip()]
    elif arguments.against:
        # Three dots where the history allows it, so a branch's own commits are
        # the question. CI checkouts are shallow, so fall back to two dots -- a
        # wider diff asks the plan about more paths, never fewer.
        diff = git("diff", "--name-only", f"{arguments.against}...HEAD")
        if diff.returncode != 0:
            diff = git("diff", "--name-only", arguments.against, "HEAD")
        if diff.returncode != 0:
            print(
                f"FAIL: cannot diff against {arguments.against}: {diff.stderr.strip()}",
                file=sys.stderr,
            )
            return 1
        changed = [line.strip() for line in diff.stdout.splitlines() if line.strip()]

    check_document(text)
    check_ownership(changed)

    for message in warnings:
        print(f"note: {message}")

    if failures:
        for message in failures:
            print(f"FAIL: {message}", file=sys.stderr)
        return 1

    print(f"PASS: plan current ({len(changed)} changed paths considered)")
    return 0


if __name__ == "__main__":
    sys.exit(main())

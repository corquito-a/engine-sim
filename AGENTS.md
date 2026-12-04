# AGENTS.md — working in this checkout

Notes for a fresh session, human or agent, with no memory of the last one. The
repository is the memory: nothing below lives only in a chat log, and every
number in it was measured in this checkout rather than recalled.

## What this repository is

The original C++ application (`src/`, `include/`, `dependencies/`) and a Rust
port in `rust/` that has to agree with it bit for bit. `rust/README.md` is the
port's status and its "Building and testing" section; `docs/implementation-plan.md`
is the plan; `docs/plan-item4.md` is the performance tracker and the only place
that item's state lives; `docs/toolchain-performance.md` is the measurements.

## First question: is there a compiler?

`rustup` is not installed here, `static.rust-lang.org` is unreachable, and so are
the apt mirrors. The pinned compiler comes from this repository's own script,
which reads the pin out of `rust/rust-toolchain.toml` and installs *that*
compiler from PyPI's `rustc-bin` wheels — about 10 s and 510 MB:

```sh
rust/tools/bootstrap-toolchain.sh --check || rust/tools/bootstrap-toolchain.sh
source .toolchain/env.sh     # PATH, CARGO_HOME, and RUSTFLAGS if the wheel has no linker
```

Measured in the dispatch sandbox: `rustc 1.100.0 (0ef1bc386 2026-11-09)`, 10 s to
install, `cargo test` green in 70 s. `--check` touches no network and exits 1
when the toolchain has gone, which is what a sandbox reset does. `.toolchain/` is
git-ignored. Where 510 MB inside the checkout is a bad trade — a
snapshot-capped sandbox — install outside it; `/tmp/rust-toolchain` is the prefix
`tools/parity/*.sh` already prepend to `PATH`:

```sh
RUST_PREFIX=/tmp/rust-toolchain CARGO_HOME=/tmp/cargo-home rust/tools/bootstrap-toolchain.sh
```

The parity harnesses do not restate any of that. Each sources
`rust/tools/parity/toolchain.sh`, which finds the prefix and evaluates the same
`--env` output — so a gate started in a fresh shell gets the compiler *and* its
linker flags without being told, and a shell with rustup on `PATH` is left alone.

**The version is the point.** The traces and the WAV baselines were recorded on
the pinned compiler; another one is another program. `docs/toolchain-performance.md`
§15 records the two mirrors and what each ships (the PyPI wheel has no `rustfmt`,
no `clippy`, and no linker — hence the flags the generated `.toolchain/env.sh`
carries when it needs them).

**Do not add a dependency to avoid writing something.** Every dependency is
vendored or workspace-internal and builds run `--offline`; a new edge in
`rust/Cargo.lock` is a change nobody in this environment can build.

## A fresh clone has no submodules

```sh
git submodule update --init --recursive        # from github.com, ~35 s
```

Empty submodules fail `cargo test --all-targets` (one piranha test reads
`test/test_rules.cpp`) and every C++ parity gate. `g++` 12, GNU `ld`, `python3`
and `jq` are installed, so the C++ oracles build and the gates run locally.

## Which gate answers which question

Run these from `rust/`.

| command | answers | cost |
|---|---|---|
| `cargo test --locked --offline --all-targets` | does the tree satisfy its own tests — in CI, on Linux **and** Windows | ~70 s |
| `tools/parity/run_play_parity.sh` | does `engine-sim-play`'s null device write the CLI's bytes, paced and unpaced | seconds |
| `tools/parity/run_keys_pty.sh` | does `--keys` work — a key through a pty moves the engine, and both an ordinary exit and Ctrl-C put the terminal back | seconds |
| `tools/parity/run_audio_parity.sh` | do 39 renders still match the C++ reference **and** the recorded baseline, sample for sample | minutes |
| `tools/parity/run_script_parity.sh` | the `.mr` front end: IR, RUN, DRIVEN, DYNO, DRIVE, APPSTATE — 15 gates, `--list` names them, `--only RUN,EXECUTE` runs some | the longest |
| `tools/parity/measure_performance.sh` | real-time factors on both sides | minutes |

CI is the authority, not a local run: the pin is checked by the `pinned
toolchain` job, and four checks (fmt, tests ×2, parity gates) have to be green
before a pull request merges. Never force-push the working branch — fast-forward
it or rebase onto it.

## Rules that are enforced by machinery

* **`AGENTS.md` is a gate.** `rust/tools/check_agents_md.py` fails a pull request
  that names a path which is not here, quotes a compiler that is not the pin,
  cites a section no document has, puts a script in the gate table that cannot be
  run, or lets a workflow's two path filters drift apart. It does not check the
  numbers below it — the gates job does that, which is why a figure here still
  needs its provenance. `--self-test` breaks a copy of this file one way per check
  and fails if a break goes unnoticed.
* **`docs/plan-item4.md` is a gate.** `rust/tools/plan/check_plan.py` fails a
  pull request that edits code a step owns (`dsp.rs`, `synth.rs`,
  `simulator.rs`, `chamber.rs`, `gas.rs`, `rust/Cargo.toml`, the audio gate and
  its baseline, the performance script) without touching that file, and any
  `done` row whose commit is not on the branch.
* **Formatting is per-file.** `cargo fmt --all -- --check` is red across the
  tree; CI only requires the files a change touches to be formatted.
* **One pull request per coherent piece, with CI run.** Every figure needs its
  provenance — commit, date, machine, method — and a figure without one is
  deleted rather than trusted.
* **The parity scripts own their oracles.** `tools/parity/oracle_maths.sh` links
  the C++ side against `engine-sim-maths` and fails a binary that resolves maths
  through the platform, so a new harness cannot quietly measure a different
  library.

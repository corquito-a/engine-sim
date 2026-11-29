<!--
Two blocks in here are not optional for anything that touches item 4
(`docs/plan-item4.md`): before/after numbers, and proof that no sample moved.
-->

## What this changes

<!-- The argument first: why no output bit can move. -->

## Before / after

Same machine, same method. The before row comes from the commit this branch
started on (`rust/tools/parity/perf/<sha>.tsv`), not from memory: run
`rust/tools/parity/measure_performance.sh` on both commits and quote both files.

| asset | before loop ms | after loop ms | before RTF | after RTF | change |
|---|---|---|---|---|---|
| `assets/main.mr` | | | | | |

## Audio hashes unchanged

`rust/tools/parity/run_audio_parity.sh` — 13 engines, 39 renders, three ways
(port against the reference, port against the baseline, per-second hashes):

```
PASS: 39 renders match the baseline, every sample
PASS: 39 renders, identical on both sides
```

If the baseline moved, it was recorded with a reason, and that reason is the
first line of this section:

```
run_audio_parity.sh --record --reason "..."
```

## Gates

- [ ] `tools/parity/run_script_parity.sh` — every gate green, both platforms
- [ ] `tools/parity/run_audio_parity.sh` — every render matches the baseline
- [ ] `tools/parity/run_dsp_parity.sh`, `tools/parity/run_core_parity.sh`
- [ ] `cargo test --release --locked --all-targets`
- [ ] docs updated in this PR where the numbers changed

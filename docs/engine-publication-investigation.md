# Engine publication timing: investigation and resolution options

## Status and scope

Investigated at commit `758497d5c75c0a3b5d19774412cff26906f3397f` (PR #137 merged).
The investigation below records the pre-fix behavior. The user subsequently selected Option A; the accompanying implementation now constructs during `set_engine`, isolates per-publication generation, explicitly selects the last publication, and retains construction-time diagnostic headers. The ten reference probes are permanent regression fixtures. Construction failures now stop execution at publication.

Ownership/API consequence: `build()` and `simulator()` transfer the already constructed, non-cloneable engine once per publication. A second transfer explicitly errors instead of rebuilding from live data. Diagnostic headers remain readable after transfer. To obtain a new independent runnable engine, compile/execute a new Program. Live source-node object inspection remains separate from the published engine.

The options and expected outcomes below are historical design analysis, not a claim that all alternatives were implemented or benchmarked.

## Executive finding

The divergence is architectural: C++ materializes a new engine during each `set_engine` action, using a fresh generation context, while Rust records mutable engine descriptions and materializes an engine later. Later script actions therefore affect Rust's published result when they should not.

Two related issues amplify this:

1. Rust's generated-function cache belongs to the program context, not a fresh engine-generation context.
2. Rust chooses the first published engine in a BTreeMap rather than explicitly tracking the last publication.

The modifier scheduler is not the cause of the demonstrated late-write issue: direct and nested forward-declared modifiers already match C++ in the controls.

## Source-level cause

### C++ lifecycle

- `scripting/include/actions.h:32–37`: `SetEngineNode::_evaluate` allocates an engine, calls `buildEngine`, then assigns `Compiler::output()->engine`. A later publication replaces that output pointer.
- `scripting/include/engine_node.h:41–42`: each `buildEngine` creates a fresh `EngineContext`.
- `scripting/include/function_node.h`, `FunctionNode::generate`: sample data is copied into a generated function and cached in the supplied context. It is shared within that context, not automatically across subsequent engine builds.

Result: execution order determines the engine's construction state. Later writes still change source nodes, but not an already generated engine. Re-publication builds anew from the then-current state.

### Rust lifecycle

- `rust/crates/engine-sim-script/src/program.rs:1043–1085`: `set_engine` updates `EngineData`, captures some parameters/references and sets `published = true`; it does not construct a `BuiltEngine`.
- `rust/crates/engine-sim-script/src/build.rs:68–74`: later `build` reads the selected description and its current child lists. It also reads current part descriptions, samples and generated caches through `Program`.
- `rust/crates/engine-sim-script/src/program.rs:1152–1167`: `function()` reads the current sample list, then delegates to the program context cache.
- `rust/crates/engine-sim-script/src/objects.rs:437–452`: `generate_function` caches by node and ignores subsequent sample lists once populated.
- `rust/crates/engine-sim-script/src/objects.rs:728–729`: `published_engine` returns the first BTreeMap value with `published`, not the most recently published engine.
- `graph_dump --engine` executes the script, builds a simulator afterward, then prints a description-based header. Both real construction and diagnostics need consideration in a fix.

Merely cloning `EngineData` at `set_engine` is insufficient: it contains identifiers/references to mutable curves, fuel, parts and other context data.

## Experiments

All subprocess probes used timeouts and captured output. Minimal scripts created an engine with one crankshaft, no cylinders, and an ignition module consuming a timing function. Ignition advance at rest exposes the actual timing curve. All ten reference/port runs exited successfully; these are defined-result construction probes, not reliance on a reference crash.

| Case | C++ reference | Rust port | Result |
|---|---|---|---|
| Add timing sample before publication | advance 0.25 | advance 0.25 | Match/control |
| Add timing sample after publication | advance 0 | advance 0.25 | Divergence |
| Publish empty curve, add sample, publish same engine again | advance 0.25 | advance 0.25 | Match; demonstrates fresh publication state |
| Publish, add sample at x=1 with y=0.25, re-publish, then add x=0 with y=0.75 | advance 0.25 | advance 0.75 | Divergence after second publication |
| Add second crankshaft after publication | 1 crankshaft | 2 crankshafts | Structural divergence, not just curve caching |
| Declare engines first/second; publish first then second | engine `second` | engine `first` | Selection divergence |
| Declare engines first/second; publish second then first | engine `first` | engine `first` | Selection control |
| Engines share curve; publish first empty, add sample, publish second | `second`, advance 0.25 | `first`, advance 0.25 | Selection differs; final curve coincidentally agrees |
| Forward-declared modifier adds sample | advance 0.25 | advance 0.25 | Scheduler control |
| Nested forward-declared modifier adds sample | advance 0.25 | advance 0.25 | Scheduler control |

### Actual construction cross-check

A temporary Rust integration test executed the scripts and inspected `build::build(...).engine.get_ignition_module().get_timing_advance(0.0)`, independent of the textual engine header. It reproduced 0.25 for the late-sample case and 0.75 after the second publication/late write. This rules out a dump-only formatting issue for the timing-curve divergence.

### Cache-lifetime diagnostic

Using the public API, generating function caches before executing the otherwise-correct “sample before publication” script changed the eventual Rust built-engine advance from 0.25 to 0. This is an artificial API experiment, not a normal script execution sequence. It isolates the broader cache-lifetime problem and shows why warming the existing global cache is not a complete repair.

### What has not been established

- No full-asset incidence survey or memory/performance benchmark was run for proposed fixes.
- No resolution option below has been implemented or validated as a production patch.
- Successful final output after repeated publication does not prove that all intermediate engine instances or all object types currently match.
- General behavior after build failures needs separate bounded probes; undefined C++ cases must not be treated as a safe error contract.

## Shared requirements for a correct repair

1. An explicit publication record must select the last applicable publication, rather than map iteration order.
2. Each publication must have its own construction state and generation-cache scope.
3. Source nodes may keep changing after publication without retroactively changing the published engine.
4. Re-publication must observe changes made before that publication, without reusing stale generated curves from an earlier one.
5. Shared consumers within one engine should retain the reference's shared-generation behavior.
6. Simulation, engine dumps, and object-inspection paths must not accidentally mix live source-node data with frozen published-engine data.
7. Do not emulate C++ leaks or undefined behavior merely to reproduce its allocation strategy.

## Options

### A — Materialize the engine at `set_engine` (closest semantic match)

**Approach:** after the action's dependencies/modifiers run, construct a new engine from the then-current source data with a fresh generation context. Store the completed published result explicitly; replace it on a later publication. Adapt build/simulator callers to consume the published result rather than reconstructing from live descriptions.

**Pros**
- Closest to the C++ lifecycle, including publication timing and construction-error ordering where a safe reference contract exists.
- Naturally freezes curves and structure together.
- Fresh per-publication contexts avoid cross-engine cache contamination.

**Cons**
- Largest runtime/API change: building currently lives outside execution.
- Must resolve ownership of a stored engine, repeated builds/simulator creation, and resource cleanup.
- Need to keep engine diagnostics aligned with materialized state rather than live descriptions.

**Risks**
- Re-entrant construction while an action is evaluating may uncover assumptions about all source nodes having finished.
- Existing public build callers may expect repeatable reconstruction; a one-shot stored engine can change that API.
- Work and failures move earlier. This is desired for fidelity but can alter current Rust error paths.

**Expected outcome:** most complete parity repair if all publication/build paths are migrated. Recommended long-term target when reference semantics are the priority. Engineering risk: high relative to other options; no measured performance estimate.

### B — Capture a frozen publication snapshot; materialize it later

**Approach:** at each publication, capture immutable construction inputs for the reachable engine graph, including curve samples/filter settings, object parameters, child lists and references needed later. Track the selected publication explicitly. Later builds use only that snapshot and fresh publication-scoped caches, never live program context.

**Pros**
- Preserves the broad separation between script execution and engine building.
- Can fix the demonstrated final-engine, structural and selection differences without constructing a simulator during execution.
- An immutable snapshot can support repeatable builds, subject to normal object ownership constraints.

**Cons**
- Snapshot completeness is demanding: an `EngineData` clone or curve-only copy is not enough.
- Must distinguish live inspection of source nodes from inspection of the published engine.
- Construction errors still occur later unless separately validated at publication.

**Risks**
- Accidentally retaining mutable handles or consulting `Program` as a fallback would recreate the bug.
- Copying caches from the live context can freeze already-stale objects; snapshots should capture source state and start fresh generation caches.
- Every new engine input/object type must be included. Snapshot size and cost need measurement.

**Expected outcome:** can match successful final-engine results, including all demonstrated divergences, while preserving deferred construction. Does not by itself match construction/error timing. Engineering risk: medium–high. A reasonable tactical choice only if that remaining timing distinction is explicitly accepted.

### C — Targeted curve freezing plus explicit last-publication tracking

**Approach:** freeze relevant function samples/cache state at publication and fix engine selection, while otherwise leaving deferred mutable descriptions in place.

**Pros**
- Smaller initial patch and focused tests.
- Could fix the ignition-curve example and multiple-engine selection quickly.

**Cons**
- The late-crankshaft probe already proves that curves are not the whole problem.
- Other mutable parts, child lists, fuel relationships and generation inputs remain exposed.

**Risks**
- Warming existing global function caches fails re-publication semantics.
- A broad cache clear can destroy intended sharing or affect unrelated object-inspection behavior.
- High risk of presenting partial parity as a complete fix.

**Expected outcome:** at best a partial repair; structural late writes and construction timing remain divergent. Not recommended as the overall resolution. If used as an interim step, scope and remaining failing probes must remain explicit.

### D — Restrict the supported language subset with diagnostics

**Approach:** reject late mutations affecting a published engine, and reject or restrict repeated/multiple publications, instead of supporting the reference's full lifecycle. This would be an intentional port policy change.

**Pros**
- Replaces silent surprises with a clear error for diagnosed cases.
- Could enforce a simple “finish construction, publish once” model.
- Avoids storing a full frozen engine/snapshot if the restrictions are enforceable.

**Cons**
- Rejects scripts the reference can execute successfully.
- Requires reliable alias/dependency reachability checks to identify indirect writes.
- Does not give authors the same re-publication capabilities as C++.

**Risks**
- Over-rejection breaks valid scripts; incomplete detection leaves silent differences.
- Already evaluated dependency/modifier ordering must not be confused with textual declaration order.
- The scope is not necessarily small once indirect writes are handled properly.

**Expected outcome:** safer but deliberately less compatible subset. Appropriate only with explicit approval to trade compatibility for restrictions. Engineering risk: medium to high depending on diagnostic completeness.

### Z — Do nothing; retain current behavior

**Approach:** keep Rust's live/deferred build semantics and existing publication selection. Document the divergence and advise scripts to finish all mutations before one final publication.

**Pros**
- No implementation churn, immediate regression exposure, or new snapshot memory cost.
- Leaves currently tested common script paths unchanged.

**Cons**
- All demonstrated mismatches remain, including selecting the wrong engine after multiple publications.
- Correctness depends on script/API usage conventions that are not enforced.

**Risks**
- Future scripts can silently simulate a different engine/curve from C++.
- Public cache access can influence subsequent generated results.
- Existing passing gates do not establish general lifecycle parity.

**Expected outcome:** current behavior is retained intentionally, not repaired. Viable as a conscious deferral, but incompatible with claiming full publication-lifecycle parity. The actual incidence in existing assets has not been measured.

## Recommendation

Choose **A** for full lifecycle fidelity. Choose **B** if retaining deferred construction is an important design constraint and delayed error timing is an explicitly accepted difference. Do not adopt C as a complete fix. D and Z are policy choices rather than reference-parity repairs.

Before implementation, decide whether matching successful generated state is sufficient or whether construction must occur during `set_engine`. That decision selects B versus A and prevents an unnecessarily broad rewrite or an accidentally incomplete patch.

## Acceptance matrix for the chosen option

- All ten successful bounded probes above, including last-publication selection in both orders.
- Inspect the actual built engine, not only description-based dumps.
- Shared functions generated once within a publication; fresh generation across publications.
- Late writes to curves and engine structure do not alter an earlier published result.
- Re-publication sees preceding writes but not subsequent ones.
- Modifier and nested-modifier controls remain correct.
- Exercise construction failures with defined/safe reference behavior where possible; document intentional differences rather than reproducing undefined behavior.
- Check live object-inspection APIs, repeated build/simulator calls, and ownership/cleanup expectations.
- Existing workspace tests, formatting, plan checks and full parity suite; separate PRs and green CI before merging any fix.

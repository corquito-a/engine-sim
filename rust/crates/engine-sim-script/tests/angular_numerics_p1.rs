//! P1 `.mr` unit-definition and harmonic-lobe verification under Option C
//! coherent angular numerics (`constants::pi = 3.141592653589793`,
//! `units::rpm = (2.0 * constants.pi) / 60.0`), preserving historical Legacy
//! (`Variant A`) bit patterns for provenance.

#![allow(clippy::excessive_precision)]

use engine_sim_script::lower::Arena;
use engine_sim_script::program::Program;
use engine_sim_script::resolve::load_graph;
use engine_sim_script::values::Value;
use engine_sim_script::Rules;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

const REF_PI_BITS: u64 = 0x4009_21fb_5444_2d18;
const REF_DEG_BITS: u64 = 0x3f91_df46_a252_9d39;
const REF_RPM_EXPR_BITS: u64 = 0x3fba_cee9_f37b_ebd5;
const LEGACY_PI_BITS: u64 = 0x4009_21fb_5444_2eea;
const LEGACY_DEG_BITS: u64 = 0x3f91_df46_a252_9e84;
const LEGACY_RPM_BITS: u64 = 0x3fba_cee9_f2f8_5a9a;

struct TempDirGuard(PathBuf);

impl TempDirGuard {
    fn new(prefix: &str) -> Self {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("{prefix}_{}_{}", std::process::id(), nanos));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        Self(dir)
    }
}

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn compile_graph(entry: &std::path::Path, lib_paths: &[&str]) -> engine_sim_script::graph::Graph {
    let graph = load_graph(&entry.to_string_lossy(), lib_paths).expect("loads");
    let mut arena = Arena::lower(&graph.units);
    arena.set_rules(Rules::EngineSim);
    arena.link_imports(&graph.imports);
    arena.resolve_all_definitions();
    arena.check_circular_definitions_all();
    arena.expand_all();
    assert!(arena.errors().is_empty(), "errors: {:?}", arena.errors());
    let built = arena.build_graph();
    assert!(
        built.missing_builtins.is_empty(),
        "missing builtins: {:?}",
        built.missing_builtins
    );
    built
}

fn eval_outputs(entry: &std::path::Path, lib_paths: &[&str]) -> Vec<(String, f64)> {
    let built = compile_graph(entry, lib_paths);
    let root = built.root.expect("root");
    let mut out = Vec::new();
    for &node in &built.node(root).nodes {
        for output in &built.node(node).outputs {
            if let Some(Value::Float(v)) = built.value_of(output.port) {
                out.push((
                    format!("{}.{}:{}", built.node(node).name, output.name, output.port),
                    v,
                ));
            }
        }
        for reference in &built.node(node).output_references {
            if let Some(port) = reference.port {
                if let Some(Value::Float(v)) = built.value_of(port) {
                    out.push((format!("{}.{}", built.node(node).name, reference.name), v));
                }
            }
        }
    }
    out
}

#[test]
fn p1_script_constants_and_units_match_coherent_option_c_bit_patterns() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let es_dir = repo_root.join("es");
    let es_str = es_dir.to_string_lossy().into_owned();

    let tmp = TempDirGuard::new("engine_sim_p1_script");
    let find = |vals: &[(String, f64)], key: &str| -> f64 {
        vals.iter()
            .find(|(k, _)| k.starts_with(key))
            .unwrap_or_else(|| panic!("missing {key} in {vals:?}"))
            .1
    };

    // 1. Committed `es/constants/constants.mr` and `units.mr` evaluate exact Option C bits.
    let coherent_probe = tmp.0.join("probe_coherent.mr");
    std::fs::write(
        &coherent_probe,
        r#"
import "engine_sim.mr"

constants c()
units u()

public node probe {
    output pi: c.pi;
    output deg: u.deg;
    output rpm: u.rpm;
    output six_k: 6000.0 * u.rpm;
}
probe p()
"#,
    )
    .expect("write coherent probe");

    let vals = eval_outputs(&coherent_probe, &[&es_str]);
    assert_eq!(find(&vals, "p.pi").to_bits(), REF_PI_BITS);
    assert_eq!(find(&vals, "p.deg").to_bits(), REF_DEG_BITS);
    assert_eq!(find(&vals, "p.rpm").to_bits(), REF_RPM_EXPR_BITS);
    assert_eq!(find(&vals, "p.six_k").to_bits(), 0x4083_a28c_59d5_433b);

    // 2. Historical Legacy (`Variant A`) overlay preserves documented legacy bits.
    let legacy_dir = tmp.0.join("legacy");
    std::fs::create_dir_all(&legacy_dir).expect("legacy dir");
    std::fs::write(
        legacy_dir.join("constants.mr"),
        r#"
private import "types/atomic_types.mr"
private import "types/conversions.mr"

public node constants {
    output pi: 3.14159265359;
}
"#,
    )
    .unwrap();
    std::fs::write(
        legacy_dir.join("units.mr"),
        r#"
private import "constants.mr"
private import "types/atomic_types.mr"
private import "types/conversions.mr"
private import "types/operations.mr"

constants constants()
public node units {
    output rad: 1.0;
    output deg: rad * (constants.pi / 180.0);
    output rpm: 0.104719755;
}
"#,
    )
    .unwrap();
    let legacy_probe = legacy_dir.join("probe_legacy.mr");
    std::fs::write(
        &legacy_probe,
        r#"
import "types/atomic_types.mr"
import "types/conversions.mr"
import "types/operations.mr"
import "constants.mr"
import "units.mr"

constants c()
units u()

public node probe {
    output pi: c.pi;
    output deg: u.deg;
    output rpm: u.rpm;
}
probe p()
"#,
    )
    .unwrap();

    let legacy_vals = eval_outputs(&legacy_probe, &[&es_str]);
    assert_eq!(find(&legacy_vals, "p.pi").to_bits(), LEGACY_PI_BITS);
    assert_eq!(find(&legacy_vals, "p.deg").to_bits(), LEGACY_DEG_BITS);
    assert_eq!(find(&legacy_vals, "p.rpm").to_bits(), LEGACY_RPM_BITS);

    // 3. `Program` harmonic cam lobe uses coherent `constants::pi()` (`0x4009_21fb_5444_2d18`).
    let lobe_script = tmp.0.join("lobe.mr");
    std::fs::write(
        &lobe_script,
        r#"
import "engine_sim.mr"
harmonic_cam_lobe lobe(duration_at_50_thou: 3.0, gamma: 1.0, lift: 0.008, steps: 16)
"#,
    )
    .unwrap();

    assert_eq!(engine_sim_core::constants::pi().to_bits(), REF_PI_BITS);
    let built = compile_graph(&lobe_script, &[&es_str]);
    let mut prog = Program::new(built);
    prog.execute().expect("execute coherent");
    let lobe_id = prog.function_nodes()[0];
    let domain = prog.function(lobe_id).unwrap().domain();
    assert_eq!((-domain.0).to_bits(), domain.1.to_bits());
    assert!(domain.1.is_finite() && domain.1 > 0.0);
}

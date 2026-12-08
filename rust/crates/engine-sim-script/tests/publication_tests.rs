//! C++ constructs at set_engine, with a fresh generation context each time.
use engine_sim_script::{
    build, engine_dump, lower::Arena, program::Program, resolve::load_graph, Rules,
};
use std::path::{Path, PathBuf};

fn fixtures() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/publication")
}
fn compile(path: &Path) -> Program {
    let es = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../es");
    let graph = load_graph(&path.to_string_lossy(), &[&es.to_string_lossy()]).unwrap();
    let mut arena = Arena::lower(&graph.units);
    arena.set_rules(Rules::EngineSim);
    arena.link_imports(&graph.imports);
    arena.resolve_all_definitions();
    arena.check_circular_definitions_all();
    arena.expand_all();
    Program::new(arena.build_graph())
}

#[test]
fn publication_matches_reference_headers_and_real_engines() {
    let mut checked = 0;
    for entry in std::fs::read_dir(fixtures()).unwrap() {
        let script = entry.unwrap().path();
        if script.extension().and_then(|s| s.to_str()) != Some("mr") {
            continue;
        }
        let recording = std::fs::read_to_string(script.with_extension("engine")).unwrap();
        let expected: Vec<_> = recording.lines().map(str::to_string).collect();
        let mut program = compile(&script);
        // Existing public inspection caches must not contaminate construction.
        for node in program.function_nodes() {
            program.function(node);
        }
        program.execute().unwrap();
        let mut built = build::build(&mut program).unwrap().unwrap();
        let field = |name: &str| {
            expected
                .iter()
                .find_map(|line| line.strip_prefix(&format!("E,{name},")))
                .unwrap()
        };
        assert_eq!(built.engine.name, field("name"), "{}", script.display());
        assert_eq!(
            built.engine.crankshafts.len(),
            field("crankshaft_count").parse::<usize>().unwrap()
        );
        assert_eq!(
            built
                .engine
                .get_ignition_module()
                .get_timing_advance(0.0)
                .to_bits(),
            u64::from_str_radix(field("ignition_advance"), 16).unwrap(),
            "{}",
            script.display()
        );
        // These minimal probes have no cylinders, so their displacement is zero.
        assert_eq!(
            engine_dump::dump(&mut program),
            expected,
            "{}",
            script.display()
        );
        assert!(build::build(&mut program)
            .err()
            .unwrap()
            .contains("already been consumed"));
        checked += 1;
    }
    assert_eq!(checked, 10);
}

#[test]
fn simulator_consumes_publication_without_changing_diagnostics() {
    let mut program = compile(&fixtures().join("late_sample.mr"));
    program.execute().unwrap();
    let before = engine_dump::dump(&mut program);
    let mut simulator = build::simulator(&mut program).unwrap();
    assert_eq!(
        simulator
            .engine
            .get_ignition_module()
            .get_timing_advance(0.0),
        0.0
    );
    assert_eq!(engine_dump::dump(&mut program), before);
    assert!(build::simulator(&mut program)
        .err()
        .unwrap()
        .contains("already been consumed"));
}

#[test]
fn construction_failure_stops_execution_at_publication() {
    // Safe Rust failure policy: the analogous malformed C++ construction is
    // not used as an oracle. An orphan journal must fail before the later write.
    let source = r#"
import "engine_sim.mr"
function witness(filter_radius: 1.0)
witness.add_sample(0.0, 1.0)
engine e(name: "invalid")
cylinder_bank b(bore: 0.08, deck_height: 0.2)
b.add_cylinder(
    piston: piston(mass: 0.3), connecting_rod: connecting_rod(),
    rod_journal: rod_journal(angle: 0.0), intake: intake(),
    exhaust_system: exhaust_system(), ignition_wire: ignition_wire()
)
e.add_cylinder_bank(b)
set_engine(e)
witness.add_sample(1.0, 2.0)
"#;
    // Use an on-disk entry so ordinary import linking handles engine_sim.mr.
    let dir = std::env::temp_dir().join(format!("publication-error-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("error.mr");
    std::fs::write(&script, source).unwrap();
    let mut program = compile(&script);
    std::fs::remove_dir_all(&dir).unwrap();
    let error = program.execute().unwrap_err();
    assert!(error.contains("no crankshaft"), "{error}");
    assert_eq!(program.runtime_error(), Some(error.as_str()));
    let counts: Vec<_> = program
        .function_nodes()
        .into_iter()
        .map(|n| program.sample_count(n))
        .collect();
    assert_eq!(counts.iter().filter(|&&n| n == 1).count(), 1);
    assert!(!counts.contains(&2));
    assert_eq!(build::build(&mut program).err(), Some(error.clone()));
    assert_eq!(program.execute(), Err(error));
    let retry_counts: Vec<_> = program
        .function_nodes()
        .into_iter()
        .map(|n| program.sample_count(n))
        .collect();
    assert_eq!(retry_counts, counts);
}

#[test]
fn later_execution_error_blocks_transfer_of_an_earlier_publication() {
    let mut source = std::fs::read_to_string(fixtures().join("before.mr")).unwrap();
    source.push_str(
        r#"
engine invalid(name: "invalid")
cylinder_bank b(bore: 0.08, deck_height: 0.2)
b.add_cylinder(piston: piston(), connecting_rod: connecting_rod(),
    rod_journal: rod_journal(), intake: intake(), exhaust_system: exhaust_system(),
    ignition_wire: ignition_wire())
invalid.add_cylinder_bank(b)
set_engine(invalid)
"#,
    );
    let dir = std::env::temp_dir().join(format!("publication-later-error-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("error.mr");
    std::fs::write(&script, source).unwrap();
    let mut program = compile(&script);
    std::fs::remove_dir_all(&dir).unwrap();
    let error = program.execute().unwrap_err();
    assert!(error.contains("no crankshaft"));
    assert_eq!(build::build(&mut program).err(), Some(error.clone()));
    assert_eq!(build::simulator(&mut program).err(), Some(error.clone()));
    assert_eq!(program.execute(), Err(error));
}

#[test]
fn typed_object_accessors_reject_unrelated_nodes_without_polluting_state() {
    let mut program = compile(&fixtures().join("before.mr"));
    program.execute().unwrap();
    let engine = program.nodes_of_class("engine")[0];
    assert!(
        program.function(engine).is_none(),
        "an engine is not a function"
    );
    assert!(
        program.context.function_nodes().is_empty(),
        "invalid requests must not populate caches"
    );
    assert!(program.fuel(engine).is_none(), "an engine is not fuel");
    assert_eq!(
        program.runtime_error(),
        None,
        "invalid inspection must not set a runtime error"
    );
    assert!(program.function(usize::MAX).is_none());
    assert!(program.fuel(usize::MAX).is_none());
    let function = program.function_nodes()[0];
    assert!(program.function(function).is_some());
    let fuel = program.nodes_of_class("fuel")[0];
    assert!(program.fuel(fuel).is_some());
    assert_eq!(program.runtime_error(), None);
}

#[test]
fn missing_impulse_response_can_be_fixed_and_simulator_setup_retried() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let source = std::fs::read_to_string(root.join("assets/engines/kohler/kohler_ch750.mr"))
        .unwrap()
        .replace(
            "ir_lib.default_0",
            "impulse_response(filename: \"recover.wav\", volume: 0.001)",
        )
        + "\nset_engine(kohler_ch750())\n";
    let dir = std::env::temp_dir().join(format!("simulator-retry-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("engine.mr");
    std::fs::write(&script, source).unwrap();
    let mut program = compile(&script);
    program.execute().unwrap();
    let header = engine_dump::dump(&mut program);
    let error = build::simulator(&mut program).err().unwrap();
    assert!(error.contains("recover.wav"), "{error}");
    assert_eq!(program.runtime_error(), None);
    assert_eq!(build::simulator(&mut program).err(), Some(error));
    std::fs::write(dir.join("recover.wav"), b"not a RIFF file").unwrap();
    let malformed = build::simulator(&mut program).err().unwrap();
    assert!(malformed.contains("recover.wav"));
    assert!(!malformed.contains("already been consumed"));
    // One mono signed-16-bit frame in a valid WAV.
    let mut wav = b"RIFF".to_vec();
    wav.extend_from_slice(&38u32.to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&44100u32.to_le_bytes());
    wav.extend_from_slice(&88200u32.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&2u32.to_le_bytes());
    wav.extend_from_slice(&1000i16.to_le_bytes());
    std::fs::write(dir.join("recover.wav"), wav).unwrap();
    let result = build::simulator(&mut program);
    std::fs::remove_dir_all(&dir).unwrap();
    assert!(
        result.is_ok(),
        "setup after repairing the file failed: {:?}",
        result.err()
    );
    assert_eq!(engine_dump::dump(&mut program), header);
    assert!(build::simulator(&mut program)
        .err()
        .unwrap()
        .contains("already been consumed"));
}

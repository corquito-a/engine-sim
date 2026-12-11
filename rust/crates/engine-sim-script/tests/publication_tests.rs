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
    std::fs::create_dir(dir.join("recover.wav")).unwrap();
    for _ in 0..3 {
        let error = build::simulator(&mut program).err().unwrap();
        assert!(error.contains("recover.wav"));
        assert!(!error.contains("consumed"));
        assert_eq!(engine_dump::dump(&mut program), header);
        assert_eq!(program.runtime_error(), None);
    }
    std::fs::remove_dir(dir.join("recover.wav")).unwrap();
    let mut zero_channels = mono_wave();
    zero_channels[22..24].copy_from_slice(&0u16.to_le_bytes());
    let mut truncated = mono_wave();
    truncated.pop();
    let mut unreadable_frames = mono_wave();
    unreadable_frames[32..34].copy_from_slice(&1u16.to_le_bytes());
    for invalid in [
        b"not a RIFF file".to_vec(),
        zero_channels,
        truncated,
        unreadable_frames,
    ] {
        std::fs::write(dir.join("recover.wav"), invalid).unwrap();
        let malformed = build::simulator(&mut program).err().unwrap();
        assert!(malformed.contains("recover.wav"));
        assert!(!malformed.contains("already been consumed"));
    }
    let wav = mono_wave();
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

#[test]
fn incomplete_cylinder_connections_fail_before_simulator_transfer() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    for input in ["intake", "exhaust_system"] {
        // Use the same real engine source as the recovery test, but publish it
        // explicitly and disconnect one runtime object input below.
        let source = std::fs::read_to_string(root.join("assets/engines/kohler/kohler_ch750.mr"))
            .unwrap()
            + "\nset_engine(kohler_ch750())\n";
        let dir = std::env::temp_dir().join(format!(
            "simulator-connection-{}-{input}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("engine.mr");
        std::fs::write(&script, source).unwrap();
        let mut program = compile(&script);
        let mut disconnected = 0;
        for node in &mut program.graph.nodes {
            if node.builtin_name.ends_with("__add_cylinder") {
                for port in &mut node.inputs {
                    if port.name == input {
                        port.connection = None;
                        disconnected += 1;
                    }
                }
            }
        }
        assert!(disconnected > 0);
        program.execute().unwrap();
        let header = engine_dump::dump(&mut program);
        for _ in 0..3 {
            let error = build::simulator(&mut program).err().unwrap();
            assert!(error.contains(input), "{error}");
            assert_eq!(engine_dump::dump(&mut program), header);
        }
        // Setup rejection must not consume a structurally incomplete engine
        // that a caller may still want for non-simulator inspection.
        assert!(build::build(&mut program).unwrap().is_some());
        std::fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn publication_transfer_call_order_matrix() {
    for first_simulator in [false, true] {
        for retry_simulator in [false, true] {
            for fixture in ["before.mr", "republish_same.mr"] {
                let path = fixtures().join(fixture);
                let mut program = compile(&path);
                program.execute().unwrap();
                let header = engine_dump::dump(&mut program);
                if first_simulator {
                    build::simulator(&mut program).unwrap();
                } else {
                    assert!(build::build(&mut program).unwrap().is_some());
                }
                for _ in 0..3 {
                    let error = if retry_simulator {
                        build::simulator(&mut program).err().unwrap()
                    } else {
                        build::build(&mut program).err().unwrap()
                    };
                    assert!(error.contains("already been consumed"));
                    program.execute().unwrap();
                    assert_eq!(engine_dump::dump(&mut program), header);
                }
            }
        }
    }
}

fn mono_wave() -> Vec<u8> {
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
    wav
}

#[test]
fn later_response_failure_preserves_publication_after_earlier_file_loaded() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let source = std::fs::read_to_string(root.join("assets/engines/kohler/kohler_ch750.mr"))
        .unwrap().replace("ir_lib.default_0", "impulse_response(filename: \"early.wav\", volume: 0.001)")
        .replacen("exhaust_system: exhaust0", "exhaust_system: exhaust_system(impulse_response: impulse_response(filename: \"late.wav\", volume: 0.001))", 1)
        + "\nset_engine(kohler_ch750())\n";
    let dir = std::env::temp_dir().join(format!(
        "simulator-multiple-responses-{}",
        std::process::id()
    ));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("engine.mr");
    std::fs::write(&script, source).unwrap();
    std::fs::write(dir.join("early.wav"), mono_wave()).unwrap();
    let mut program = compile(&script);
    program.execute().unwrap();
    let header = engine_dump::dump(&mut program);
    for _ in 0..3 {
        let error = build::simulator(&mut program).err().unwrap();
        assert!(error.contains("late.wav"), "{error}");
        assert_eq!(program.runtime_error(), None);
    }
    std::fs::write(dir.join("late.wav"), mono_wave()).unwrap();
    let simulator = build::simulator(&mut program).unwrap();
    assert_eq!(simulator.engine.exhausts.len(), 2);
    assert_eq!(engine_dump::dump(&mut program), header);
    assert!(build::build(&mut program)
        .err()
        .unwrap()
        .contains("consumed"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn unrepresentable_exhaust_delay_is_rejected_without_consuming_engine() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let source = std::fs::read_to_string(root.join("assets/engines/kohler/kohler_ch750.mr"))
        .unwrap()
        .replace(
            "audio_volume: 1.0,",
            "audio_volume: 1.0, length: 1000000000000000000000000000000.0,",
        )
        + "\nset_engine(kohler_ch750())\n";
    let dir = std::env::temp_dir().join(format!("simulator-delay-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("engine.mr");
    std::fs::write(&script, source).unwrap();
    let mut program = compile(&script);
    program.execute().unwrap();
    for _ in 0..3 {
        let error = build::simulator(&mut program).err().unwrap();
        assert!(error.contains("delay"), "{error}");
    }
    assert!(build::build(&mut program).unwrap().is_some());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn crankless_engine_is_rejected_before_simulator_transfer() {
    let dir = std::env::temp_dir().join(format!(
        "crankless-engine-regression-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("engine.mr");
    std::fs::write(
        &path,
        "import \"engine_sim.mr\"\nengine e()\nset_engine(e)\n",
    )
    .unwrap();
    let mut program = compile(&path);
    program.execute().unwrap();
    let header = engine_dump::dump(&mut program);
    for _ in 0..3 {
        let error = build::simulator(&mut program).err().unwrap();
        assert!(error.contains("crankshaft"), "{error}");
        assert_eq!(program.runtime_error(), None);
        assert_eq!(engine_dump::dump(&mut program), header);
    }
    assert!(build::build(&mut program).unwrap().is_some());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn invalid_simulation_clocks_are_rejected_before_transfer() {
    let source = std::fs::read_to_string(fixtures().join("before.mr")).unwrap();
    let dir = std::env::temp_dir().join(format!("invalid-simulation-clock-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for expression in [
        "0.0",
        "-1.0",
        "1.0 / 0.0",
        "0.0 / 0.0",
        "1.0 / 100000000000000000000000000000000000000000000000000.0",
        "100000000000000000000000000000000000000000000000000.0",
    ] {
        let path = dir.join("engine.mr");
        std::fs::write(
            &path,
            source.replace(
                "engine e(name: \"first\")",
                &format!("engine e(name: \"first\", simulation_frequency: {expression})"),
            ),
        )
        .unwrap();
        let mut program = compile(&path);
        program.execute().unwrap();
        let header = engine_dump::dump(&mut program);
        for _ in 0..3 {
            let error = build::simulator(&mut program).err().unwrap();
            assert!(
                error.contains("simulation frequency"),
                "{expression}: {error}"
            );
            assert_eq!(engine_dump::dump(&mut program), header);
            assert_eq!(program.runtime_error(), None);
        }
        assert!(build::build(&mut program).unwrap().is_some());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn simulator_uses_publication_snapshot_despite_live_source_mutation() {
    use engine_sim_script::objects::ImpulseResponseData;
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let source = std::fs::read_to_string(root.join("assets/engines/kohler/kohler_ch750.mr"))
        .unwrap()
        .replace(
            "ir_lib.default_0",
            "impulse_response(filename: \"snapshot.wav\", volume: 0.001)",
        )
        + "\nset_engine(kohler_ch750())\n";
    let dir =
        std::env::temp_dir().join(format!("simulator-source-snapshot-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("engine.mr");
    std::fs::write(&path, source).unwrap();
    std::fs::write(dir.join("snapshot.wav"), mono_wave()).unwrap();
    let mut program = compile(&path);
    program.execute().unwrap();
    let header = engine_dump::dump(&mut program);
    let expected = program.context.published_engine().unwrap().clone();
    for id in program.nodes_of_class("engine") {
        let live = program.context.engine_mut(id);
        live.name = "live mutation must not leak".into();
        live.crankshafts.clear();
        live.cylinder_banks.clear();
        live.initial_simulation_frequency = 0.0;
    }
    for id in program.nodes_of_class("cylinder_bank") {
        if let Some(mut bank) = program.context.bank(id).cloned() {
            bank.cylinders.clear();
            bank.head = None;
            program.context.set_bank(id, bank);
        }
    }
    for id in program.nodes_of_class("exhaust_system") {
        let live = program.context.exhaust_mut(id);
        live.length = f64::INFINITY;
        live.impulse_response = None;
    }
    for id in program.nodes_of_class("impulse_response") {
        program.context.set_impulse_response(
            id,
            ImpulseResponseData {
                filename: dir.join("never-created.wav").to_string_lossy().into_owned(),
                volume: 0.0,
            },
        );
    }
    let mut simulator = build::simulator(&mut program).unwrap();
    assert_eq!(simulator.engine.name, expected.name);
    assert_eq!(
        simulator.engine.crankshafts.len(),
        expected.crankshafts.len()
    );
    assert_eq!(
        simulator.simulation_frequency,
        expected.initial_simulation_frequency
    );
    assert!(simulator.engine.get_cylinder_count() > 0);
    assert!(simulator
        .engine
        .exhausts
        .iter()
        .all(|exhaust| exhaust.length.is_finite()));
    assert!(simulator.synthesizer.has_impulse_response());
    simulator.step(1);
    assert_eq!(engine_dump::dump(&mut program), header);
    // Consumed-state validation must precede any further filesystem access.
    std::fs::remove_file(dir.join("snapshot.wav")).unwrap();
    assert!(build::simulator(&mut program)
        .err()
        .unwrap()
        .contains("consumed"));
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn invalid_dyno_clamp_bounds_are_rejected_without_consuming_publication() {
    let source = std::fs::read_to_string(fixtures().join("before.mr")).unwrap();
    let dir = std::env::temp_dir().join(format!("invalid-dyno-bounds-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    for (minimum, maximum) in [
        ("2.0", "1.0"),
        ("0.0 / 0.0", "1.0"),
        ("0.0", "0.0 / 0.0"),
        ("0.0", "1.0 / 0.0"),
    ] {
        let path = dir.join("engine.mr");
        std::fs::write(&path, source.replace(
            "engine e(name: \"first\")",
            &format!("engine e(name: \"first\", dyno_min_speed: {minimum}, dyno_max_speed: {maximum})"),
        )).unwrap();
        let mut program = compile(&path);
        program.execute().unwrap();
        let header = engine_dump::dump(&mut program);
        for _ in 0..2 {
            let error = build::simulator(&mut program)
                .err()
                .expect("unsafe dyno bounds must fail preflight");
            assert!(error.contains("dyno speed bounds"), "{error}");
            assert_eq!(engine_dump::dump(&mut program), header);
            assert_eq!(program.runtime_error(), None);
        }
        assert!(build::build(&mut program).unwrap().is_some());
    }
    std::fs::remove_dir_all(dir).unwrap();
}

//! The execute gate: a run has to write what the original's run writes.
//!
//! `tools/parity/execute/*.execute` are recorded from `script_reference
//! --execute`, which builds, initializes and executes with the real
//! `NodeProgram` and lets the nodes that write do it. Each fixture here is built
//! and run by the port's own `Program`, and both the text and whether the run
//! succeeded have to match.
//!
//! `tools/parity/run_graph.py --execute` runs the same comparison through the
//! two binaries; this test is the same gate without a C++ build behind it.

use engine_sim_script::lower::Arena;
use engine_sim_script::program::Program;
use engine_sim_script::resolve::load_graph;
use engine_sim_script::Rules;

use std::path::{Path, PathBuf};

fn execute_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/parity/execute")
}

fn fixtures() -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(execute_dir()) else {
        return Vec::new();
    };

    let mut paths: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok())
        .map(|entry| entry.path())
        .filter(|path| path.extension().and_then(|extension| extension.to_str()) == Some("mr"))
        .collect();

    paths.sort();
    paths
}

/// The recorded shape: a status line, `----`, then the raw text.
fn recording(path: &Path) -> (String, String) {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("{}: {}", path.display(), error));

    match text.split_once("\n----\n") {
        Some((status, body)) => (status.to_string(), body.to_string()),
        None => panic!("{}: not a recording", path.display()),
    }
}

/// A `<name>.stdin` beside the script is what `console_in` reads; the gate feeds
/// both sides the same bytes from the same file.
fn fixture_stdin(script: &Path) -> String {
    std::fs::read_to_string(script.with_extension("stdin")).unwrap_or_default()
}

fn run(script: &Path) -> (String, String) {
    run_with_input(script, &fixture_stdin(script))
}

fn run_with_input(script: &Path, input: &str) -> (String, String) {
    let graph = load_graph(&script.to_string_lossy(), &[]).expect("loads");

    let mut arena = Arena::lower(&graph.units);
    arena.set_rules(Rules::Piranha);
    arena.link_imports(&graph.imports);
    arena.resolve_all_definitions();
    arena.check_circular_definitions_all();
    arena.expand_all();

    let mut program = Program::new(arena.build_graph());
    program.set_console_input(input);

    let result = program.execute();

    let status = match result {
        Ok(()) => "status: ok".to_string(),
        Err(message) => format!("status: error: runtime error: {}", message),
    };

    (status, program.console().to_string())
}

#[test]
fn every_execute_fixture_writes_what_the_reference_writes() {
    let fixtures = fixtures();
    assert!(!fixtures.is_empty(), "the execute fixtures are missing");

    let mut checked = 0;
    for fixture in fixtures {
        let expected_path = fixture.with_extension("execute");
        let (expected_status, expected_text) = recording(&expected_path);
        let (status, text) = run(&fixture);

        assert_eq!(
            (status.clone(), text.clone()),
            (expected_status, expected_text),
            "{} runs differently than the reference",
            fixture.display()
        );

        checked += 1;
    }

    assert_eq!(checked, 32, "every execute fixture is checked");
}

/// Probed end-to-end against script_reference --execute with the same reads.mr
/// and stdin bytes. Each console_in instance starts empty; exhausted input
/// succeeds with an empty output, not a runtime error or a repeated prior word.
#[test]
fn console_input_eof_matches_reference() {
    let script = execute_dir().join("reads.mr");
    for (input, expected) in [
        ("", "name: > !?  and "),
        (" \t\n\r", "name: > !?  and "),
        ("Alice", "name: > Alice!?  and "),
        ("Alice\n", "name: > Alice!?  and "),
        ("Alice Bob", "name: > Alice!?  and Bob"),
        ("Alice Bob\n", "name: > Alice!?  and Bob"),
    ] {
        assert_eq!(
            run_with_input(&script, input),
            ("status: ok".to_string(), expected.to_string()),
            "stdin {input:?}"
        );
    }
}

// Reference probes: valid signed division truncates toward zero; zero divisors
// and MIN / -1 terminate with SIGFPE on Linux (C++ undefined behavior). The
// deliberate port policy is a runtime error, never a crash or silent success.
fn integer_division_program(left: &str, right: &str) -> Program {
    let source = format!(
        r#"
node int_channel => __piranha__int {{}}
node string_channel => __piranha__string {{}}
node float_channel => __piranha__float {{}}
node int_literal => __piranha__literal_int {{ alias output __out [int_channel]; }}
node string_literal => __piranha__literal_string {{ alias output __out [string_channel]; }}
node int_negate => __piranha__int_negate {{ input __in [int_channel]; alias output __out [int_channel]; }}
node int_divide => __piranha__int_divide {{
    input __in0 [int_channel]; input __in1 [int_channel]; alias output __out [int_channel];
}}
node int_to_float => __piranha__int_to_float {{ input __in [int_channel]; alias output __out [float_channel]; }}
node float_to_string => __piranha__float_to_string {{ input __in [float_channel]; alias output __out [string_channel]; }}
node console_out => __piranha__console_out {{ input data [string_channel]; }}
console_out before(data: "before|")
console_out result(data: float_to_string(int_to_float(int_divide({left}, {right}))))
console_out after(data: "|after")
"#
    );
    let unit = engine_sim_script::parser::parse_unit("division.mr", &source).unwrap();
    let mut arena = Arena::lower(&[unit]);
    arena.set_rules(Rules::Piranha);
    arena.resolve_all_definitions();
    arena.check_circular_definitions_all();
    arena.expand_all();
    let graph = arena.build_graph();
    assert!(graph.missing_builtins.is_empty());
    Program::new(graph)
}

#[test]
fn invalid_integer_division_fails_execution_without_later_output() {
    for (left, right, message) in [
        ("7", "0", "integer division by zero"),
        ("0", "0", "integer division by zero"),
        ("-7", "0", "integer division by zero"),
        ("0x80000000", "-1", "integer division overflow"),
        // Check propagation through another divide rather than just a conversion.
        ("int_divide(1, 0)", "2", "integer division by zero"),
    ] {
        let mut program = integer_division_program(left, right);
        assert_eq!(
            program.execute(),
            Err(message.to_string()),
            "{left} / {right}"
        );
        assert_eq!(program.runtime_error(), Some(message));
        assert_eq!(program.console(), "before|");
    }
}

#[test]
fn valid_integer_division_preserves_reference_results() {
    for (left, right, expected) in [
        ("7", "3", "2"),
        ("-7", "3", "-2"),
        ("7", "-3", "-2"),
        ("-7", "-3", "2"),
        ("0", "3", "0"),
        ("0x80000000", "1", "-2.14748e+09"),
        ("0x80000000", "2", "-1.07374e+09"),
    ] {
        let mut program = integer_division_program(left, right);
        assert_eq!(program.execute(), Ok(()), "{left} / {right}");
        assert_eq!(program.runtime_error(), None);
        assert_eq!(program.console(), format!("before|{expected}|after"));
    }
}

/// Bounded end-to-end probes of reads.mr confirmed that std::cin skips all
/// six classic-locale whitespace bytes, but not non-ASCII Unicode spaces.
#[test]
fn console_input_uses_classic_locale_word_boundaries() {
    let script = execute_dir().join("reads.mr");
    for (input, expected) in [
        ("\u{b}Alice Bob", "name: > Alice!?  and Bob"),
        ("Alice\u{b}Bob", "name: > Alice!?  and Bob"),
        ("\u{b}\u{b}", "name: > !?  and "),
        (" \t\n\r\u{b}\u{c}Alice\u{b}Bob", "name: > Alice!?  and Bob"),
        ("Alice\u{a0}Bob", "name: > Alice\u{a0}Bob!?  and "),
    ] {
        assert_eq!(
            run_with_input(&script, input),
            ("status: ok".to_string(), expected.to_string()),
            "stdin {input:?}"
        );
    }
}

#[test]
fn disabled_group_does_not_mutate_function_samples() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/toggle_samples.mr");
    let es = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../es");
    let graph = load_graph(&script.to_string_lossy(), &[&es.to_string_lossy()]).unwrap();
    let mut arena = Arena::lower(&graph.units);
    arena.set_rules(Rules::EngineSim);
    arena.link_imports(&graph.imports);
    arena.resolve_all_definitions();
    arena.check_circular_definitions_all();
    arena.expand_all();
    let mut program = Program::new(arena.build_graph());
    assert_eq!(program.execute(), Ok(()));
    let functions = program.function_nodes();
    assert_eq!(functions.len(), 1);
    assert_eq!(program.sample_count(functions[0]), 2);
}

#[test]
fn disabled_group_suppresses_integer_division_errors() {
    // Reference division for these operands is undefined. Test the deliberate
    // port safety policy, not a reference recording of undefined behavior.
    for (left, right) in [("7", "0"), ("0x80000000", "-1")] {
        // Exercise parent-state propagation for an invalid division.
        let unit = engine_sim_script::parser::parse_unit(
            "disabled_division.mr",
            &format!(r#"
node bool_channel => __piranha__bool {{}}
node int_channel => __piranha__int {{}}
node bool_literal => __piranha__literal_bool {{ alias output __out [bool_channel]; }}
node int_literal => __piranha__literal_int {{ alias output __out [int_channel]; }}
node int_negate => __piranha__int_negate {{ input __in [int_channel]; alias output __out [int_channel]; }}
node int_divide => __piranha__int_divide {{ input __in0 [int_channel]; input __in1 [int_channel]; alias output __out [int_channel]; }}
private node Disabled {{
    toggle enable: false;
    int_divide bad({left}, {right})
}}
Disabled skipped()
"#),
        ).unwrap();
        let mut arena = Arena::lower(&[unit]);
        arena.set_rules(Rules::Piranha);
        arena.resolve_all_definitions();
        arena.check_circular_definitions_all();
        arena.expand_all();
        let mut program = Program::new(arena.build_graph());
        assert_eq!(program.execute(), Ok(()));
        assert_eq!(program.runtime_error(), None);
    }
}

/// Reference normal execution and optional optimization disagree here: a
/// disabled modifier leaves the consumer enabled normally, but optimization
/// suppresses it. Pin normal application behavior without blessing either
/// result as optimizer-invariant.
#[test]
fn disabled_modifier_matches_unoptimized_reference() {
    let script = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/modify_disabled.mr");
    let expected = recording(&script.with_extension("execute"));
    assert_eq!(run(&script), expected);
}

/// Generated object dumps matched the original in bounded end-to-end probes.
/// Compare the final curve bit-for-bit and count writes independently, so
/// duplicate mutations cannot hide behind interpolation of identical points.
#[test]
fn modifiers_mutate_function_samples_once_and_match_reference_curves() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/modifier_samples");
    let es = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../es");
    for (name, count) in [
        ("shared", 3),
        ("multiple", 4),
        ("disabled", 0),
        ("nested", 3),
    ] {
        let script = dir.join(format!("{name}.mr"));
        let graph = load_graph(&script.to_string_lossy(), &[&es.to_string_lossy()]).unwrap();
        let mut arena = Arena::lower(&graph.units);
        arena.set_rules(Rules::EngineSim);
        arena.link_imports(&graph.imports);
        arena.resolve_all_definitions();
        arena.check_circular_definitions_all();
        arena.expand_all();
        let built = arena.build_graph();
        assert!(built.missing_builtins.is_empty());
        let mut program = Program::new(built);
        assert_eq!(program.execute(), Ok(()), "{name}");
        let functions = program.function_nodes();
        assert_eq!(functions.len(), 1);
        assert_eq!(program.sample_count(functions[0]), count, "{name}");
        let curve = program.function(functions[0]).expect("generated curve");
        let recording = std::fs::read_to_string(script.with_extension("objects")).unwrap();
        let bits = |text: &str| u64::from_str_radix(text, 16).unwrap();
        let mut samples = 0;
        for line in recording.lines() {
            let fields: Vec<_> = line.split(',').collect();
            match fields[2] {
                "domain" => {
                    let (a, b) = curve.domain();
                    assert_eq!(
                        (a.to_bits(), b.to_bits()),
                        (bits(fields[3]), bits(fields[4])),
                        "{name}"
                    );
                }
                "range" => {
                    let (a, b) = curve.range();
                    assert_eq!(
                        (a.to_bits(), b.to_bits()),
                        (bits(fields[3]), bits(fields[4])),
                        "{name}"
                    );
                }
                "ordered" => assert_eq!(curve.is_ordered(), fields[3] == "1", "{name}"),
                "sample" => {
                    let x = f64::from_bits(bits(fields[4]));
                    assert_eq!(
                        curve.sample_triangle(x).to_bits(),
                        bits(fields[5]),
                        "{name}, x={x}"
                    );
                    samples += 1;
                }
                "selected_vehicle" | "selected_transmission" => {}
                other => panic!("unexpected reference record {other}"),
            }
        }
        assert_eq!(samples, 17);
    }
}

/// Deliberate safe API policy: failure is terminal for a Program. Re-entering
/// after an error must not mistake the failing node's recursion guard for
/// successful completion and execute actions beyond the failure.
#[test]
fn execute_cannot_resume_past_a_runtime_error() {
    let graph = load_graph(&execute_dir().join("throws.mr").to_string_lossy(), &[]).unwrap();
    let mut arena = Arena::lower(&graph.units);
    arena.set_rules(Rules::Piranha);
    arena.link_imports(&graph.imports);
    arena.resolve_all_definitions();
    arena.check_circular_definitions_all();
    arena.expand_all();
    let mut program = Program::new(arena.build_graph());
    for _ in 0..3 {
        assert_eq!(program.execute(), Err("Planned error".to_string()));
        assert_eq!(program.runtime_error(), Some("Planned error"));
        assert_eq!(program.console(), "written before the failure");
    }
    let mut division = integer_division_program("7", "0");
    for _ in 0..3 {
        assert_eq!(
            division.execute(),
            Err("integer division by zero".to_string())
        );
        assert_eq!(division.console(), "before|");
    }
}

//! Bounded generation, validation, and cumulative sample-budget regressions.
use engine_sim_script::{build, lower::Arena, program::Program, resolve::load_graph, Rules};
use std::path::Path;

fn compile(tag: &str, source: &str) -> Program {
    let dir = std::env::temp_dir().join(format!("generated-curves-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("script.mr");
    std::fs::write(&path, source).unwrap();
    let es = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../es");
    let graph = load_graph(&path.to_string_lossy(), &[&es.to_string_lossy()]).unwrap();
    let mut arena = Arena::lower(&graph.units);
    arena.set_rules(Rules::EngineSim);
    arena.link_imports(&graph.imports);
    arena.resolve_all_definitions();
    arena.check_circular_definitions_all();
    arena.expand_all();
    let graph = arena.build_graph();
    assert!(graph.missing_builtins.is_empty());
    std::fs::remove_dir_all(dir).unwrap();
    Program::new(graph)
}

#[test]
fn nan_first_script_sample_can_be_materialized_without_panicking() {
    let mut program = compile(
        "nan-first",
        r#"
import "engine_sim.mr"
function curve(filter_radius: 1.0)
curve.add_sample(0.0 / 0.0, 2.0)
curve.add_sample(1.0, 3.0)
"#,
    );
    program.execute().unwrap();
    let id = program.function_nodes()[0];
    assert_eq!(program.sample_count(id), 2);
    assert_eq!(program.function(id).unwrap().len(), 2);
    assert_eq!(program.runtime_error(), None);
}

#[test]
fn bounded_harmonic_step_counts_are_applied_once() {
    for steps in [6, 7, 16, 100, 2048] {
        let source = format!(
            r#"
import "engine_sim.mr"
harmonic_cam_lobe curve(duration_at_50_thou: 3.0, gamma: 1.0, lift: 0.008, steps: {steps})
"#
        );
        let mut program = compile(&format!("steps-{steps}"), &source);
        let id = program.function_nodes()[0];
        let expected = 2 * steps as usize - 1;
        for _ in 0..3 {
            program.execute().unwrap();
            assert_eq!(program.sample_count(id), expected);
            let curve = program.function(id).unwrap();
            assert_eq!(curve.len(), expected);
            assert!(curve.filter_radius().is_finite());
            if steps > 5 {
                assert!(curve.is_ordered());
                assert!(curve.filter_radius() > 0.0);
                let (a, b) = curve.domain();
                assert_eq!(a, -b);
                for x in [a, a / 2.0, 0.0, b / 2.0, b] {
                    assert!(curve.sample_triangle(x).is_finite());
                    assert!(curve.sample_gaussian(x).is_finite());
                }
            }
        }
    }
}

#[test]
fn invalid_harmonic_actions_fail_without_partial_writes() {
    let huge = format!("{:.1}", f64::MAX);
    let mut cases: Vec<(&str, String, String, String, i32, &str)> = vec![];
    for duration in ["0.0", "-1.0", "1.0 / 0.0", "0.0 / 0.0"] {
        cases.push((
            "duration",
            duration.into(),
            "1.0".into(),
            "0.008".into(),
            8,
            "duration",
        ));
    }
    for gamma in ["0.0", "-1.0", "1.0 / 0.0", "0.0 / 0.0"] {
        cases.push((
            "gamma",
            "3.0".into(),
            gamma.into(),
            "0.008".into(),
            8,
            "gamma",
        ));
    }
    cases.push((
        "tiny-gamma",
        "3.0".into(),
        format!("1.0 / {huge} / 100.0"),
        "0.008".into(),
        8,
        "gamma",
    ));
    let threshold = (50.0 * engine_sim_core::units::THOU).to_string();
    for lift in [
        "0.0",
        "-1.0",
        "0.0001",
        threshold.as_str(),
        "1.0 / 0.0",
        "0.0 / 0.0",
    ] {
        cases.push(("lift", "3.0".into(), "1.0".into(), lift.into(), 8, "lift"));
    }
    for steps in [-3, 0, 1, 4, 5] {
        cases.push((
            "steps",
            "3.0".into(),
            "1.0".into(),
            "0.008".into(),
            steps,
            "steps",
        ));
    }
    for duration in [huge.clone(), format!("1.0 / {huge} / 100.0")] {
        cases.push((
            "derived",
            duration,
            "1.0".into(),
            "0.008".into(),
            8,
            "derived geometry",
        ));
    }
    for (index, (tag, duration, gamma, lift, steps, field)) in cases.into_iter().enumerate() {
        let mut program = compile(
            &format!("invalid-{tag}-{index}"),
            &format!(
                r#"
import "engine_sim.mr"
function curve(filter_radius: 1.0)
curve.add_sample(0.0, 2.0)
_generate_harmonic_cam_lobe(function: curve, duration_at_50_thou: {duration},
    gamma: {gamma}, lift: {lift}, steps: {steps})
curve.add_sample(9.0, 9.0)
"#
            ),
        );
        let id = program.function_nodes()[0];
        let error = program.execute().err().unwrap_or_else(|| panic!("unexpected success: {tag} case {index}, duration={duration}, gamma={gamma}, lift={lift}, steps={steps}"));
        assert!(error.contains(field), "{tag}: {error}");
        for _ in 0..3 {
            assert_eq!(program.sample_count(id), 1, "{tag}");
            assert_eq!(program.sample_writes(), 1);
            assert_eq!(program.function(id).unwrap().filter_radius(), 1.0);
            assert_eq!(program.execute(), Err(error.clone()));
            assert_eq!(program.runtime_error(), Some(error.as_str()));
            assert_eq!(build::build(&mut program).err(), Some(error.clone()));
            assert_eq!(build::simulator(&mut program).err(), Some(error.clone()));
        }
    }
}

#[test]
fn failed_action_does_not_repeat_or_run_later_curve_generation() {
    let mut program = compile(
        "failure-order",
        r#"
import "engine_sim.mr"
harmonic_cam_lobe earlier(duration_at_50_thou: 3.0, lift: 0.008, steps: 8)
engine invalid()
cylinder_bank bank(bore: 0.08, deck_height: 0.2)
bank.add_cylinder(piston: piston(), connecting_rod: connecting_rod(),
    rod_journal: rod_journal(), intake: intake(), exhaust_system: exhaust_system(),
    ignition_wire: ignition_wire())
invalid.add_cylinder_bank(bank)
set_engine(invalid)
harmonic_cam_lobe later(duration_at_50_thou: 3.0, lift: 0.008, steps: 9)
"#,
    );
    let error = program.execute().unwrap_err();
    assert!(error.contains("no crankshaft"), "{error}");
    let counts = |program: &Program| {
        program
            .function_nodes()
            .into_iter()
            .map(|id| program.sample_count(id))
            .collect::<Vec<_>>()
    };
    let before = counts(&program);
    assert!(before.contains(&15));
    assert!(!before.contains(&17));
    for _ in 0..3 {
        assert_eq!(program.execute(), Err(error.clone()));
        assert_eq!(program.runtime_error(), Some(error.as_str()));
        assert_eq!(counts(&program), before);
        assert_eq!(build::build(&mut program).err(), Some(error.clone()));
    }
}

#[test]
fn finite_harmonic_boundaries_match_recorded_reference_curves() {
    let directory = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/harmonic_curves");
    for steps in [6, 7, 16, 100] {
        let path = directory.join(format!("steps_{steps}.mr"));
        let mut program = compile(
            &format!("reference-{steps}"),
            &std::fs::read_to_string(&path).unwrap(),
        );
        program.execute().unwrap();
        let id = program.function_nodes()[0];
        assert_eq!(program.sample_count(id), 2 * steps - 1);
        let curve = program.function(id).unwrap();
        let recording = std::fs::read_to_string(path.with_extension("objects")).unwrap();
        let bits = |text: &str| u64::from_str_radix(text, 16).unwrap();
        let mut probes = 0;
        for line in recording.lines() {
            let fields: Vec<_> = line.split(',').collect();
            match fields[2] {
                "domain" => {
                    let (a, b) = curve.domain();
                    assert_eq!(
                        (a.to_bits(), b.to_bits()),
                        (bits(fields[3]), bits(fields[4]))
                    );
                }
                "range" => {
                    let (a, b) = curve.range();
                    assert_eq!(
                        (a.to_bits(), b.to_bits()),
                        (bits(fields[3]), bits(fields[4]))
                    );
                }
                "ordered" => assert_eq!(curve.is_ordered(), fields[3] == "1"),
                "sample" => {
                    let x = f64::from_bits(bits(fields[4]));
                    assert_eq!(
                        curve.sample_triangle(x).to_bits(),
                        bits(fields[5]),
                        "steps {steps}, x={x}"
                    );
                    probes += 1;
                }
                "selected_vehicle" | "selected_transmission" => {}
                field => panic!("unexpected reference field {field}"),
            }
        }
        assert_eq!(probes, 17);
    }
}

#[test]
fn sample_budget_is_shared_across_actions_and_functions() {
    for (limit, used, succeeds) in [
        (0, 0, false),
        (14, 0, false),
        (15, 15, false),
        (16, 16, false),
        (30, 16, false),
        (31, 31, true),
    ] {
        let mut program = compile(
            &format!("budget-{limit}"),
            r#"
import "engine_sim.mr"
function first(filter_radius: 1.0)
function second(filter_radius: 1.0)
_generate_harmonic_cam_lobe(function: first, duration_at_50_thou: 3.0, gamma: 1.0, lift: 0.008, steps: 8)
first.add_sample(4.0, 0.0)
_generate_harmonic_cam_lobe(function: second, duration_at_50_thou: 3.0, gamma: 1.0, lift: 0.008, steps: 8)
"#,
        );
        program.set_sample_budget(limit).unwrap();
        assert_eq!(program.sample_budget(), limit);
        let result = program.execute();
        assert_eq!(result.is_ok(), succeeds);
        if let Err(error) = &result {
            assert!(error.contains("sample budget exceeded"));
        }
        let counts: Vec<_> = program
            .function_nodes()
            .into_iter()
            .map(|id| program.sample_count(id))
            .collect();
        assert_eq!(counts.iter().sum::<usize>(), used);
        assert_eq!(program.sample_writes(), used);
        assert!(program.set_sample_budget(100).is_err());
        assert_eq!(program.sample_budget(), limit);
        for _ in 0..3 {
            assert_eq!(program.execute(), result);
            assert_eq!(program.sample_writes(), used);
        }
    }
}

#[test]
fn default_budget_can_be_overridden_before_initialization() {
    use engine_sim_script::program::DEFAULT_SAMPLE_BUDGET;
    assert_eq!(DEFAULT_SAMPLE_BUDGET, 10_000);
    for override_budget in [false, true] {
        let mut program = compile(
            &format!("override-{override_budget}"),
            r#"
import "engine_sim.mr"
harmonic_cam_lobe curve(duration_at_50_thou: 3.0, gamma: 1.0, lift: 0.008, steps: 5001)
"#,
        );
        if override_budget {
            program.set_sample_budget(10_001).unwrap();
        }
        let result = program.execute();
        assert_eq!(result.is_ok(), override_budget);
        assert_eq!(
            program.sample_writes(),
            if override_budget { 10_001 } else { 0 }
        );
    }
    let mut empty = Program::new(engine_sim_script::graph::Graph::default());
    empty.set_sample_budget(0).unwrap();
    empty.initialize();
    assert!(empty.set_sample_budget(1).is_err());
    empty.execute().unwrap();
    assert_eq!(empty.sample_writes(), 0);
}

#[test]
fn disabled_generation_neither_validates_nor_spends_budget() {
    let mut program = compile(
        "disabled-budget",
        r#"
import "engine_sim.mr"
private node Disabled {
    toggle enable: false;
    function curve(filter_radius: 1.0)
    curve.add_sample(0.0, 1.0)
    _generate_harmonic_cam_lobe(function: curve, duration_at_50_thou: 0.0,
        gamma: 0.0, lift: 0.0, steps: 5)
}
Disabled disabled()
"#,
    );
    program.set_sample_budget(0).unwrap();
    program.execute().unwrap();
    assert_eq!(program.sample_writes(), 0);
    assert!(program
        .function_nodes()
        .into_iter()
        .all(|id| program.sample_count(id) == 0));
}

#[test]
fn publication_and_inspection_do_not_reset_or_spend_budget() {
    use engine_sim_script::engine_dump;
    let fixture =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/publication/before.mr");
    let source = std::fs::read_to_string(fixture).unwrap();
    let mut baseline = compile("budget-publication-baseline", &source);
    baseline.execute().unwrap();
    let used = baseline.sample_writes();
    assert!(used > 0);
    let mut program = compile("budget-publication", &source);
    program.set_sample_budget(used).unwrap();
    program.execute().unwrap();
    let header = engine_dump::dump(&mut program);
    for _ in 0..3 {
        for id in program.function_nodes() {
            program.function(id);
        }
        assert_eq!(program.sample_writes(), used);
        assert_eq!(engine_dump::dump(&mut program), header);
        program.execute().unwrap();
    }
    assert!(build::build(&mut program).unwrap().is_some());
    assert_eq!(program.sample_writes(), used);

    let mut failed = compile(
        "budget-after-publication",
        &(source + "\ntiming.add_sample(1.0, 0.5)\n"),
    );
    failed.set_sample_budget(used).unwrap();
    let error = failed.execute().unwrap_err();
    assert!(error.contains("sample budget exceeded"));
    assert_eq!(failed.sample_writes(), used);
    assert_eq!(engine_dump::dump(&mut failed), header);
    assert_eq!(build::build(&mut failed).err(), Some(error));
}

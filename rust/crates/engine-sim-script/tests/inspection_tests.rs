//! Optional inspection APIs reject absent IDs and dangling references.
use engine_sim_script::{graph::Graph, lower::Arena, program::Program, resolve::load_graph, Rules};
use std::path::Path;

fn program() -> Program {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let es = root.join("../../../es");
    let graph = load_graph(
        &root
            .join("tests/fixtures/publication/before.mr")
            .to_string_lossy(),
        &[&es.to_string_lossy()],
    )
    .unwrap();
    let mut arena = Arena::lower(&graph.units);
    arena.set_rules(Rules::EngineSim);
    arena.link_imports(&graph.imports);
    arena.resolve_all_definitions();
    arena.check_circular_definitions_all();
    arena.expand_all();
    Program::new(arena.build_graph())
}

#[test]
fn optional_value_inspection_rejects_invalid_ports_and_owners() {
    let empty = Graph::default();
    for id in [0, 1, usize::MAX] {
        assert!(empty.value_of(id).is_none());
    }
    let program = program();
    let graph = program.graph;
    assert!(graph
        .ports
        .iter()
        .enumerate()
        .any(|(id, _)| graph.value_of(id).is_some()));
    for id in [graph.ports.len(), usize::MAX] {
        assert!(graph.value_of(id).is_none());
    }
    for id in 0..graph.ports.len() {
        let mut dangling = graph.clone();
        dangling.ports[id].owner = Some(usize::MAX);
        assert!(dangling.value_of(id).is_none());
    }
}

#[test]
fn optional_value_inspection_tolerates_dangling_input_connections() {
    let mut graph = program().graph;
    for node in &mut graph.nodes {
        for input in &mut node.inputs {
            input.connection = Some(usize::MAX);
        }
    }
    for id in 0..graph.ports.len() {
        let _ = graph.value_of(id);
    }
}

#[test]
fn typed_inspection_wrong_class_matrix_is_side_effect_free() {
    for execute in [false, true] {
        let mut program = program();
        if execute {
            program.execute().unwrap();
        }
        let functions = program.function_nodes();
        let fuels = program.nodes_of_class("fuel");
        let cached = program.context.function_nodes();
        for id in (0..program.graph.nodes.len()).chain([program.graph.nodes.len(), usize::MAX]) {
            if !functions.contains(&id) {
                assert!(program.function(id).is_none());
            }
            if !fuels.contains(&id) {
                assert!(program.fuel(id).is_none());
            }
            if id >= program.graph.nodes.len() {
                assert_eq!(program.sample_count(id), 0);
            }
        }
        assert_eq!(program.runtime_error(), None);
        assert_eq!(program.context.function_nodes(), cached);
        for id in functions {
            assert!(program.function(id).is_some());
        }
        for id in fuels {
            assert!(program.fuel(id).is_some());
        }
        assert_eq!(program.runtime_error(), None);
    }
}

#[test]
fn typed_inspection_tolerates_dangling_parameter_ports() {
    for bad_owner in [false, true] {
        let mut program = program();
        let functions = program.function_nodes();
        let fuels = program.nodes_of_class("fuel");
        for node in &mut program.graph.nodes {
            for input in &mut node.inputs {
                if !bad_owner {
                    input.connection = Some(usize::MAX);
                }
            }
        }
        if bad_owner {
            for port in &mut program.graph.ports {
                port.owner = Some(usize::MAX);
            }
        }
        for id in functions {
            assert!(program.function(id).is_some());
        }
        for id in fuels {
            assert!(program.fuel(id).is_none());
        }
    }
}

#[test]
fn absent_context_inspection_matrix_has_no_generated_side_effects() {
    let context = engine_sim_script::objects::EngineContext::new();
    for id in [0, 1, usize::MAX] {
        assert!(context.function(id).is_none());
        assert!(context.fuel(id).is_none());
        assert!(context.piston(id).is_none());
        assert!(context.rod(id).is_none());
        assert!(context.crankshaft(id).is_none());
        assert!(context.vehicle(id).is_none());
        assert!(context.transmission(id).is_none());
        assert!(context.rod_journal(id).is_none());
        assert!(context.bank(id).is_none());
        assert!(context.intake(id).is_none());
        assert!(context.exhaust(id).is_none());
        assert!(context.impulse_response(id).is_none());
        assert!(context.head(id).is_none());
        assert!(context.ignition_module(id).is_none());
        assert!(context.camshaft(id).is_none());
        assert!(context.valvetrain(id).is_none());
        assert!(context.throttle(id).is_none());
        assert!(context.engine(id).is_none());
        assert!(context.crankshaft_journals(id).is_empty());
        assert!(context.wire_connections(id).is_empty());
        assert!(context.rod_slave_journals(id).is_empty());
        assert_eq!(context.rod_journal_index(id), 0);
        assert_eq!(context.cylinder_index(id, id), 0);
    }
    assert!(context.published_engine().is_none());
    assert!(context.selected_vehicle().is_none());
    assert!(context.selected_transmission().is_none());
    assert!(context.function_nodes().is_empty());
}

#[test]
fn cyclic_optional_value_inspection_is_bounded() {
    let mut graph = program().graph;
    let port = 0;
    let owner = graph.ports[port].owner.unwrap();
    graph.nodes[owner].class = engine_sim_script::graph::NodeClass::Builtin;
    graph.nodes[owner].builtin_name = "__piranha__float_positive".into();
    graph.nodes[owner].inputs = vec![engine_sim_script::graph::InputPort {
        name: "__in".into(),
        connection: Some(port),
        ..Default::default()
    }];
    assert!(graph.value_of(port).is_none());
}

#[test]
fn cached_output_cannot_make_an_absent_owner_valid() {
    let mut graph = program().graph;
    let absent = graph.nodes.len();
    graph
        .outputs
        .insert(absent, engine_sim_script::values::Value::Int(42));
    graph.ports[0].owner = Some(absent);
    assert!(graph.value_of(0).is_none());
}

#[test]
fn value_inspection_depth_boundary_keeps_valid_shorter_chains() {
    use engine_sim_script::graph::{InputPort, NodeClass};
    for depth in [1, 128, 256, 257, 300] {
        let mut graph = program().graph;
        let first = graph
            .ports
            .iter()
            .position(|port| {
                port.owner
                    .is_some_and(|id| matches!(graph.nodes[id].class, NodeClass::Literal(_)))
            })
            .unwrap();
        let expected = graph.value_of(first).unwrap();
        let mut previous = first;
        for _ in 0..depth {
            let mut node = graph.nodes[graph.ports[first].owner.unwrap()].clone();
            node.class = NodeClass::Builtin;
            node.builtin_name = "__piranha__float_positive".into();
            node.inputs = vec![InputPort {
                name: "__in".into(),
                connection: Some(previous),
                ..Default::default()
            }];
            let owner = graph.nodes.len();
            graph.nodes.push(node);
            let mut port = graph.ports[first].clone();
            port.owner = Some(owner);
            previous = graph.ports.len();
            graph.ports.push(port);
        }
        let value = graph.value_of(previous);
        if depth <= 256 {
            assert_eq!(value, Some(expected), "depth {depth}");
        } else {
            assert!(value.is_none(), "depth {depth}");
        }
    }
}

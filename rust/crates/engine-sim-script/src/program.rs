//! `NodeProgram`: the part of the runtime that walks the graph.
//!
//! The value layer ([`crate::values`]) is pull-only, so a program is only
//! needed for the nodes that *do* something when they run: `console_out` writes
//! its input, `throw_runtime_error` turns a flag into a failed run, and the
//! stateful `es_script` classes (M4) will advance state. Everything else has an
//! empty `_evaluate`, which is why `execute` here is short and why the graph's
//! values never depend on it.
//!
//! The walk is `NodeProgram::initialize` plus `Node::evaluate`, step for step:
//!
//! * `initialize` visits the *top level's* nodes and each container's children
//!   through `NodeContainer::_initialize` -- `Node::initialize` itself does not
//!   recurse;
//! * `evaluate` returns early when the node is already evaluated or is being
//!   evaluated (the cycle guard that also makes diamond-shaped graphs evaluate
//!   once), evaluates every connected input's node first, then runs `_evaluate`,
//!   then the nodes behind its output references.
//!
//! `checkEnabled` propagates toggle, dependency and parent-container state before
//! evaluation. What is not here: `optimize`/`markDeadNodes`, and `free`.

use crate::graph::{class_name, Graph, NodeClass};
use crate::objects::{
    ApplicationSettings, CrankData, CylinderRefs, EngineContext, PistonData, RodData,
    RodJournalData, TransmissionData, VehicleData,
};
use crate::values::Value;

use engine_sim_core::constants::pi;
use engine_sim_core::fuel::{Fuel, FuelParameters};
use engine_sim_core::function::Function;
use engine_sim_core::units::THOU;
use engine_sim_core::units::{G, KG, KJ, L};
use engine_sim_maths::Maths;

use std::collections::BTreeMap;

/// Default cumulative script sample-write budget, shared across functions.
/// Configure with [`Program::set_sample_budget`] before initialization/execution.
pub const DEFAULT_SAMPLE_BUDGET: usize = 10_000;

/// What `NodeProgram` owns that is not the graph: run state and the console's
/// text. piranha writes to `std::cout` directly; a library returns it instead.
pub struct Program {
    pub graph: Graph,
    initialized: bool,
    evaluated: Vec<bool>,
    evaluating: Vec<bool>,
    checked_enabled: Vec<bool>,
    enabled: Vec<bool>,
    checked_port_enabled: Vec<bool>,
    port_enabled: Vec<bool>,
    evaluated_ports: Vec<bool>,
    evaluating_ports: Vec<bool>,
    console: String,
    runtime_error: Option<String>,
    /// An execution attempt that failed cannot safely be resumed: node/port
    /// recursion guards and partially applied actions are not rolled back.
    execution_error: Option<String>,
    published_engine: Option<crate::build::BuiltEngine>,
    pub(crate) published_header: Option<Vec<String>>,
    /// The samples `add_sample` pushed onto each `function` node. The node holds
    /// them, the generated `Function` reads them, and the order they arrive in is
    /// the order the actions run in.
    samples: BTreeMap<usize, Vec<(f64, f64)>>,
    sample_budget: usize,
    sample_writes: usize,
    /// `FunctionNode::setFilterRadius`, which a generator (`generate_harmonic_
    /// cam_lobe` does) calls after the node read its `filter_radius` input.
    filter_radius: BTreeMap<usize, f64>,
    /// The objects the data nodes generate, one per node.
    pub context: EngineContext,
    /// `Compiler::output()->applicationSettings`, written by the settings action.
    pub settings: ApplicationSettings,
    /// What this run's standard input holds, and how much of it `console_in` has
    /// consumed. The application never reads it; the piranha rules do.
    console_input: String,
    console_position: usize,
}

impl Program {
    pub fn new(graph: Graph) -> Program {
        let count = graph.nodes.len();
        let ports = graph.ports.len();
        Program {
            graph,
            initialized: false,
            evaluated: vec![false; count],
            evaluating: vec![false; count],
            checked_enabled: vec![false; count],
            enabled: vec![true; count],
            checked_port_enabled: vec![false; ports],
            port_enabled: vec![true; ports],
            evaluated_ports: vec![false; ports],
            evaluating_ports: vec![false; ports],
            console: String::new(),
            runtime_error: None,
            execution_error: None,
            published_engine: None,
            published_header: None,
            samples: BTreeMap::new(),
            sample_budget: DEFAULT_SAMPLE_BUDGET,
            sample_writes: 0,
            filter_radius: BTreeMap::new(),
            context: EngineContext::new(),
            settings: ApplicationSettings::default(),
            console_input: String::new(),
            console_position: 0,
        }
    }

    /// Set the cumulative sample-write limit before `initialize` or `execute`.
    /// Zero forbids writes. Both add_sample and harmonic generation share it;
    /// publication and cached inspection do not replenish or spend it.
    /// Increasing it permits more work, including costly sorted materialization.
    pub fn set_sample_budget(&mut self, max_samples: usize) -> Result<(), String> {
        if self.initialized {
            return Err("the sample budget must be set before initialization".to_string());
        }
        self.sample_budget = max_samples;
        Ok(())
    }

    pub fn sample_budget(&self) -> usize {
        self.sample_budget
    }

    /// Successful script sample writes, not cache copies or inspections.
    pub fn sample_writes(&self) -> usize {
        self.sample_writes
    }

    fn checked_sample_writes(&self, additional: usize) -> Result<usize, String> {
        self.sample_writes
            .checked_add(additional)
            .filter(|&total| total <= self.sample_budget)
            .ok_or_else(|| {
                format!(
                    "sample budget exceeded (limit {}, used {}, requested {})",
                    self.sample_budget, self.sample_writes, additional
                )
            })
    }

    /// The standard input a `console_in` node reads from. The application leaves
    /// it empty; the harness fills it so a run is reproducible.
    pub fn set_console_input(&mut self, text: impl Into<String>) {
        self.console_input = text.into();
        self.console_position = 0;
    }

    /// `std::cin >> std::string`: skip whitespace, then take the run of
    /// non-whitespace that follows. At end of input it yields an empty string:
    /// each ConsoleInputNode's target starts empty and is evaluated once, so
    /// failed extraction leaves that node's empty target unchanged. This does
    /// not model repeated extraction into a previously populated C++ string.
    fn next_console_word(&mut self) -> String {
        let text = self.console_input.as_bytes();
        let mut at = self.console_position;

        // std::cin's classic-locale ctype includes vertical tab, unlike
        // Rust's is_ascii_whitespace. Use the same six-byte set both here
        // and when finding the end of the word.
        while at < text.len() && matches!(text[at], b' ' | b'\t'..=b'\r') {
            at += 1;
        }

        let start = at;

        while at < text.len() && !matches!(text[at], b' ' | b'\t'..=b'\r') {
            at += 1;
        }

        self.console_position = at;

        self.console_input[start..at].to_string()
    }

    /// Everything `console_out` has written so far.
    pub fn console(&self) -> &str {
        &self.console
    }

    pub fn runtime_error(&self) -> Option<&str> {
        self.runtime_error.as_deref()
    }

    /// `NodeProgram::initialize`: the top level's nodes, and every container's
    /// children in order.
    pub fn initialize(&mut self) {
        if self.initialized {
            return;
        }

        if let Some(root) = self.graph.root {
            self.initialize_container(root);
        }

        self.initialized = true;
    }

    fn initialize_container(&mut self, container: usize) {
        for node in self.graph.node(container).nodes.clone() {
            self.initialize_node(node);
        }

        for child in self.graph.node(container).children.clone() {
            self.initialize_container(child);
        }
    }

    /// `Node::initialize`: `_initialize`, then the port registrations. The ports
    /// already exist on a built graph, so only the flag and the classes'
    /// `_initialize` state can matter.
    fn initialize_node(&mut self, node: usize) {
        if self.graph.node(node).initialized {
            return;
        }

        self.graph.nodes[node].initialized = true;
    }

    /// `NodeProgram::execute`: one pass over the top level, in order. `Err` is
    /// the original's `false`, with the message `throwError` recorded.
    /// Failure is terminal for this Program: retry returns the same error
    /// without resuming partially evaluated nodes or applying later actions.
    pub fn execute(&mut self) -> Result<(), String> {
        if let Some(error) = &self.execution_error {
            return Err(error.clone());
        }
        self.initialize();

        let Some(root) = self.graph.root else {
            return Ok(());
        };

        // The top level's nodes, in order. A container node reaches its own
        // nodes through `_evaluate` (see `run`), and every other container is
        // reached through the *dependency* of an input, so this is the whole
        // walk -- there is no second pass over containers that "nothing ran".
        for node in self.graph.node(root).nodes.clone() {
            if let Err(error) = self.evaluate(node) {
                self.runtime_error = Some(error.clone());
                self.execution_error = Some(error.clone());
                return Err(error);
            }
        }

        Ok(())
    }

    /// `Node::evaluate`.
    fn evaluate(&mut self, node: usize) -> Result<(), String> {
        if self.evaluated[node] || self.evaluating[node] {
            return Ok(());
        }

        self.evaluating[node] = true;
        self.check_enabled(node)?;
        if !self.enabled[node] {
            return Ok(());
        }

        // `(*node)->evaluate()` for every connected input: the node that owns
        // the output a port is wired to runs first.
        let inputs = self.graph.node(node).inputs.clone();
        for input in &inputs {
            // `Node::evaluate`: the input's dependency runs before the node the
            // port is wired to. A data node's object input is the reachable case:
            // the dependency is the container the object was declared in, and
            // running it is what lets that container's `add_sample`s run at all.
            if let Some(dependency) = input.dependency {
                self.evaluate(dependency)?;
            }

            if let Some(port) = input.connection {
                self.evaluate_port(port)?;
            }
        }

        self.run(node)?;

        // `m_outputReferences`' `nodeOutput`s.
        for reference in self.graph.node(node).output_references.clone() {
            if let Some(port) = reference.port {
                self.evaluate_port(port)?;
            }
            if let Some(node_output) = reference.node_output {
                self.evaluate(node_output)?;
            }
        }

        self.evaluated[node] = true;
        self.evaluating[node] = false;

        Ok(())
    }

    /// `NodeOutput::evaluate`: an output has its own recursion/memoization
    /// state. Its modify connections run before its producer, including when
    /// a container reaches the output through an output reference.
    fn evaluate_port(&mut self, port: usize) -> Result<(), String> {
        if self.evaluated_ports[port] || self.evaluating_ports[port] {
            return Ok(());
        }
        self.evaluating_ports[port] = true;
        // Builtin output inputs mirror the producer's registered inputs.
        if let Some(owner) = self.graph.port(port).owner {
            if self.graph.node(owner).class == NodeClass::Builtin {
                for input in self.graph.node(owner).inputs.clone() {
                    if let Some(connection) = input.connection {
                        self.evaluate_port(connection)?;
                    }
                }
            }
        }
        for modifier in self.graph.port(port).modify_connections.clone() {
            self.evaluate(modifier)?;
        }
        if let Some(owner) = self.graph.port(port).owner {
            self.evaluate(owner)?;
        }
        self.evaluated_ports[port] = true;
        Ok(())
    }

    /// `Node::checkEnabled`: memoize before recursion (as in the reference),
    /// check dependencies, compute the toggle, then inherit parent state.
    fn check_enabled(&mut self, node: usize) -> Result<(), String> {
        if self.checked_enabled[node] {
            return Ok(());
        }
        self.checked_enabled[node] = true;
        let inputs = self.graph.node(node).inputs.clone();
        for input in &inputs {
            if let Some(dependency) = input.dependency {
                self.check_enabled(dependency)?;
                if !self.enabled[dependency] {
                    self.enabled[node] = false;
                    continue;
                }
            }
            if let Some(port) = input.connection {
                self.check_port_enabled(port)?;
                if !self.port_enabled[port] {
                    self.enabled[node] = false;
                }
            }
        }

        // registerInput stores the last toggle as m_enableInput.
        if let Some(input) = inputs.iter().rev().find(|input| input.enable) {
            let dependency_disabled = input.dependency.is_some_and(|d| !self.enabled[d]);
            if !dependency_disabled {
                if let Some(port) = input.connection {
                    self.evaluate_port(port)?;
                    if matches!(self.graph.value_of(port), Some(Value::Bool(false))) {
                        self.enabled[node] = false;
                    }
                }
            }
        }
        if let Some(parent) = self.graph.node(node).container {
            self.check_enabled(parent)?;
            if !self.enabled[parent] {
                self.enabled[node] = false;
            }
        }
        Ok(())
    }

    /// NodeOutput enable state includes its producing node and modify actions.
    fn check_port_enabled(&mut self, port: usize) -> Result<(), String> {
        if self.checked_port_enabled[port] {
            return Ok(());
        }
        self.checked_port_enabled[port] = true;
        for modifier in self.graph.port(port).modify_connections.clone() {
            self.check_enabled(modifier)?;
            if !self.enabled[modifier] {
                self.port_enabled[port] = false;
            }
        }
        if let Some(owner) = self.graph.port(port).owner {
            self.check_enabled(owner)?;
            if !self.enabled[owner] {
                self.port_enabled[port] = false;
            }
        }
        Ok(())
    }

    /// `Node::_evaluate`, for the classes that have one.
    fn run(&mut self, node: usize) -> Result<(), String> {
        let data = self.graph.node(node);

        match data.class {
            // `NodeContainer::_evaluate`: a container node *is* the container it
            // owns -- `aContainerNode.nodes` are the nodes inside it -- so running
            // it runs them, in order, and a failure anywhere in them fails it.
            NodeClass::Container => {
                for node in self.graph.node(node).nodes.clone() {
                    self.evaluate(node)?;
                }

                return Ok(());
            }

            NodeClass::Builtin => {}

            _ => return Ok(()),
        }

        let Some(class) = class_name(&data.builtin_name) else {
            return Ok(());
        };

        match class {
            "int_divide" => {
                // The reference's native signed division is undefined for
                // these operands (both faulted in the bounded Linux probe).
                // Fail the run explicitly instead of silently losing the
                // output when the value layer's checked_div returns None.
                let message = match (self.input(node, "__in0"), self.input(node, "__in1")) {
                    (Some(Value::Int(_)), Some(Value::Int(0))) => Some("integer division by zero"),
                    (Some(Value::Int(i32::MIN)), Some(Value::Int(-1))) => {
                        Some("integer division overflow")
                    }
                    _ => None,
                };
                if let Some(message) = message {
                    self.runtime_error = Some(message.to_string());
                    return Err(message.to_string());
                }
                Ok(())
            }
            "console_out" => {
                if let Some(value) = self.input(node, "data") {
                    self.console.push_str(&value.text());
                }

                Ok(())
            }

            // `ConsoleInputNode::_evaluate`: write the prompt, read one word from
            // standard input, and put it in the node's `raw_input` output. This is
            // the one node whose value cannot be derived from its inputs.
            "console_in" => {
                let prompt = self
                    .input(node, "prompt")
                    .map(|value| value.text())
                    .unwrap_or_default();

                self.console.push_str(&prompt);

                let word = self.next_console_word();

                self.graph.outputs.insert(node, Value::Text(word));

                Ok(())
            }

            "throw_runtime_error" => {
                let throws = matches!(self.input(node, "throw"), Some(Value::Bool(true)));
                if throws {
                    let message = "Planned error".to_string();
                    self.runtime_error = Some(message.clone());
                    return Err(message);
                }

                Ok(())
            }

            // `AddSampleNode::_evaluate`: read the point, then push it onto the
            // node it references -- the function is generated later, from these.
            "add_sample" => {
                let x = self.number(node, "x");
                let y = self.number(node, "y");

                if let (Some(x), Some(y), Some(function)) =
                    (x, y, self.object_source(node, "function"))
                {
                    let total = self.checked_sample_writes(1)?;
                    let points = self.samples.entry(function).or_default();
                    points
                        .try_reserve(1)
                        .map_err(|_| "could not reserve script samples")?;
                    points.push((x, y));
                    self.sample_writes = total;
                }

                Ok(())
            }

            // `GenerateHarmonicCamLobeNode::_evaluate`: a symmetric lobe profile
            // written straight into the node's sample list, then the node's filter
            // radius set to the step -- after the node had read its input.
            "generate_harmonic_cam_lobe" => {
                let duration = self.number(node, "duration_at_50_thou").unwrap_or(0.0);
                let gamma = self.number(node, "gamma").unwrap_or(1.0);
                let lift = self.number(node, "lift").unwrap_or(300.0);
                let steps = self.int(node, "steps").unwrap_or(100);

                if let Some(target) = self.object_source(node, "function") {
                    if !duration.is_finite() || duration <= 0.0 {
                        return Err("harmonic cam duration must be finite and positive".to_string());
                    }
                    if !gamma.is_finite() || gamma <= 0.0 || !(1.0 / gamma).is_finite() {
                        return Err("harmonic cam gamma must be finite and positive with a finite reciprocal".to_string());
                    }
                    if !lift.is_finite() || lift <= 50.0 * THOU {
                        return Err(
                            "harmonic cam lift must be finite and exceed 50 thou".to_string()
                        );
                    }
                    if steps <= 5 {
                        return Err("harmonic cam steps must exceed five".to_string());
                    }
                    let count = (steps as usize)
                        .checked_mul(2)
                        .and_then(|n| n.checked_sub(1))
                        .ok_or("harmonic cam sample count overflows the address space")?;
                    // Check before allocation or looping, including enormous i32 requests.
                    let total = self.checked_sample_writes(count)?;
                    let angle = duration / 4.0;
                    let s = Maths::powf(2.0 * 50.0 * THOU / lift, 1.0 / gamma) - 1.0;
                    let k = Maths::acos(s) / angle;
                    let extents = pi() / k;
                    let step = extents / (steps as f64 - 5.0);

                    let max_x = (steps - 1) as f64 * step;
                    if !angle.is_finite()
                        || angle <= 0.0
                        || !s.is_finite()
                        || !k.is_finite()
                        || k <= 0.0
                        || !extents.is_finite()
                        || extents <= 0.0
                        || !step.is_finite()
                        || step <= 0.0
                        || !(step * 3.0).is_finite()
                        || !max_x.is_finite()
                        || !(2.0 * max_x).is_finite()
                    {
                        return Err(
                            "harmonic cam derived geometry must be finite and positive".to_string()
                        );
                    }
                    // Stage points: even an unexpected non-finite evaluation must
                    // not partially mutate the target curve or spend its budget.
                    let mut generated = Vec::new();
                    generated
                        .try_reserve(count)
                        .map_err(|_| "could not reserve harmonic cam samples")?;
                    for i in 0..steps {
                        if i == 0 {
                            generated.push((0.0, lift));
                        } else {
                            let x = i as f64 * step;
                            let value = if x >= extents {
                                0.0
                            } else {
                                lift * Maths::powf(0.5 + 0.5 * Maths::cos(k * x), gamma)
                            };

                            if !x.is_finite() || !value.is_finite() {
                                return Err(
                                    "harmonic cam generated a non-finite sample".to_string()
                                );
                            }
                            generated.push((x, value));
                            generated.push((-x, value));
                        }
                    }

                    let points = self.samples.entry(target).or_default();
                    points
                        .try_reserve(generated.len())
                        .map_err(|_| "could not reserve script samples")?;
                    points.extend(generated);
                    self.filter_radius.insert(target, step);
                    self.sample_writes = total;
                }

                Ok(())
            }

            // `PistonNode::_evaluate`: the five numbers it holds. The `Piston`
            // itself is the action's (`add_cylinder`), which stamps in the bank,
            // the rod and the cylinder index.
            "piston" => {
                self.context.set_piston(
                    node,
                    PistonData {
                        mass: self.number(node, "mass").unwrap_or(0.0),
                        blowby_flow_coefficient: self.number(node, "blowby").unwrap_or(0.0),
                        compression_height: self.number(node, "compression_height").unwrap_or(0.0),
                        wrist_pin_position: self.number(node, "wrist_pin_position").unwrap_or(0.0),
                        displacement: self.number(node, "displacement").unwrap_or(0.0),
                    },
                );

                Ok(())
            }

            // `ConnectingRodNode::_evaluate`: five numbers, and the rod journal
            // count is stamped in by the crankshaft that gathers them.
            "connecting_rod" => {
                self.context.set_rod(
                    node,
                    RodData {
                        mass: self.number(node, "mass").unwrap_or(0.0),
                        moment_of_inertia: self.number(node, "moment_of_inertia").unwrap_or(0.0),
                        center_of_mass: self.number(node, "center_of_mass").unwrap_or(0.0),
                        length: self.number(node, "length").unwrap_or(0.0),
                        slave_throw: self.number(node, "slave_throw").unwrap_or(0.0),
                    },
                );

                Ok(())
            }

            // `CrankshaftNode::_evaluate`: eight numbers; the journal count is
            // whatever the `add_rod_journal` actions put on it.
            "crankshaft" => {
                self.context.set_crankshaft(
                    node,
                    CrankData {
                        throw: self.number(node, "throw").unwrap_or(0.0),
                        flywheel_mass: self.number(node, "flywheel_mass").unwrap_or(0.0),
                        mass: self.number(node, "mass").unwrap_or(0.0),
                        friction_torque: self.number(node, "friction_torque").unwrap_or(0.0),
                        moment_of_inertia: self.number(node, "moment_of_inertia").unwrap_or(0.0),
                        position_x: self.number(node, "position_x").unwrap_or(0.0),
                        position_y: self.number(node, "position_y").unwrap_or(0.0),
                        tdc: self.number(node, "tdc").unwrap_or(0.0),
                    },
                );

                Ok(())
            }

            // `VehicleNode::_evaluate`: six numbers.
            "vehicle" => {
                self.context.set_vehicle(
                    node,
                    VehicleData {
                        mass: self.number(node, "mass").unwrap_or(0.0),
                        drag_coefficient: self.number(node, "drag_coefficient").unwrap_or(0.0),
                        cross_sectional_area: self
                            .number(node, "cross_sectional_area")
                            .unwrap_or(0.0),
                        diff_ratio: self.number(node, "diff_ratio").unwrap_or(0.0),
                        tire_radius: self.number(node, "tire_radius").unwrap_or(0.0),
                        rolling_resistance: self.number(node, "rolling_resistance").unwrap_or(0.0),
                    },
                );

                Ok(())
            }

            // `TransmissionNode::_evaluate`: one number. The ratios arrive later,
            // one per `add_gear`.
            "transmission" => {
                let previous = self.context.transmission(node).cloned().unwrap_or_default();

                self.context.set_transmission(
                    node,
                    TransmissionData {
                        max_clutch_torque: self
                            .number(node, "max_clutch_torque")
                            .unwrap_or(previous.max_clutch_torque),
                        gear_ratios: previous.gear_ratios,
                    },
                );

                Ok(())
            }

            // `AddGearNode::_evaluate`: `readAllInputs` then `addGear` on the
            // transmission the input names, in evaluation order.
            "add_gear" => {
                if let (Some(ratio), Some(target)) = (
                    self.number(node, "ratio"),
                    self.object_source(node, "transmission"),
                ) {
                    self.context.add_gear(target, ratio);
                }

                Ok(())
            }

            // `SetVehicleNode::_evaluate`: the application drives the vehicle the
            // script published, not the one it falls back to.
            "set_vehicle" => {
                if let Some(target) = self.object_source(node, "vehicle") {
                    self.context.select_vehicle(target);
                }

                Ok(())
            }

            // `SetTransmissionNode::_evaluate`, the same way.
            "set_transmission" => {
                if let Some(target) = self.object_source(node, "transmission") {
                    self.context.select_transmission(target);
                }

                Ok(())
            }

            // `RodJournalNode::_evaluate`: one angle; the crankshaft and the rod
            // are stamped onto it by the actions.
            "rod_journal" => {
                let mut journal = *self
                    .context
                    .rod_journal(node)
                    .unwrap_or(&RodJournalData::default());
                journal.angle = self.number(node, "angle").unwrap_or(0.0);
                self.context.set_rod_journal(node, journal);

                Ok(())
            }

            // `AddRodJournalNode::_evaluate`: the journal joins this crankshaft's
            // list, in the order the actions run.
            "add_rod_journal" => {
                if let (Some(crankshaft), Some(journal)) = (
                    self.object_source(node, "crankshaft"),
                    self.object_source(node, "rod_journal"),
                ) {
                    self.context.attach_rod_journal(crankshaft, journal);
                }

                Ok(())
            }

            // `AddCylinderNode::_evaluate`: the bank takes the seven objects and
            // two numbers, in order; the bank's cylinder count is that list.
            "add_cylinder" => {
                let cylinder = CylinderRefs {
                    piston: self.object_source(node, "piston"),
                    rod: self.object_source(node, "connecting_rod"),
                    rod_journal: self.object_source(node, "rod_journal"),
                    intake: self.object_source(node, "intake"),
                    exhaust: self.object_source(node, "exhaust_system"),
                    sound_attenuation: self.number(node, "sound_attenuation").unwrap_or(1.0),
                    primary_length: self.number(node, "primary_length").unwrap_or(0.0),
                };

                if let Some(bank) = self.object_source(node, "cylinder_bank") {
                    let index = self.context.add_cylinder(bank, cylinder);

                    // `CylinderBankNode::addCylinder` ends with
                    // `wire->connect(this, getCylinderCount() - 1)`.
                    if let Some(wire) = self.object_source(node, "ignition_wire") {
                        self.context.connect_wire(wire, bank, index);
                    }
                }

                Ok(())
            }

            // `CylinderBankNode::_evaluate`: six numbers; the cylinder count and
            // the index are `buildEngine`'s.
            "cylinder_bank" => {
                let mut bank = crate::objects::BankData {
                    angle: self.number(node, "angle").unwrap_or(0.0),
                    bore: self.number(node, "bore").unwrap_or(0.0),
                    deck_height: self.number(node, "deck_height").unwrap_or(0.0),
                    position_x: self.number(node, "position_x").unwrap_or(0.0),
                    position_y: self.number(node, "position_y").unwrap_or(0.0),
                    display_depth: self.number(node, "display_depth").unwrap_or(0.0),
                    ..Default::default()
                };

                // The cylinders and the head survive a re-evaluation.
                if let Some(existing) = self.context.bank(node) {
                    bank.cylinders = existing.cylinders.clone();
                    bank.head = existing.head;
                }

                self.context.set_bank(node, bank);

                Ok(())
            }

            // `SetCylinderHeadNode::_evaluate`: the bank takes one head, and a
            // second one fails the run.
            "set_cylinder_head" => {
                if let (Some(bank), Some(head)) = (
                    self.object_source(node, "bank"),
                    self.object_source(node, "head"),
                ) {
                    if let Err(message) = self.context.set_cylinder_head(bank, head) {
                        let message = message.to_string();
                        self.runtime_error = Some(message.clone());
                        return Err(message);
                    }
                }

                Ok(())
            }

            // `SetApplicationSettingsNode::_evaluate`: `readAllInputs` then the
            // whole struct replaces the output's, so an unconnected input keeps
            // the header's default.
            "set_application_settings" => {
                let mut settings = ApplicationSettings::default();

                if let Some(value) = self.text(node, "power_units") {
                    settings.power_units = value;
                }
                if let Some(value) = self.text(node, "torque_units") {
                    settings.torque_units = value;
                }
                if let Some(value) = self.text(node, "speed_units") {
                    settings.speed_units = value;
                }
                if let Some(value) = self.text(node, "pressure_units") {
                    settings.pressure_units = value;
                }
                if let Some(value) = self.text(node, "boost_units") {
                    settings.boost_units = value;
                }

                settings.start_fullscreen = matches!(
                    self.input(node, "start_fullscreen"),
                    Some(Value::Bool(true))
                );

                let colors = [
                    ("color_background", 0x0E1012),
                    ("color_foreground", 0xFFFFFF),
                    ("color_shadow", 0x0E1012),
                    ("color_highlight1", 0xEF4545),
                    ("color_highlight2", 0xFFFFFF),
                    ("color_pink", 0xF394BE),
                    ("color_red", 0xEE4445),
                    ("color_orange", 0xF4802A),
                    ("color_yellow", 0xFDBD2E),
                    ("color_blue", 0x77CEE0),
                    ("color_green", 0xBDD869),
                ];

                for (name, default) in colors {
                    if let Some(value) = self.int(node, name) {
                        settings.set_color(name, value);
                    } else {
                        settings.set_color(name, default);
                    }
                }

                self.settings = settings;

                Ok(())
            }

            // The data nodes. Each copies its inputs into the parameters its
            // `generate` will hand to the part, so nothing is computed yet.
            "intake" => {
                let mut intake = crate::objects::IntakeData::default();

                for (port, slot) in [
                    ("plenum_volume", &mut intake.volume),
                    ("plenum_cross_section_area", &mut intake.cross_section_area),
                    ("intake_flow_rate", &mut intake.input_flow_k),
                    ("idle_flow_rate", &mut intake.idle_flow_k),
                    ("runner_flow_rate", &mut intake.runner_flow_rate),
                    ("molecular_afr", &mut intake.molecular_afr),
                    (
                        "idle_throttle_plate_position",
                        &mut intake.idle_throttle_plate_position,
                    ),
                    ("runner_length", &mut intake.runner_length),
                    ("velocity_decay", &mut intake.velocity_decay),
                ] {
                    if let Some(value) = self.number(node, port) {
                        *slot = value;
                    }
                }

                self.context.intake_mut(node).clone_from(&intake);

                Ok(())
            }

            "exhaust_system" => {
                let mut exhaust = crate::objects::ExhaustData::default();

                for (port, slot) in [
                    ("length", &mut exhaust.length),
                    (
                        "collector_cross_section_area",
                        &mut exhaust.collector_cross_section_area,
                    ),
                    ("outlet_flow_rate", &mut exhaust.outlet_flow_rate),
                    ("primary_tube_length", &mut exhaust.primary_tube_length),
                    ("primary_flow_rate", &mut exhaust.primary_flow_rate),
                    ("audio_volume", &mut exhaust.audio_volume),
                    ("velocity_decay", &mut exhaust.velocity_decay),
                ] {
                    if let Some(value) = self.number(node, port) {
                        *slot = value;
                    }
                }

                exhaust.impulse_response = self.object_source(node, "impulse_response");
                self.context.exhaust_mut(node).clone_from(&exhaust);

                Ok(())
            }

            // `ImpulseResponseNode`: the one `es_script` class that reads the
            // filesystem, and it reads it late -- `generate` resolves the
            // filename against the directory of the unit that wrote the node.
            "impulse_response" => {
                let mut response = crate::objects::ImpulseResponseData::default();

                if let Some(filename) = self.text(node, "filename") {
                    let unit_path = self
                        .graph
                        .nodes
                        .get(node)
                        .and_then(|node| node.unit_path.as_deref());

                    response.filename = crate::paths::resolve(unit_path, &filename);
                }

                if let Some(volume) = self.number(node, "volume") {
                    response.volume = volume;
                }

                self.context.set_impulse_response(node, response);

                Ok(())
            }

            // `CylinderHeadNode::_evaluate` reads its inputs and then clears the
            // four object pointers, so only the numbers survive on the node.
            "cylinder_head" => {
                let mut head = crate::objects::HeadData::default();

                for (port, slot) in [
                    ("chamber_volume", &mut head.combustion_chamber_volume),
                    ("intake_runner_volume", &mut head.intake_runner_volume),
                    (
                        "intake_runner_cross_section_area",
                        &mut head.intake_runner_cross_section_area,
                    ),
                    ("exhaust_runner_volume", &mut head.exhaust_runner_volume),
                    (
                        "exhaust_runner_cross_section_area",
                        &mut head.exhaust_runner_cross_section_area,
                    ),
                ] {
                    if let Some(value) = self.number(node, port) {
                        *slot = value;
                    }
                }

                head.flip_display = self
                    .number(node, "flip_display")
                    .map(|v| v != 0.0)
                    .unwrap_or(false);
                head.intake_port_flow = self.object_source(node, "intake_port_flow");
                head.exhaust_port_flow = self.object_source(node, "exhaust_port_flow");
                head.valvetrain = self.object_source(node, "valvetrain");

                self.context.head_mut(node).clone_from(&head);

                Ok(())
            }

            // `IgnitionModuleNode`: its parameters, plus the posts the wire
            // actions hang on it. `generate` is what turns those into a firing
            // order, so nothing is resolved here.
            "ignition_module" => {
                let mut module = crate::objects::IgnitionModuleData::default();

                module.timing_curve = self.object_source(node, "timing_curve");
                module.rev_limit = self.number(node, "rev_limit").unwrap_or(module.rev_limit);
                module.limiter_duration = self
                    .number(node, "limiter_duration")
                    .unwrap_or(module.limiter_duration);

                self.context.ignition_module_mut(node).clone_from(&module);

                Ok(())
            }

            // `ConnectIgnitionWireNode`? The wire posts belong to the module.
            "connect_ignition_wire" => {
                if let (Some(module), Some(wire)) = (
                    self.object_source(node, "ignition_module"),
                    self.object_source(node, "wire"),
                ) {
                    let angle = self.number(node, "angle").unwrap_or(0.0);
                    self.context
                        .ignition_module_mut(module)
                        .posts
                        .push((wire, angle));
                }

                Ok(())
            }

            // `CamshaftNode::_evaluate`: two numbers and the lobe profile; the
            // lobes themselves are `add_lobe`'s.
            "camshaft" => {
                let mut camshaft = crate::objects::CamshaftData {
                    advance: self.number(node, "advance").unwrap_or(0.0),
                    base_radius: self.number(node, "base_radius").unwrap_or(0.0),
                    lobe_profile: self.object_source(node, "lobe_profile"),
                    lobes: Vec::new(),
                };

                camshaft.lobes = self
                    .context
                    .camshaft(node)
                    .map(|camshaft| camshaft.lobes.clone())
                    .unwrap_or_default();

                self.context.camshaft_mut(node).clone_from(&camshaft);

                Ok(())
            }

            // `AddLobeNode::_evaluate`: one more centreline, in order.
            "add_lobe" => {
                if let Some(camshaft) = self.object_source(node, "camshaft") {
                    let centerline = self.number(node, "centerline").unwrap_or(0.0);
                    self.context.camshaft_mut(camshaft).lobes.push(centerline);
                }

                Ok(())
            }

            "standard_valvetrain" => {
                self.context.set_valvetrain(
                    node,
                    crate::objects::ValvetrainData::Standard {
                        intake_camshaft: self.object_source(node, "intake_camshaft"),
                        exhaust_camshaft: self.object_source(node, "exhaust_camshaft"),
                    },
                );

                Ok(())
            }

            "vtec_valvetrain" => {
                self.context.set_valvetrain(
                    node,
                    crate::objects::ValvetrainData::Vtec {
                        intake_camshaft: self.object_source(node, "intake_camshaft"),
                        exhaust_camshaft: self.object_source(node, "exhaust_camshaft"),
                        vtec_intake_camshaft: self.object_source(node, "vtec_intake_camshaft"),
                        vtec_exhaust_camshaft: self.object_source(node, "vtec_exhaust_camshaft"),
                        min_rpm: self.number(node, "min_rpm").unwrap_or(0.0),
                        min_speed: self.number(node, "min_speed").unwrap_or(0.0),
                        min_throttle_position: self
                            .number(node, "min_throttle_position")
                            .unwrap_or(0.0),
                        manifold_vacuum: self.number(node, "manifold_vacuum").unwrap_or(0.0),
                    },
                );

                Ok(())
            }

            // `DirectThrottleLinkageNode::_evaluate` reads its one input;
            // `generate` turns it into the throttle object, in `build`.
            "direct_throttle_linkage" => {
                self.context.set_throttle(
                    node,
                    crate::objects::ThrottleData::Linkage {
                        gamma: self.number(node, "gamma").unwrap_or(0.0),
                    },
                );

                Ok(())
            }

            // `GovernorNode::_evaluate` reads its seven inputs; the port names
            // are the builtin's (`min_v`/`max_v`, not the struct's), and the
            // fallbacks are the es layer's port defaults in
            // `es/objects/objects.mr` -- every script reaches this builtin
            // through that wrapper, so an unconnected input would already be
            // holding one of those.
            "governor" => {
                self.context.set_throttle(
                    node,
                    crate::objects::ThrottleData::Governor(
                        engine_sim_core::drivetrain::GovernorParameters {
                            min_speed: self.number(node, "min_speed").unwrap_or(1.0),
                            max_speed: self.number(node, "max_speed").unwrap_or(1.0),
                            min_velocity: self.number(node, "min_v").unwrap_or(-2.0),
                            max_velocity: self.number(node, "max_v").unwrap_or(2.0),
                            k_s: self.number(node, "k_s").unwrap_or(1.0),
                            k_d: self.number(node, "k_d").unwrap_or(300.0),
                            gamma: self.number(node, "gamma").unwrap_or(0.1),
                        },
                    ),
                );

                Ok(())
            }

            // `AddSlaveJournalNode::_evaluate`: a journal hung on a rod rather
            // than on the crankshaft, which is what a shared crank pin looks
            // like.
            "add_slave_journal" => {
                if let (Some(rod), Some(journal)) = (
                    self.object_source(node, "rod"),
                    self.object_source(node, "rod_journal"),
                ) {
                    self.context.attach_slave_journal(rod, journal);
                }

                Ok(())
            }

            // `AddCylinderBankNode`/`AddCrankshaftNode`: the engine node gathers
            // what it will build from, in the order the actions run.
            "add_cylinder_bank" => {
                if let (Some(engine), Some(bank)) = (
                    self.object_source(node, "engine"),
                    self.object_source(node, "cylinder_bank"),
                ) {
                    self.context.engine_mut(engine).cylinder_banks.push(bank);
                }

                Ok(())
            }

            "add_crankshaft" => {
                if let (Some(engine), Some(crankshaft)) = (
                    self.object_source(node, "engine"),
                    self.object_source(node, "crankshaft"),
                ) {
                    self.context.engine_mut(engine).crankshafts.push(crankshaft);
                }

                Ok(())
            }

            "add_ignition_module" => {
                if let (Some(engine), Some(module)) = (
                    self.object_source(node, "engine"),
                    self.object_source(node, "ignition_module"),
                ) {
                    self.context.engine_mut(engine).ignition_module = Some(module);
                }

                Ok(())
            }

            // `EngineNode::_evaluate` reads its inputs; `set_engine` is what makes
            // the engine exist, so this is where the parameters are captured and
            // the engine is published.
            "set_engine" => {
                if let Some(target) = self.object_source(node, "engine") {
                    let mut engine = self.context.engine(target).cloned().unwrap_or_default();

                    if let Some(value) = self.input(target, "name") {
                        engine.name = value.text();
                    }

                    // Every remaining input is optional: an unconnected one keeps
                    // the `Engine::Parameters` default the struct was born with.
                    for (port, slot) in [
                        ("starter_torque", &mut engine.starter_torque),
                        ("starter_speed", &mut engine.starter_speed),
                        ("redline", &mut engine.redline),
                        ("dyno_min_speed", &mut engine.dyno_min_speed),
                        ("dyno_max_speed", &mut engine.dyno_max_speed),
                        ("dyno_hold_step", &mut engine.dyno_hold_step),
                    ] {
                        if let Some(value) = self.number(target, port) {
                            *slot = value;
                        }
                    }

                    engine.initial_simulation_frequency = self
                        .number(target, "simulation_frequency")
                        .unwrap_or(engine.initial_simulation_frequency);
                    engine.initial_high_frequency_gain = self
                        .number(target, "hf_gain")
                        .unwrap_or(engine.initial_high_frequency_gain);
                    engine.initial_jitter = self
                        .number(target, "jitter")
                        .unwrap_or(engine.initial_jitter);
                    engine.initial_noise =
                        self.number(target, "noise").unwrap_or(engine.initial_noise);

                    engine.fuel = self.object_source(target, "fuel");
                    engine.throttle = self.object_source(target, "throttle");
                    engine.published = true;

                    *self.context.engine_mut(target) = engine;
                    // C++ allocates a new engine and generation context here.
                    // Keep live source-node inspection caches independent.
                    let (result, header) = self.with_publication_context(target, |program| {
                        let result = crate::build::construct(program);
                        let header = if result.is_ok() {
                            Some(crate::engine_dump::dump_live(program, 0.0))
                        } else {
                            None
                        };
                        (result, header)
                    });
                    match result {
                        Ok(Some(built)) => {
                            self.context.select_engine(target);
                            self.published_engine = Some(built);
                            self.published_header = header;
                        }
                        Ok(None) => return Err("set_engine constructed no engine".to_string()),
                        Err(message) => {
                            self.runtime_error = Some(message.clone());
                            return Err(message);
                        }
                    }
                }

                Ok(())
            }

            // `ObjectReferenceNode::_evaluate` sets its output to itself and
            // reads its inputs into its parameter fields; the object is generated
            // on demand. Pure value/channel/conversion/arithmetic nodes compute
            // on demand in `values.rs`, `function`/`fuel` materialize lazily,
            // and `ignition_wire`/`engine` are populated by actions (`set_engine`,
            // `add_cylinder`).
            c if is_pure_or_on_demand_builtin(c) => Ok(()),

            _ => Ok(()),
        }
    }

    /// Temporarily generate against isolated state, retaining live inspection
    /// caches. This is not a transaction over the rest of Program.
    fn with_publication_context<T>(
        &mut self,
        target: usize,
        generate: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let isolated = self.context.for_publication(target);
        let live = std::mem::replace(&mut self.context, isolated);
        // The closure needs all of &mut Program, so a guard borrowing only
        // context cannot span it. Catch solely to restore and poison; never
        // suppress the panic or pretend the rest of Program was rolled back.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| generate(self)));
        self.context = live;
        match result {
            Ok(value) => value,
            Err(payload) => {
                let message = "program panicked during engine publication".to_string();
                self.runtime_error = Some(message.clone());
                self.execution_error = Some(message);
                std::panic::resume_unwind(payload)
            }
        }
    }

    /// Whether an unconsumed engine publication is ready to build.
    pub fn has_published_engine(&self) -> bool {
        self.published_engine.is_some()
    }

    /// Borrow the publication for fallible setup preflight without transferring
    /// ownership. Failed execution and already-consumed state are checked here
    /// and by the transfer path consistently.
    pub(crate) fn pending_published_engine(
        &self,
    ) -> Result<Option<&crate::build::BuiltEngine>, String> {
        if let Some(error) = &self.execution_error {
            return Err(error.clone());
        }
        if let Some(engine) = self.published_engine.as_ref() {
            Ok(Some(engine))
        } else if self.published_header.is_some() {
            Err("the published engine has already been consumed".to_string())
        } else {
            Ok(None)
        }
    }

    /// Transfer the already constructed engine to its consumer. Runtime engines
    /// are mutable/non-cloneable; a publication has a single owner.
    pub(crate) fn take_published_engine(
        &mut self,
    ) -> Result<Option<crate::build::BuiltEngine>, String> {
        self.pending_published_engine()?;
        Ok(self.published_engine.take())
    }

    /// The node an object input references: `InputTarget::Type::Object` reads
    /// the pointer out of an `ObjectReferenceNodeOutput`, which is the node on
    /// the other end of the connection.
    fn object_source(&self, node: usize, name: &str) -> Option<usize> {
        let port = self
            .graph
            .node(node)
            .inputs
            .iter()
            .find(|input| input.name == name)?
            .connection?;

        let port = self.graph.ports.get(port)?;
        let owner = port.owner?;
        let owner_data = self.graph.nodes.get(owner)?;

        // An object input can be wired to an interface output, which forwards the
        // pointer the referenced node published; follow it to the node itself.
        if owner_data.builtin_name.is_empty() {
            if let Some(interface) = port.interface {
                self.graph.nodes.get(interface)?;
                return Some(interface);
            }
        }

        Some(owner)
    }

    fn text(&self, node: usize, name: &str) -> Option<String> {
        match self.input(node, name)? {
            Value::Text(value) => Some(value),
            _ => None,
        }
    }

    fn int(&self, node: usize, name: &str) -> Option<i32> {
        match self.input(node, name)? {
            Value::Int(value) => Some(value),
            _ => None,
        }
    }

    fn number(&self, node: usize, name: &str) -> Option<f64> {
        let value = self.input(node, name)?;

        match value {
            Value::Float(x) => Some(x),
            Value::Int(x) => Some(x as f64),
            _ => None,
        }
    }

    /// `FunctionNode::generate`: the curve this node's samples describe, built
    /// once. `None` for a node that is not a function.
    pub fn function(&mut self, node: usize) -> Option<&Function> {
        let data = self.graph.nodes.get(node)?;
        if class_name(&data.builtin_name) != Some("function") {
            return None;
        }

        let samples = self.samples.get(&node).cloned().unwrap_or_default();
        let filter_radius = self
            .filter_radius
            .get(&node)
            .copied()
            .or_else(|| self.number(node, "filter_radius"))
            .unwrap_or(0.0);

        Some(
            self.context
                .generate_function(node, &samples, filter_radius),
        )
    }

    /// How many points `add_sample` has pushed onto a node so far.
    pub fn sample_count(&self, node: usize) -> usize {
        self.samples
            .get(&node)
            .map(|points| points.len())
            .unwrap_or(0)
    }

    /// `FuelNode::generate`: the fuel this node describes, built once. The
    /// turbulence curve is another data node's object, so generating a fuel can
    /// generate a function.
    pub fn fuel(&mut self, node: usize) -> Option<&Fuel> {
        let data = self.graph.nodes.get(node)?;
        if class_name(&data.builtin_name) != Some("fuel") {
            return None;
        }
        if self.context.fuel(node).is_some() {
            return self.context.fuel(node);
        }

        // The original dereferences this pointer without checking it, so a fuel
        // with no curve through it is undefined behaviour there; here it is a
        // failed run, which is the closest thing to a crash that a library can
        // report and is far better than quietly feeding the engine a flat curve.
        let turbulence = self
            .object_source(node, "turbulence_to_flame_speed_ratio")
            .and_then(|target| self.function(target).cloned())
            .map(std::sync::Arc::new);

        let Some(turbulence) = turbulence else {
            self.runtime_error = Some("fuel has no turbulence curve".to_string());
            return None;
        };

        let parameters = FuelParameters {
            molecular_mass: self.number(node, "molecular_mass").unwrap_or(100.0 * G),
            energy_density: self
                .number(node, "energy_density")
                .unwrap_or(48.1 * KJ / (1.0 * G)),
            density: self
                .number(node, "density")
                .unwrap_or(0.755 * KG / (1.0 * L)),
            turbulence_to_flame_speed_ratio: turbulence,
            molecular_afr: self.number(node, "molecular_afr").unwrap_or(25.0 / 2.0),
            burning_efficiency_randomness: self
                .number(node, "burning_efficiency_randomness")
                .unwrap_or(0.5),
            max_burning_efficiency: self.number(node, "max_burning_efficiency").unwrap_or(0.8),
            max_dilution_effect: self.number(node, "max_dilution_effect").unwrap_or(50.0),
            max_turbulence_effect: self.number(node, "max_turbulence_effect").unwrap_or(2.0),
            low_efficiency_attenuation: self
                .number(node, "low_efficiency_attenuation")
                .unwrap_or(0.6),
        };

        Some(self.context.generate_fuel(node, parameters))
    }

    /// The nodes whose class is `name`, in graph order.
    pub fn nodes_of_class(&self, name: &str) -> Vec<usize> {
        self.graph
            .nodes
            .iter()
            .enumerate()
            .filter(|(_, data)| class_name(&data.builtin_name) == Some(name))
            .map(|(node, _)| node)
            .collect()
    }

    /// The nodes whose class is `function`, in graph order.
    pub fn function_nodes(&self) -> Vec<usize> {
        self.nodes_of_class("function")
    }

    fn input(&self, node: usize, name: &str) -> Option<Value> {
        let port = self
            .graph
            .node(node)
            .inputs
            .iter()
            .find(|input| input.name == name)?
            .connection?;

        self.graph.value_of(port)
    }
}

/// Pure type/literal/arithmetic/conversion nodes evaluated on demand by `values`,
/// plus handle/lazy-materialized nodes (`engine`, `function`, `fuel`,
/// `ignition_wire`) whose parameters are consumed by `set_engine` or `build`.
fn is_pure_or_on_demand_builtin(class: &str) -> bool {
    matches!(
        class,
        "float"
            | "int"
            | "bool"
            | "string"
            | "vector"
            | "engine_channel"
            | "crankshaft_channel"
            | "rod_journal_channel"
            | "connecting_rod_channel"
            | "piston_channel"
            | "cylinder_bank_channel"
            | "function_channel"
            | "cylinder_head_channel"
            | "camshaft_channel"
            | "intake_channel"
            | "exhaust_system_channel"
            | "ignition_module_channel"
            | "ignition_wire_channel"
            | "fuel_channel"
            | "impulse_response_channel"
            | "valvetrain_channel"
            | "vehicle_channel"
            | "transmission_channel"
            | "throttle_channel"
            | "literal_float"
            | "literal_string"
            | "literal_int"
            | "literal_bool"
            | "int_to_float"
            | "int_to_string"
            | "string_to_int"
            | "float_to_string"
            | "string_to_float"
            | "float_negate"
            | "float_divide"
            | "float_multiply"
            | "float_add"
            | "float_subtract"
            | "float_positive"
            | "int_multiply"
            | "int_add"
            | "int_subtract"
            | "int_negate"
            | "int_positive"
            | "bool_negate"
            | "string_add"
            | "vector_constructor"
            | "vector_add"
            | "vector_subtract"
            | "vector_multiply"
            | "vector_divide"
            | "vector_negate"
            | "vector_positive"
            | "int_probe"
            | "k_28inH2O"
            | "k_carb"
            | "engine"
            | "function"
            | "fuel"
            | "ignition_wire"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::builtin_types::{BUILTIN_NODE_TYPES, PIRANHA_BUILTIN_NODE_TYPES};
    use crate::graph::class_name;

    fn publication_probe() -> Program {
        let mut program = Program::new(Graph::default());
        program.context.engine_mut(1).name = "live".into();
        program.context.engine_mut(2).name = "target".into();
        program.context.select_engine(1);
        program.context.add_function(3, Function::new(1, 1.0));
        program
    }

    fn assert_live_context(program: &Program) {
        assert_eq!(program.context.published_engine().unwrap().name, "live");
        assert_eq!(program.context.engine(2).unwrap().name, "target");
        assert_eq!(program.context.function_nodes(), vec![3]);
    }

    #[test]
    fn publication_context_restored_after_returned_results() {
        let mut program = publication_probe();
        for fail in [false, true] {
            let result = program.with_publication_context(2, |program| {
                assert!(program.context.function_nodes().is_empty());
                assert_eq!(program.context.published_engine().unwrap().name, "target");
                program.context.engine_mut(2).name = "isolated mutation".into();
                if fail {
                    Err("construction failed")
                } else {
                    Ok(42)
                }
            });
            assert_eq!(
                result,
                if fail {
                    Err("construction failed")
                } else {
                    Ok(42)
                }
            );
            assert_live_context(&program);
            assert!(program.execution_error.is_none());
        }
    }

    #[test]
    fn publication_unwind_restores_context_and_blocks_reuse() {
        use std::panic::{catch_unwind, AssertUnwindSafe};

        // Fault injection at the shared boundary used by construction and
        // diagnostic snapshotting, not a naturally panicking engine fixture.
        let mut program = publication_probe();
        program.published_header = Some(vec!["prior publication".into()]);
        let panic = catch_unwind(AssertUnwindSafe(|| {
            program.with_publication_context(2, |program| {
                assert!(program.context.function_nodes().is_empty());
                program.context.engine_mut(2).name = "isolated mutation".into();
                std::panic::panic_any(String::from("publication probe"));
            });
        }))
        .unwrap_err();
        assert_eq!(*panic.downcast::<String>().unwrap(), "publication probe");
        assert_live_context(&program);
        assert_eq!(
            program.published_header.as_ref().unwrap(),
            &["prior publication"]
        );
        let first = program.execute().unwrap_err();
        assert!(first.contains("panicked during engine publication"));
        assert_eq!(program.execute().unwrap_err(), first);
        assert_eq!(program.pending_published_engine().err().unwrap(), first);
        assert_eq!(program.take_published_engine().err().unwrap(), first);
        assert_eq!(program.runtime_error(), Some(first.as_str()));
    }

    #[test]
    fn sample_budget_checks_do_not_wrap_or_iterate_large_requests() {
        let mut program = Program::new(Graph::default());
        let largest_harmonic_count = (i32::MAX as usize).checked_mul(2).unwrap() - 1;
        assert!(program
            .checked_sample_writes(largest_harmonic_count)
            .is_err());
        program.set_sample_budget(usize::MAX).unwrap();
        program.sample_writes = usize::MAX;
        assert!(program.checked_sample_writes(1).is_err());
        assert_eq!(program.checked_sample_writes(0).unwrap(), usize::MAX);
    }

    const EXECUTED_BUILTINS: &[&str] = &[
        "int_divide",
        "console_out",
        "console_in",
        "throw_runtime_error",
        "add_sample",
        "generate_harmonic_cam_lobe",
        "piston",
        "connecting_rod",
        "crankshaft",
        "vehicle",
        "transmission",
        "add_gear",
        "set_vehicle",
        "set_transmission",
        "rod_journal",
        "add_rod_journal",
        "add_cylinder",
        "cylinder_bank",
        "set_cylinder_head",
        "set_application_settings",
        "intake",
        "exhaust_system",
        "impulse_response",
        "cylinder_head",
        "ignition_module",
        "connect_ignition_wire",
        "camshaft",
        "add_lobe",
        "standard_valvetrain",
        "vtec_valvetrain",
        "direct_throttle_linkage",
        "governor",
        "add_slave_journal",
        "add_cylinder_bank",
        "add_crankshaft",
        "add_ignition_module",
        "set_engine",
    ];

    #[test]
    fn every_builtin_node_type_is_accounted_for_in_program_run() {
        for builtin in BUILTIN_NODE_TYPES
            .iter()
            .chain(PIRANHA_BUILTIN_NODE_TYPES.iter())
        {
            let name = class_name(builtin).expect("builtin prefix");
            assert!(
                EXECUTED_BUILTINS.contains(&name) || is_pure_or_on_demand_builtin(name),
                "builtin `{builtin}` (`{name}`) is neither executed nor listed as pure/on-demand in program.rs"
            );
        }
    }
}

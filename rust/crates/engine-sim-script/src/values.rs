//! What the graph computes: `NodeOutput::fullCompute`, and nothing else.
//!
//! piranha's value layer is pull-based. `AddOperationNodeOutput::fullCompute`
//! recurses into its input connections, `LiteralNodeOutput::fullCompute` copies
//! the data the literal node injected, and neither caches anything -- the
//! builtin `_evaluate`s are empty. A value is therefore a *function of the
//! wiring*, and `NodeProgram::execute` only matters for the stateful classes
//! `es_script` adds. That is why this module is a read-only walk of [`Graph`]:
//! no program, no evaluation order, no mutation.
//!
//! Everything here keys on the class *name* after the rules prefix
//! ([`crate::graph::class_name`]), because both rule sets register their own
//! `float_multiply`: `__engine_sim__float_multiply` is a
//! `MultiplyOperationNodeOutput<float>` exactly as `__piranha__float_multiply`
//! is.
//!
//! What is deliberately *not* here yet: the vector channels, the engine's own
//! classes, and anything whose value needs `initialize` (a `FunctionChannel` is
//! a sampler, not a value). Those print their channel name with no text, which
//! is what `script_reference --values` prints for them too.

use engine_sim_core::gas::GasSystem;

use crate::expansion::cxx_float_text;
use crate::graph::{class_name, Graph, NodeClass, PortId};
use crate::lower::Literal;

/// A fundamental channel's value, the four types `piranha::native_*` covers.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Float(f64),
    Int(i32),
    Bool(bool),
    Text(String),
}

/// The channel a value lives in, as far as the value layer is concerned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Float,
    Int,
    Bool,
    Text,
}

impl Kind {
    pub fn of_channel(channel_type: &str) -> Option<Kind> {
        Some(match channel_type {
            "FloatNodeType" => Kind::Float,
            "IntNodeType" => Kind::Int,
            "BoolNodeType" => Kind::Bool,
            "StringNodeType" => Kind::Text,
            _ => return None,
        })
    }

    /// The word the reference prints for a fundamental channel: it compares
    /// each output against `FundamentalType::*Type` and spells the match out,
    /// so a `FloatNodeType` port reads `float`, not `FloatNodeType`.
    pub fn label(self) -> &'static str {
        match self {
            Kind::Float => "float",
            Kind::Int => "int",
            Kind::Bool => "bool",
            Kind::Text => "string",
        }
    }
}

impl Value {
    pub fn kind(&self) -> Kind {
        match self {
            Value::Float(_) => Kind::Float,
            Value::Int(_) => Kind::Int,
            Value::Bool(_) => Kind::Bool,
            Value::Text(_) => Kind::Text,
        }
    }

    pub fn float(&self) -> Option<f64> {
        match self {
            Value::Float(value) => Some(*value),
            Value::Int(value) => Some(*value as f64),
            _ => None,
        }
    }

    pub fn int(&self) -> Option<i32> {
        match self {
            Value::Int(value) => Some(*value),
            Value::Float(value) => Some(*value as i32),
            _ => None,
        }
    }

    /// `std::ostream`'s spelling of the value: what the reference prints, and
    /// what `float_to_string` produces.
    pub fn text(&self) -> String {
        match self {
            Value::Float(value) => cxx_float_text(*value),
            Value::Int(value) => value.to_string(),
            Value::Bool(value) => if *value { "1" } else { "0" }.to_string(),
            Value::Text(value) => value.clone(),
        }
    }
}

/// `std::stringstream >> double`: the longest parseable prefix, and `0.0` when
/// there is none. `num_get` takes leading whitespace, a sign, digits with at
/// most one point and a well-formed exponent; whatever follows the number is
/// left unread. Two edges of `num_get` are not what Rust's parser does: a
/// malformed exponent fails the *whole* conversion (`"1e"` reads as no number,
/// not as `1`), and an overflow saturates to the largest finite value instead
/// of running to infinity. Empty/whitespace-only input deliberately returns
/// zero: the reference's stream sentry can leave its uninitialized destination
/// unchanged, which is not a value the port should reproduce.
pub fn cxx_parse_float(text: &str) -> f64 {
    let bytes = text.as_bytes();
    let mut index = 0;

    // The classic C++ ctype facet includes vertical tab; Rust's
    // is_ascii_whitespace does not. Match all six stream whitespace bytes.
    while index < bytes.len() && matches!(bytes[index], b' ' | b'\t'..=b'\r') {
        index += 1;
    }

    let start = index;
    if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        index += 1;
    }

    let mut digits = 0;
    while index < bytes.len() && bytes[index].is_ascii_digit() {
        index += 1;
        digits += 1;
    }

    if index < bytes.len() && bytes[index] == b'.' {
        index += 1;
        while index < bytes.len() && bytes[index].is_ascii_digit() {
            index += 1;
            digits += 1;
        }
    }

    if digits == 0 {
        return 0.0;
    }

    // `num_get` stages an exponent as `e`, an optional sign and then at least
    // one digit; a missing exponent, a second sign or anything else there
    // fails the whole conversion rather than falling back to the mantissa.
    if index < bytes.len() && (bytes[index] == b'e' || bytes[index] == b'E') {
        let mut exponent = index + 1;
        if exponent < bytes.len() && (bytes[exponent] == b'+' || bytes[exponent] == b'-') {
            exponent += 1;
        }

        let digits_start = exponent;
        while exponent < bytes.len() && bytes[exponent].is_ascii_digit() {
            exponent += 1;
        }

        if exponent == digits_start {
            return 0.0;
        }
        index = exponent;
    }

    let value: f64 = text[start..index].parse().unwrap_or(0.0);
    if value.is_infinite() {
        if value.is_sign_negative() {
            -f64::MAX
        } else {
            f64::MAX
        }
    } else {
        value
    }
}

/// `std::stringstream >> int`: leading classic-locale whitespace, optional
/// sign, then decimal digits clamped to `i32::MIN..=i32::MAX` (matching C++
/// `std::num_get` overflow saturation), returning `0` when no digits match.
/// Empty/whitespace-only input is a deliberate safe fallback: the reference's
/// stream sentry can leave its uninitialized destination unchanged.
pub fn cxx_parse_int(text: &str) -> i32 {
    let bytes = text.as_bytes();
    let mut index = 0;

    // Rust's is_ascii_whitespace omits vertical tab; C++'s classic ctype
    // facet includes all six characters. Probed against stringstream.
    while index < bytes.len() && matches!(bytes[index], b' ' | b'\t'..=b'\r') {
        index += 1;
    }

    let negative = if index < bytes.len() && (bytes[index] == b'+' || bytes[index] == b'-') {
        let neg = bytes[index] == b'-';
        index += 1;
        neg
    } else {
        false
    };

    let start = index;
    let mut acc: i64 = 0;
    let limit: i64 = if negative {
        -(i32::MIN as i64)
    } else {
        i32::MAX as i64
    };

    while index < bytes.len() && bytes[index].is_ascii_digit() {
        let digit = (bytes[index] - b'0') as i64;
        acc = (acc * 10 + digit).min(limit);
        index += 1;
    }

    if index == start {
        return 0;
    }

    if negative {
        (-acc) as i32
    } else {
        acc as i32
    }
}

impl Graph {
    /// `NodeOutput::fullCompute` on one port. Invalid IDs or dangling
    /// references return `None`, like an unconnected or unsupported value.
    pub fn value_of(&self, port: PortId) -> Option<Value> {
        self.value_of_guarded(port, 0)
    }

    /// Depth-bounded so a malformed graph cannot recurse forever: `build`
    /// cannot produce a cycle, but this walk should never hang.
    fn value_of_guarded(&self, port: PortId, depth: usize) -> Option<Value> {
        if depth > 256 {
            return None;
        }

        let owner = self.ports.get(port)?.owner?;
        self.node_value(owner, depth + 1)
    }

    fn input_value(&self, node: usize, name: &str, depth: usize) -> Option<Value> {
        let connection = self
            .node(node)
            .inputs
            .iter()
            .find(|input| input.name == name)?
            .connection?;

        self.value_of_guarded(connection, depth)
    }

    fn binary_inputs(&self, node: usize, depth: usize) -> Option<(Value, Value)> {
        Some((
            self.input_value(node, "__in0", depth)?,
            self.input_value(node, "__in1", depth)?,
        ))
    }

    fn node_value(&self, node: usize, depth: usize) -> Option<Value> {
        // Cached outputs do not validate an owner removed from the public graph.
        let data = self.nodes.get(node)?;
        // What the node's `_evaluate` wrote into its own output, if anything has
        // run: `fullCompute` reads an output's data, and `console_in`'s data comes
        // from standard input rather than from the graph.
        if let Some(value) = self.outputs.get(&node) {
            return Some(value.clone());
        }

        match data.class {
            // `IrLiteralNode<T>::_generateNode` injected the value and
            // `DefaultLiteralNode<T>::_evaluate` copies it into the output.
            NodeClass::Literal(_) => match data.literal.as_ref()? {
                Literal::Float(value) => Some(Value::Float(*value)),
                Literal::Int(value) => Some(Value::Int(*value)),
                Literal::Bool(value) => Some(Value::Bool(*value)),
                Literal::Str(value) => Some(Value::Text(value.clone())),
            },

            // A channel node registers no ports; a container's outputs are
            // references, which `dump` resolves on its own.
            NodeClass::Channel | NodeClass::Container => None,

            NodeClass::Builtin => {
                let class = class_name(&data.builtin_name)?;

                match class {
                    "float_add" | "int_add" | "string_add" => {
                        let (left, right) = self.binary_inputs(node, depth)?;
                        Some(match (left, right) {
                            (Value::Float(a), Value::Float(b)) => Value::Float(a + b),
                            (Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_add(b)),
                            (Value::Text(a), Value::Text(b)) => Value::Text(a + &b),
                            _ => return None,
                        })
                    }

                    "float_subtract" | "int_subtract" => {
                        let (left, right) = self.binary_inputs(node, depth)?;
                        Some(match (left, right) {
                            (Value::Float(a), Value::Float(b)) => Value::Float(a - b),
                            (Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_sub(b)),
                            _ => return None,
                        })
                    }

                    "float_multiply" | "int_multiply" => {
                        let (left, right) = self.binary_inputs(node, depth)?;
                        Some(match (left, right) {
                            (Value::Float(a), Value::Float(b)) => Value::Float(a * b),
                            (Value::Int(a), Value::Int(b)) => Value::Int(a.wrapping_mul(b)),
                            _ => return None,
                        })
                    }

                    "float_divide" | "int_divide" => {
                        let (left, right) = self.binary_inputs(node, depth)?;
                        Some(match (left, right) {
                            (Value::Float(a), Value::Float(b)) => Value::Float(a / b),
                            // Zero divisors and MIN / -1 are undefined in C++;
                            // both faulted in the reference probe. Direct value
                            // queries stay non-panicking; Program::run reports
                            // an explicit runtime error when this node runs.
                            (Value::Int(a), Value::Int(b)) => Value::Int(a.checked_div(b)?),
                            _ => return None,
                        })
                    }

                    "float_negate" | "int_negate" => {
                        Some(match self.input_value(node, "__in", depth)? {
                            Value::Float(value) => Value::Float(-value),
                            Value::Int(value) => Value::Int(value.wrapping_neg()),
                            _ => return None,
                        })
                    }

                    "bool_negate" => Some(match self.input_value(node, "__in", depth)? {
                        Value::Bool(value) => Value::Bool(!value),
                        _ => return None,
                    }),

                    // `NoOpNode` registers `__out` as an output *reference* to
                    // `__in`, so the value is the input's.
                    "float_positive" | "int_positive" => self.input_value(node, "__in", depth),

                    "int_to_float" => Some(Value::Float(
                        self.input_value(node, "__in", depth)?.int()? as f64,
                    )),

                    "string_to_float" => match self.input_value(node, "__in", depth)? {
                        Value::Text(text) => Some(Value::Float(cxx_parse_float(&text))),
                        _ => None,
                    },

                    "float_to_string" => Some(Value::Text(cxx_float_text(
                        self.input_value(node, "__in", depth)?.float()?,
                    ))),

                    "int_to_string" => Some(Value::Text(
                        self.input_value(node, "__in", depth)?.int()?.to_string(),
                    )),

                    "string_to_int" => match self.input_value(node, "__in", depth)? {
                        Value::Text(text) => Some(Value::Int(cxx_parse_int(&text))),
                        _ => None,
                    },

                    // `es_script`'s two flow constants: a `flow` input and a
                    // float output computed by `GasSystem`.
                    "k_28inH2O" | "k_carb" => {
                        let flow = self.input_value(node, "flow", depth)?.float()?;
                        Some(Value::Float(match class {
                            "k_28inH2O" => GasSystem::k_28in_h2o(flow),
                            _ => GasSystem::k_carb(flow),
                        }))
                    }

                    // Vectors, the engine's own classes, and anything else whose
                    // value needs `initialize`.
                    _ => None,
                }
            }
        }
    }
}

/// The records `script_reference --values` prints, in the reference's order and
/// with [`crate::graph::dump`]'s node numbering.
pub fn dump(graph: &Graph) -> Vec<String> {
    let mut out = Vec::new();

    let Some(root) = graph.root else {
        return out;
    };

    let (_, ids) = crate::graph::assign_ids(graph, root);
    dump_container(graph, root, &ids, &mut out);
    out
}

fn dump_container(graph: &Graph, container: usize, ids: &[Option<usize>], out: &mut Vec<String>) {
    for node in &graph.node(container).nodes {
        let Some(id) = ids[*node] else {
            continue;
        };

        for output in &graph.node(*node).outputs {
            emit(graph, id, &output.name, Some(output.port), out);
        }

        // `m_outputReferences`, the null ones included: an unresolved container
        // output is a `-,-` record, not a missing line.
        for reference in &graph.node(*node).output_references {
            emit(graph, id, &reference.name, reference.port, out);
        }
    }

    for child in &graph.node(container).children {
        dump_container(graph, *child, ids, out);
    }
}

fn emit(graph: &Graph, id: usize, name: &str, port: Option<PortId>, out: &mut Vec<String>) {
    let Some(port) = port else {
        out.push(format!("V,{id},{name},-,-"));
        return;
    };

    let channel = graph.port(port).channel_type;
    let value = graph.value_of(port);

    match Kind::of_channel(channel) {
        Some(kind) => match value {
            Some(value) if value.kind() == kind => {
                out.push(format!("V,{id},{name},{},{}", kind.label(), value.text()));
            }
            // Connected but not computable: the port is a channel the value
            // layer does not model, so only its type is known.
            _ => out.push(format!("V,{id},{name},{},-", kind.label())),
        },
        None => out.push(format!("V,{id},{name},{channel},-")),
    }
}

#[cfg(test)]
mod tests {
    use crate::lower::Arena;
    use crate::program::Program;
    use crate::resolve::load_graph;
    use crate::Rules;
    use std::path::Path;

    /// Reference extraction results, bit-for-bit: signed zero, boundaries,
    /// underflow, huge exponents, malformed numbers, and unread suffixes.
    #[test]
    fn cxx_parse_float_matches_reference_boundary_battery() {
        let fixture = include_str!("../tests/fixtures/float_stream.tsv");
        let mut checked = 0;
        for line in fixture
            .lines()
            .filter(|line| !line.starts_with('#') && !line.is_empty())
        {
            let (hex, bits) = line.split_once('\t').expect("two fixture columns");
            assert_eq!(hex.len() % 2, 0);
            let bytes: Vec<u8> = (0..hex.len())
                .step_by(2)
                .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).unwrap())
                .collect();
            let text = String::from_utf8(bytes).unwrap();
            let expected = u64::from_str_radix(bits, 16).unwrap();
            assert_eq!(
                super::cxx_parse_float(&text).to_bits(),
                expected,
                "{text:?}"
            );
            checked += 1;
        }
        assert_eq!(checked, 185);
    }

    #[test]
    fn cxx_parse_float_matches_reference_for_long_inputs() {
        // Generated here rather than storing thousands of repeated bytes.
        for (text, expected) in [
            ("9".repeat(4096), f64::MAX),
            (format!("-{}", "9".repeat(4096)), -f64::MAX),
            (format!("0.{}1", "0".repeat(4096)), 0.0),
            (format!("1e{}", "9".repeat(4096)), f64::MAX),
            (format!("1e-{}", "9".repeat(4096)), 0.0),
        ] {
            assert_eq!(super::cxx_parse_float(&text).to_bits(), expected.to_bits());
        }
    }

    #[test]
    fn cxx_parse_float_empty_input_has_a_deterministic_safe_fallback() {
        for text in ["", " ", "\t\r\u{b}\u{c}"] {
            assert_eq!(super::cxx_parse_float(text).to_bits(), 0.0f64.to_bits());
        }
    }

    /// End-to-end string_to_float probes confirmed classic-locale whitespace.
    #[test]
    fn cxx_parse_float_uses_all_six_classic_whitespace_characters() {
        for text in [
            "\u{b}42.5",
            "\u{c}42.5",
            " \t\n\r\u{b}\u{c}42.5",
            "42.5\u{b}17",
        ] {
            assert_eq!(super::cxx_parse_float(text), 42.5, "{text:?}");
        }
        assert_eq!(super::cxx_parse_float("\u{b}-42.5"), -42.5);
        assert_eq!(super::cxx_parse_float("\u{a0}42.5"), 0.0);
        assert_eq!(super::cxx_parse_float("\u{2003}42.5"), 0.0);
    }

    #[test]
    fn cxx_parse_int_matches_cpp_stringstream_behavior() {
        assert_eq!(super::cxx_parse_int(""), 0);
        assert_eq!(super::cxx_parse_int("abc"), 0);
        assert_eq!(super::cxx_parse_int("17"), 17);
        assert_eq!(super::cxx_parse_int("  -42abc"), -42);
        assert_eq!(super::cxx_parse_int("+99"), 99);
        assert_eq!(super::cxx_parse_int("17.9"), 17);
        assert_eq!(super::cxx_parse_int("1e3"), 1);
        assert_eq!(super::cxx_parse_int("0x10"), 0);
        assert_eq!(super::cxx_parse_int("2147483647"), i32::MAX);
        assert_eq!(super::cxx_parse_int("2147483648"), i32::MAX);
        assert_eq!(super::cxx_parse_int("-2147483648"), i32::MIN);
        assert_eq!(super::cxx_parse_int("-2147483649"), i32::MIN);
        assert_eq!(super::cxx_parse_int("99999999999999999999"), i32::MAX);
    }

    /// Rule-body probes using two initialized sentinels distinguish num_get's
    /// zero-on-failure from the sentry leaving the reference target untouched.
    #[test]
    fn cxx_parse_int_whitespace_sign_and_long_input_boundaries() {
        for (text, expected) in [
            ("\u{b}42", 42),
            (" \t\n\r\u{b}\u{c}-42tail", -42),
            ("\u{c}+42", 42),
            ("123\u{b}456", 123),
            ("+", 0),
            ("-", 0),
            ("+ 1", 0),
            ("--1", 0),
            ("+-1", 0),
            ("0000017tail", 17),
            ("  +2147483647!", i32::MAX),
            ("+2147483648", i32::MAX),
            ("-2147483649", i32::MIN),
            ("\u{a0}42", 0),
            ("\u{2003}42", 0),
            ("１２", 0),
        ] {
            assert_eq!(super::cxx_parse_int(text), expected, "{text:?}");
        }
        for (text, expected) in [
            ("9".repeat(4096), i32::MAX),
            (format!("-{}", "9".repeat(4096)), i32::MIN),
            (format!("{}42", "0".repeat(4096)), 42),
        ] {
            assert_eq!(super::cxx_parse_int(&text), expected);
        }
    }

    #[test]
    fn cxx_parse_int_empty_input_has_a_deterministic_safe_fallback() {
        // The original leaves an uninitialized int untouched when the sentry
        // fails before extraction. Do not try to reproduce that undefined value.
        for text in ["", " ", "\t\n\r\u{b}\u{c}"] {
            assert_eq!(super::cxx_parse_int(text), 0);
        }
    }

    #[test]
    fn int_to_string_and_string_to_int_and_governor_ports_evaluate() {
        let dir = std::env::temp_dir().join(format!("engine-sim-values-{}", std::process::id()));
        std::fs::create_dir_all(&dir).expect("create temp dir");
        let path = dir.join("values_test.mr");
        std::fs::write(
            &path,
            r#"
import "engine_sim.mr"
private node probe {
    input i: 42;
    input s: "17";
    input s_sci: "1e3";
    input s_neg: "  -42abc";
    output out_s: int_to_string(i);
    output out_n: string_to_int(s);
    output out_sci: string_to_int(s_sci);
    output out_neg: string_to_int(s_neg);
    output out_g: governor(min_speed: 100.0, max_speed: 300.0);
}
probe()
"#,
        )
        .expect("write temp script");

        let es = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../es");
        let es = es.to_string_lossy().to_string();
        let graph = load_graph(&path.to_string_lossy(), &[es.as_str()]).expect("script loads");

        let mut arena = Arena::lower(&graph.units);
        arena.set_rules(Rules::EngineSim);
        arena.link_imports(&graph.imports);
        arena.resolve_all_definitions();
        arena.check_circular_definitions_all();
        arena.expand_all();

        let program = Program::new(arena.build_graph());
        let _ = std::fs::remove_dir_all(&dir);

        assert!(
            program.graph.missing_builtins.is_empty(),
            "missing builtins: {:?}",
            program.graph.missing_builtins
        );
        let dumped = super::dump(&program.graph).join("\n");
        assert!(dumped.contains("out_s,string,42"), "dumped:\n{dumped}");
        assert!(dumped.contains("out_n,int,17"), "dumped:\n{dumped}");
        assert!(dumped.contains("out_sci,int,1"), "dumped:\n{dumped}");
        assert!(dumped.contains("out_neg,int,-42"), "dumped:\n{dumped}");
        assert!(dumped.contains("ThrottleChannel"), "dumped:\n{dumped}");
    }
}

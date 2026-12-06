//! Native Rust front end for the Engine Simulator's `.mr` scripting language.
//!
//! The original implementation is `piranha` (a flex scanner plus a bison LALR
//! parser) driven by the `es_script` binding layer. This crate reproduces the
//! front end -- scanner, parser and the intermediate representation those two
//! produce -- with no dependencies, so it can be verified against the C++
//! original byte for byte.
//!
//! The IR types in [`ir`] mirror the piranha classes one for one. Everything
//! after parsing works on [`lower`], which turns that tree into an
//! identity-preserving arena -- the shape piranha's in-place resolution and
//! pointer-identity checks actually need.
//!
//! The crate has no external dependencies. It does use [`engine_sim_core`], for
//! the two `es_script` node classes whose value is a `GasSystem` calculation
//! (`k_28inH2O`, `k_carb`) and would otherwise be a copy of the engine.

pub mod build;
pub mod builtin_types;
pub mod channel_type;
pub mod circular;
pub mod context;
pub mod definitions;
pub mod dump;
pub mod engine_dump;
pub mod error;
pub mod expansion;
pub mod graph;
pub mod ir;
pub mod language_rules;
pub mod lexer;
pub mod lower;
pub mod name;
pub mod objects;
pub mod parser;
pub mod paths;
pub mod program;
pub mod reference;
pub mod resolve;
pub mod resolved;
pub mod seps;
pub mod trace;
pub mod types;
pub mod validate;
pub mod values;
pub mod wav;

pub use builtin_types::Rules;
pub use channel_type::{ChannelType, ChannelTypeRegistry};
pub use context::{ContextArena, ContextId};
pub use dump::{dump_unit, dump_units, dump_units_with};
pub use error::{CompilationError, ErrorCode, ErrorList};
pub use ir::*;
pub use lexer::{tokenize, Kind, Literal, Scanner, Token as LexToken};
pub use lower::{Arena, StructureId};
pub use parser::{parse_unit, ParseError, Parser};
pub use reference::{Link, ReferenceChain, ReferenceInfo, ReferenceQuery, ReferenceState};
pub use resolve::{load, load_graph, LoadError, LoadedGraph};
pub use resolved::resolved_rows;

//! Shared by the integration tests: where the fixtures are, and how a script
//! becomes a `Program`.

use engine_sim_script::lower::Arena;
use engine_sim_script::program::Program;
use engine_sim_script::resolve::load_graph;
use engine_sim_script::Rules;

use std::path::{Path, PathBuf};

/// The repository root, which is where `assets/` and the search paths live.
#[allow(dead_code)]
pub fn repo_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..")
}

/// `rust/tools/parity`, where the recorded fixtures live.
#[allow(dead_code)]
pub fn parity_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/parity")
}

/// Loads, resolves and builds a script's node graph through the port's own front
/// end, with the paths `es_script::Compiler::initialize` installs.
#[allow(dead_code)]
pub fn build_program(script: &Path) -> Program {
    let search = repo_root().join("es/");
    let search = search.to_string_lossy().to_string();
    let graph =
        load_graph(&script.to_string_lossy(), &[search.as_str()]).expect("the script loads");

    let mut arena = Arena::lower(&graph.units);
    arena.set_rules(Rules::EngineSim);
    arena.link_imports(&graph.imports);
    arena.resolve_all_definitions();
    arena.check_circular_definitions_all();
    arena.expand_all();

    Program::new(arena.build_graph())
}

/// A recorded fixture compared against a live run, with the one thing that legitimately
/// differs between hosts normalised away: a *path* inside a dumped record renders with
/// `\` on Windows and `/` elsewhere, because that is what each filesystem calls the
/// separator. The fixtures are recorded on Linux and the claim they make is which file
/// was resolved, not which character joined it. The same rule `corpus_tests` applies to
/// unit paths.
#[allow(dead_code)]
pub fn normalise(text: &str) -> String {
    text.replace('\\', "/")
}

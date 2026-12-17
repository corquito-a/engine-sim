//! Import resolution.
//!
//! Mirrors `piranha::Compiler::analyze`: units are read in pre-order (a unit is
//! recorded before its imports are followed), imports are resolved relative to
//! the importing file first and then against the compiler's search paths, and
//! `.mr` is appended when the author left the extension off.
//!
//! Path arithmetic follows `std::filesystem::path::operator/` (the patched
//! `piranha::Path`), because that is what decides which key a unit is filed
//! under.

use crate::ir::{Direction, Node, Statement, Token, Unit};
use crate::parser::{parse_unit, ParseError};
use crate::program::Program;

use std::collections::HashSet;
use std::path::{Path, PathBuf};

#[derive(Debug)]
pub enum LoadError {
    Parse { path: String, error: ParseError },
    Read { path: String, error: std::io::Error },
    ImportNotFound { path: String, import: String },
}

impl std::fmt::Display for LoadError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LoadError::Parse { path, error } => write!(f, "{}: {}", path, error),
            LoadError::Read { path, error } => write!(f, "{}: {}", path, error),
            LoadError::ImportNotFound { path, import } => {
                write!(f, "{}: cannot resolve import \"{}\"", path, import)
            }
        }
    }
}

impl std::error::Error for LoadError {}

/// `std::filesystem::path::operator/`, `/` and `\` alike -- see [`crate::seps`].
pub fn join(base: &str, path: &str) -> String {
    crate::seps::join(base, path)
}

pub fn is_absolute(path: &str) -> bool {
    crate::seps::is_absolute(path)
}

/// `std::filesystem::path::parent_path()`, `/` and `\` alike.
pub fn parent(path: &str) -> String {
    crate::seps::parent(path)
}

/// Reads a script and every unit it transitively imports.
///
/// `search_paths` are tried in order, like `Compiler::addSearchPath`.
pub fn load(root: &str, search_paths: &[&str]) -> Result<Vec<Unit>, LoadError> {
    Ok(load_graph(root, search_paths)?.units)
}

/// A loaded import graph: the units in pre-order, plus -- for each unit, in
/// order -- the paths of the units its `import` statements resolved to.
///
/// Resolution needs the second half: `IrCompilationUnit::resolveNodeDefinition`
/// walks `m_importStatements` and follows `IrImportStatement::getUnit()`.
#[derive(Clone, Debug)]
pub struct LoadedGraph {
    pub units: Vec<Unit>,
    pub imports: Vec<Vec<String>>,
}

/// Compile a pre-loaded import graph into an unexecuted [`Program`].
pub fn compile_graph(graph: &LoadedGraph) -> Program {
    let mut arena = crate::lower::Arena::lower(&graph.units);
    arena.set_rules(crate::builtin_types::Rules::EngineSim);
    arena.link_imports(&graph.imports);
    arena.resolve_all_definitions();
    arena.check_circular_definitions_all();
    arena.expand_all();

    Program::new(arena.build_graph())
}

/// True when the root unit defines a zero-argument `node main` and does not
/// already instantiate `main()` at top level (the `assets/engines/atg-video-*`
/// standalone convention).
pub fn has_zero_arg_main(graph: &LoadedGraph) -> bool {
    let Some(root) = graph.units.first() else {
        return false;
    };
    let defines_main = root.statements.iter().any(|stmt| {
        matches!(
            stmt,
            Statement::Definition(def)
                if def.name.data == "main"
                    && !def.is_inline
                    && !def.defines_builtin
                    && def
                        .ports
                        .iter()
                        .all(|p| p.direction == Direction::Output || p.default_value.is_some())
        )
    });
    let invokes_main = root.statements.iter().any(|stmt| {
        matches!(
            stmt,
            Statement::Node(node)
                if node.type_name.data == "main" && node.library.data.is_empty()
        )
    });
    defines_main && !invokes_main
}

/// Append a top-level `main()` node instantiation to the root unit.
pub fn append_main_call(graph: &mut LoadedGraph) {
    if let Some(root) = graph.units.first_mut() {
        root.statements.push(Statement::Node(Node::new(
            Token::new("main"),
            Token::unspecified(),
            Token::unspecified(),
            Vec::new(),
        )));
    }
}

/// The whole front end in one call: load `entry` and everything it imports,
/// lower it into an arena, resolve the definitions, expand, and build the node
/// graph into a [`Program`].
///
/// Every driver does exactly this sequence, in this order, and the order is
/// observable (`lower` before `link_imports`, expansion before the graph), so it
/// lives here rather than in each of them.
pub fn program(entry: &str, search_paths: &[&str]) -> Result<Program, LoadError> {
    let graph = load_graph(entry, search_paths)?;
    Ok(compile_graph(&graph))
}

pub fn load_graph(root: &str, search_paths: &[&str]) -> Result<LoadedGraph, LoadError> {
    let mut units = Vec::new();
    let mut imports = Vec::new();
    let mut visited = HashSet::new();

    analyze(root, search_paths, &mut units, &mut imports, &mut visited)?;

    Ok(LoadedGraph { units, imports })
}

/// `fs::canonicalize`, minus Windows' `\\?\` verbatim prefix.
///
/// `canonicalize` returns `\\?\D:\...` on Windows. A verbatim path is handed to
/// the OS with *no* normalisation: `/` stops being a separator there, and the
/// string will not `strip_prefix` against (or compare equal to) the ordinary
/// `D:\...` form that `current_dir` and the dumps use. Every lexical join under
/// one then names a file that does not exist -- which is how `import` failed on
/// Windows while every individual helper was behaving reasonably.
///
/// The reference has no such prefix, so it is removed here. Only the drive form
/// is rewritten: `\\?\UNC\server\share` becomes `\\server\share`, the same path
/// spelled the ordinary way.
fn canonicalize(path: &Path) -> std::io::Result<PathBuf> {
    let canonical = std::fs::canonicalize(path)?;

    #[cfg(windows)]
    {
        let text = canonical.to_string_lossy();

        if let Some(rest) = text.strip_prefix(r"\\?\") {
            if let Some(unc) = rest.strip_prefix(r"UNC\") {
                return Ok(PathBuf::from(format!(r"\\{}", unc)));
            }

            if rest.as_bytes().get(1) == Some(&b':') {
                return Ok(PathBuf::from(rest.to_string()));
            }
        }
    }

    Ok(canonical)
}

fn analyze(
    path: &str,
    search_paths: &[&str],
    units: &mut Vec<Unit>,
    imports: &mut Vec<Vec<String>>,
    visited: &mut HashSet<String>,
) -> Result<(), LoadError> {
    // `Compiler::getUnit` compares paths with `std::filesystem::equivalent`, so
    // `es/objects/objects.mr` and `es/actions/../objects/objects.mr` are one
    // unit. Canonicalising here reproduces that (and keeps the recorded paths
    // readable, instead of growing a `..` chain per import cycle).
    let canonical = canonicalize(Path::new(path)).map_err(|error| LoadError::Read {
        path: path.to_string(),
        error,
    })?;
    let path = canonical.to_string_lossy().into_owned();

    if !visited.insert(path.clone()) {
        return Ok(());
    }

    let source = std::fs::read_to_string(&path).map_err(|error| LoadError::Read {
        path: path.clone(),
        error,
    })?;

    let unit = parse_unit(&path, &source).map_err(|error| LoadError::Parse {
        path: path.clone(),
        error,
    })?;

    let root_dir = parent(&path);

    // Imports are followed only after the unit itself is recorded, matching
    // the order `Compiler::analyze` pushes units onto `m_units`.
    let mut resolved = Vec::new();
    for statement in &unit.statements {
        let Statement::Import(import) = statement else {
            continue;
        };

        let mut lib_name = import.lib_name.data.clone();
        if !lib_name.ends_with(".mr") {
            lib_name.push_str(".mr");
        }

        let full = if is_absolute(&lib_name) {
            lib_name.clone()
        } else {
            join(&root_dir, &lib_name)
        };

        let full = if Path::new(&full).exists() {
            full
        } else {
            let mut found = None;
            for search_path in search_paths {
                let candidate = join(search_path, &lib_name);
                if Path::new(&candidate).exists() {
                    found = Some(candidate);
                    break;
                }
            }

            match found {
                Some(candidate) => candidate,
                None => {
                    return Err(LoadError::ImportNotFound {
                        path: path.clone(),
                        import: lib_name,
                    })
                }
            }
        };

        resolved.push(full);
    }

    // The same canonical spelling the unit is filed under, so `link_imports`
    // can match an import to a unit by path.
    let resolved: Vec<String> = resolved
        .into_iter()
        .map(|path| match canonicalize(Path::new(&path)) {
            Ok(canonical) => canonical.to_string_lossy().into_owned(),
            Err(_) => path,
        })
        .collect();

    units.push(unit);
    imports.push(resolved.clone());

    for import in resolved {
        analyze(&import, search_paths, units, imports, visited)?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static SCRATCH_ID: AtomicUsize = AtomicUsize::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "engine-sim-resolve-{}-{}-{}",
            std::process::id(),
            SCRATCH_ID.fetch_add(1, Ordering::Relaxed),
            label
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn extensionless_relative_shadowing_and_search_path_precedence() {
        let root = temp_dir("precedence");
        let entry_dir = root.join("entry");
        let s1 = root.join("s1");
        let s2 = root.join("s2");
        std::fs::create_dir_all(&entry_dir).unwrap();
        std::fs::create_dir_all(&s1).unwrap();
        std::fs::create_dir_all(&s2).unwrap();

        let entry = entry_dir.join("main.mr");
        let local = entry_dir.join("shared.mr");
        let s1_only = s1.join("first_wins.mr");
        let s2_shadowed = s2.join("first_wins.mr");
        let s2_fallback = s2.join("fallback.mr");

        std::fs::write(
            &entry,
            "import \"shared\"\nimport \"first_wins\"\nimport \"fallback.mr\"\n",
        )
        .unwrap();
        std::fs::write(&local, "// local shadows search\n").unwrap();
        std::fs::write(&s1_only, "// first search path wins\n").unwrap();
        std::fs::write(&s2_shadowed, "this is invalid syntax (\n").unwrap();
        std::fs::write(&s2_fallback, "// second search path reached\n").unwrap();
        // Also put a file in s1 that does not collide with `fallback` and verify
        // a file in s1 shadows entry-level? No, entry's local dir comes BEFORE search paths:
        std::fs::write(s1.join("shared.mr"), "invalid syntax in s1 (\n").unwrap();

        let graph = load_graph(
            entry.to_str().unwrap(),
            &[s1.to_str().unwrap(), s2.to_str().unwrap()],
        )
        .unwrap();
        assert_eq!(graph.units.len(), 4);
        assert_eq!(graph.imports[0].len(), 3);
        let paths: Vec<String> = graph.units.iter().map(|u| u.path.clone()).collect();
        assert!(paths[1].ends_with("entry/shared.mr") || paths[1].ends_with("entry\\shared.mr"));
        assert!(paths[2].ends_with("s1/first_wins.mr") || paths[2].ends_with("s1\\first_wins.mr"));
        assert!(paths[3].ends_with("s2/fallback.mr") || paths[3].ends_with("s2\\fallback.mr"));

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn cyclic_and_dotdot_imports_deduplicate_cleanly() {
        let root = temp_dir("cycle");
        let sub = root.join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        let a = root.join("a.mr");
        let b = sub.join("b.mr");

        std::fs::write(&a, "import \"sub/b\"\nimport \"sub/../a.mr\"\n").unwrap();
        std::fs::write(&b, "import \"../a.mr\"\n").unwrap();

        let graph = load_graph(a.to_str().unwrap(), &[]).unwrap();
        assert_eq!(graph.units.len(), 2);
        assert_eq!(graph.imports[0].len(), 2);
        assert_eq!(graph.imports[1].len(), 1);

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn load_errors_report_missing_read_and_parse_failures() {
        let root = temp_dir("errors");
        let missing_entry = root.join("absent.mr");
        let err_read = load_graph(missing_entry.to_str().unwrap(), &[]).unwrap_err();
        assert!(matches!(err_read, LoadError::Read { .. }));
        assert!(err_read.to_string().contains("absent.mr"));

        let bad_import = root.join("bad_import.mr");
        std::fs::write(&bad_import, "import \"no_such_lib\"\n").unwrap();
        let err_import = load_graph(bad_import.to_str().unwrap(), &[]).unwrap_err();
        assert!(matches!(err_import, LoadError::ImportNotFound { .. }));
        assert!(err_import.to_string().contains("no_such_lib.mr"));

        let bad_syntax = root.join("bad_syntax.mr");
        std::fs::write(&bad_syntax, "node {\n").unwrap();
        let err_parse = load_graph(bad_syntax.to_str().unwrap(), &[]).unwrap_err();
        assert!(matches!(err_parse, LoadError::Parse { .. }));
        assert!(err_parse.to_string().contains("bad_syntax.mr"));

        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn zero_arg_main_detection_and_append_ignore_called_or_parameterized_main() {
        let root = temp_dir("auto_main");
        let uninvoked = root.join("uninvoked.mr");
        std::fs::write(&uninvoked, "public node main {}\n").unwrap();
        let mut graph = load_graph(uninvoked.to_str().unwrap(), &[]).unwrap();
        assert!(has_zero_arg_main(&graph));
        append_main_call(&mut graph);
        assert!(!has_zero_arg_main(&graph));

        let parameterized = root.join("param.mr");
        std::fs::write(&parameterized, "public node main { input x; }\n").unwrap();
        let p_graph = load_graph(parameterized.to_str().unwrap(), &[]).unwrap();
        assert!(!has_zero_arg_main(&p_graph));

        let imported_only = root.join("imported_only.mr");
        std::fs::write(&imported_only, "import \"uninvoked.mr\"\n").unwrap();
        let i_graph = load_graph(imported_only.to_str().unwrap(), &[]).unwrap();
        assert!(!has_zero_arg_main(&i_graph));

        std::fs::remove_dir_all(&root).unwrap();
    }
}

//! Path spelling, for a program that has to run on Linux *and* Windows.
//!
//! The original is a Windows application and its paths are
//! `boost::filesystem::path`: it accepts `/` and `\` interchangeably, treats
//! `C:\x` and `\\server\share` as absolute, and joins with the separator the
//! left-hand side already uses. The port started with the POSIX subset — `/`
//! only — which is invisible on Linux and fatal on Windows, where the loader
//! hands the parser a canonical `\\?\D:\...` path and every `parent()` came back
//! empty.
//!
//! Everything here is a pure string operation, deliberately: the reference is
//! lexical too (`parent_path()` on a path that does not exist still returns a
//! parent), and the gates compare the strings.

/// Both separators, everywhere. `std::path::is_separator` also accepts
/// `MAIN_SEPARATOR` only on some platforms, which is not what the reference does.
pub fn is_separator(c: char) -> bool {
    c == '/' || c == '\\'
}

/// `std::filesystem::path::is_absolute()`: a leading separator, a drive letter
/// with a colon (`C:`, `C:\`, `C:/`), or a UNC prefix (`\\server\share`).
///
/// `C:x` — a drive-relative path — counts as absolute, which is what
/// `boost::filesystem` does.
pub fn is_absolute(path: &str) -> bool {
    let bytes = path.as_bytes();

    if path.starts_with('/') || path.starts_with('\\') {
        return true;
    }

    bytes.len() >= 2 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':'
}

/// The separator this path already uses: the last one it contains, or `/` for a
/// path that has none (a bare filename, or a drive like `C:`).
fn separator_of(path: &str) -> char {
    match path.rfind(is_separator) {
        Some(index) => path[index..].chars().next().unwrap_or('/'),
        None => '/',
    }
}

/// `std::filesystem::path::parent_path()`, on either separator.
///
/// `parent_path()` of `/es/a.mr` is `/es`, of `C:\a\b` is `C:\a`, of `C:\a` is
/// `C:`, of `a.mr` is empty, and of `/a.mr` is `/`.
pub fn parent(path: &str) -> String {
    match path.rfind(is_separator) {
        None => String::new(),
        Some(index) if index == 0 => path[..1].to_string(),
        Some(index) => path[..index].to_string(),
    }
}

/// `std::filesystem::path::operator/`: no separator is doubled, and the right
/// side wins when it is absolute.
pub fn join(base: &str, name: &str) -> String {
    if is_absolute(name) || base.is_empty() {
        return name.to_string();
    }

    if base.ends_with(is_separator) {
        return format!("{}{}", base, name);
    }

    format!("{}{}{}", base, separator_of(base), name)
}

/// `path` with `prefix` removed when it starts with it, comparing whole
/// components: `/es/a` is under `/es`, and so is `\es\a` under `\es` but not
/// `C:\es\a` under `C:\e`.
///
/// Used by [`crate::paths::display`] to print repository-relative paths, which
/// is why it has to understand the separator the working directory happens to
/// use rather than assuming `/`.
pub fn strip_prefix(path: &str, prefix: &str) -> Option<String> {
    let rest = path.strip_prefix(prefix)?;

    if rest.is_empty() {
        return Some(String::new());
    }

    if rest.starts_with(is_separator) {
        return Some(rest[1..].to_string());
    }

    // `prefix` ended mid-component: not a prefix of this path.
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn posix_paths_are_unchanged() {
        assert!(is_absolute("/tmp/x"));
        assert!(!is_absolute("es/x"));
        assert_eq!(parent("/es/a.mr"), "/es");
        assert_eq!(parent("/a.mr"), "/");
        assert_eq!(parent("a.mr"), "");
        assert_eq!(join("/es", "a.wav"), "/es/a.wav");
        assert_eq!(join("/es/", "a.wav"), "/es/a.wav");
    }

    /// The reason this module exists: on Windows the loader's path is
    /// `\\?\D:\a\engine-sim\assets\main.mr`, and a `/`-only parent() returns
    /// nothing for it, so no import can ever resolve.
    #[test]
    fn windows_paths_are_understood() {
        assert!(is_absolute("C:\\a\\b.mr"));
        assert!(is_absolute("C:/a/b.mr"));
        assert!(is_absolute("C:b.mr"));
        assert!(is_absolute("\\\\server\\share\\a.mr"));
        assert!(!is_absolute("assets\\main.mr"));

        assert_eq!(parent("C:\\a\\b.mr"), "C:\\a");
        assert_eq!(parent("C:\\a"), "C:");
        assert_eq!(
            parent("\\\\?\\D:\\a\\engine-sim\\assets\\main.mr"),
            "\\\\?\\D:\\a\\engine-sim\\assets"
        );
        assert_eq!(parent("assets\\main.mr"), "assets");

        assert_eq!(join("C:\\a", "b.mr"), "C:\\a\\b.mr");
        assert_eq!(join("C:\\a\\", "b.mr"), "C:\\a\\b.mr");
        assert_eq!(join("C:", "b.mr"), "C:/b.mr");
        assert_eq!(join("assets", "main.mr"), "assets/main.mr");
        // The right side wins when it is absolute, on either spelling.
        assert_eq!(join("C:\\a", "D:\\b.mr"), "D:\\b.mr");
        assert_eq!(join("/es", "/tmp/x"), "/tmp/x");
    }

    #[test]
    fn a_prefix_is_matched_on_whole_components() {
        assert_eq!(strip_prefix("/es/a.wav", "/es").unwrap(), "a.wav");
        assert_eq!(strip_prefix("C:\\a\\b", "C:\\a").unwrap(), "b");
        assert!(strip_prefix("C:\\ab\\b", "C:\\a").is_none());
        assert_eq!(strip_prefix("/es", "/es").unwrap(), "");
    }
}

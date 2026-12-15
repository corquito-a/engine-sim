#!/usr/bin/env bash
# Static guard banning non-test stdlib transcendental math in `engine-sim-core`.
#
# Runtime physics and DSP in `crates/engine-sim-core/src` must route through
# `engine_sim_maths::Maths` (musl libm) rather than glibc/UCRT libm so Linux
# and Windows produce identical floating-point bits.
#
# Run:
#   bash tools/check-core-stdlib-math.sh
#   bash tools/check-core-stdlib-math.sh --self-test
set -euo pipefail

HERE=$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)
CORE_SRC="$HERE/../crates/engine-sim-core/src"
CORE_FIXTURES="$HERE/../crates/engine-sim-core/fixtures"
SCRIPT_SRC="$HERE/../crates/engine-sim-script/src"

check_tree() {
    local target_dir="$1"
    python3 - "$target_dir" <<'PY'
import pathlib
import re
import sys

root = pathlib.Path(sys.argv[1])
if not root.is_dir():
    print(f"error: missing source directory: {root}", file=sys.stderr)
    sys.exit(2)

# Transcendental float methods and UFCS calls that differ across platform libm.
# Note: `.sqrt()` is excluded because IEEE-754 `sqrtsd` on x86_64 is exact and
# uniform across glibc/UCRT, whereas sin/cos/tan/exp/ln/log/pow/tanh/acos vary.
TRANS_NAMES = (
    "sin|cos|tan|asin|acos|atan|atan2|sin_cos|"
    "sinh|cosh|tanh|asinh|acosh|atanh|"
    "exp|exp2|exp_m1|ln|log|log2|log10|ln_1p|"
    "powf|powi|cbrt|hypot"
)
METHOD_CALL = re.compile(rf"\.\s*({TRANS_NAMES})\s*\(")
FLOAT_UFCS = re.compile(rf"\b(?:f32|f64|std::f32|std::f64|core::f32|core::f64)::(?:{TRANS_NAMES})\b")
CHAR_LIT = re.compile(r"'(?:\\(?:x[0-9a-fA-F]{2}|u\{[0-9a-fA-F_]+\}|.)|[^'\\])'")
RAW_STR_START = re.compile(r"(?:[bc])?r(#*)\"")


def strip_comments_and_strings(line: str, comment_depth: int, str_state):
    out = []
    i = 0
    n = len(line)
    while i < n:
        if comment_depth > 0:
            open_idx = line.find("/*", i)
            close_idx = line.find("*/", i)
            if close_idx == -1 and open_idx == -1:
                return "".join(out), comment_depth, str_state
            if open_idx != -1 and (close_idx == -1 or open_idx < close_idx):
                comment_depth += 1
                i = open_idx + 2
            else:
                comment_depth -= 1
                i = close_idx + 2
            continue
        if str_state == ("normal",):
            ch = line[i]
            if ch == "\\" and i + 1 < n:
                i += 2
                continue
            if ch == '"':
                str_state = None
                out.append(" ")
            i += 1
            continue
        if str_state is not None and str_state[0] == "raw":
            hashes = str_state[1]
            if line[i] == '"' and line[i + 1 : i + 1 + hashes] == "#" * hashes:
                str_state = None
                out.append(" ")
                i += 1 + hashes
            else:
                i += 1
            continue
        if line.startswith("//", i):
            break
        if line.startswith("/*", i):
            comment_depth = 1
            i += 2
            continue
        is_ident_before = i > 0 and (line[i - 1].isalnum() or line[i - 1] == "_")
        if not is_ident_before:
            rm = RAW_STR_START.match(line, i)
            if rm:
                str_state = ("raw", len(rm.group(1)))
                out.append(" ")
                i = rm.end()
                continue
            if line.startswith(('b"', 'c"'), i):
                str_state = ("normal",)
                out.append(" ")
                i += 2
                continue
        if line[i] == '"':
            str_state = ("normal",)
            out.append(" ")
            i += 1
            continue
        if line[i] == "'":
            cm = CHAR_LIT.match(line, i)
            if cm:
                out.append(" ")
                i = cm.end()
                continue
        out.append(line[i])
        i += 1
    return "".join(out), comment_depth, str_state


def non_test_lines(text: str):
    comment_depth = 0
    str_state = None
    pending_cfg_test = False
    in_test_item = False
    brace_depth = 0
    saw_test_brace = False

    for lineno, raw in enumerate(text.splitlines(), 1):
        code, comment_depth, str_state = strip_comments_and_strings(
            raw, comment_depth, str_state
        )
        stripped = code.strip()
        if not in_test_item:
            if re.search(r"#\[\s*cfg\s*\(\s*test\s*\)\s*\]", stripped):
                pending_cfg_test = True
                # Same-line mod tests { ... }
                after = re.sub(r".*#\[\s*cfg\s*\(\s*test\s*\)\s*\]", "", code)
                if "{" in after:
                    in_test_item = True
                    brace_depth = after.count("{") - after.count("}")
                    saw_test_brace = True
                    pending_cfg_test = False
                    if brace_depth <= 0 and saw_test_brace:
                        in_test_item = False
                continue
            if pending_cfg_test:
                opens = code.count("{")
                closes = code.count("}")
                if opens > 0:
                    in_test_item = True
                    brace_depth = opens - closes
                    saw_test_brace = True
                    pending_cfg_test = False
                    if brace_depth <= 0:
                        in_test_item = False
                elif ";" in code and not stripped.startswith("#["):
                    pending_cfg_test = False
                continue
            yield lineno, raw, code
        else:
            brace_depth += code.count("{") - code.count("}")
            if brace_depth <= 0 and saw_test_brace:
                in_test_item = False
                saw_test_brace = False


failures = []
checked = 0
for path in sorted(root.rglob("*.rs")):
    checked += 1
    text = path.read_text(encoding="utf-8")
    for lineno, raw, code in non_test_lines(text):
        m = METHOD_CALL.search(code) or FLOAT_UFCS.search(code)
        if m:
            failures.append(f"{path}:{lineno}: disallowed non-Maths transcendental `{m.group(0)}`: {raw.strip()}")

if failures:
    print("\n".join(failures), file=sys.stderr)
    sys.exit(1)

print(f"OK: {checked} files in {root} have zero non-test stdlib transcendental math calls")
PY
}

self_test() {
    local tmp
    tmp=$(mktemp -d)
    trap 'rm -rf "$tmp"' RETURN

    cat > "$tmp/good.rs" <<'EOF'
use engine_sim_maths::Maths;
pub fn ok(x: f64) -> f64 {
    let _msg = "ignoring x.sin() inside a string literal";
    let _raw = r#"ignoring f64::powf(x, 2.0) in raw string {"#;
    Maths::sin(x) + x.sqrt()
}
#[cfg(test)]
mod tests {
    #[test]
    fn test_only_stdlib_allowed() {
        let _braces = "{{ \"}\" '}'.as_bytes()";
        let _raw = r##"{{{"}}}"##;
        let _ = 1.0_f64.powf(2.0) + 0.5_f64.exp_m1();
        let _ = 1.0_f64.sin_cos();
    }
    #[test]
    fn nested_comment_still_in_tests() {
        /* /* } */ still inside comment } */
        let _ = 2.0_f64.tanh();
    }
}
pub fn after_tests_still_checked(x: f64) -> f64 { Maths::cos(x) }
EOF
    check_tree "$tmp" >/dev/null

    cat > "$tmp/bad_after_braces_in_test.rs" <<'EOF'
#[cfg(test)]
mod tests {
    fn t() {
        let _s = "{{\"{";
        let _c = '{';
        let _r = r#"{{{"#;
        let _ = 1.0_f64.sin();
    }
}
pub fn leaked_bad(x: f64) -> f64 { x.sin() }
EOF
    if check_tree "$tmp" >/dev/null 2>&1; then
        echo "self-test failed: expected .sin() after test block with braces-in-strings to be rejected" >&2
        exit 1
    fi
    rm -f "$tmp/bad_after_braces_in_test.rs"

    cat > "$tmp/bad_method.rs" <<'EOF'
pub fn bad(x: f64) -> f64 { x.sin() }
EOF
    if check_tree "$tmp" >/dev/null 2>&1; then
        echo "self-test failed: expected .sin() to be rejected" >&2
        exit 1
    fi
    rm -f "$tmp/bad_method.rs"

    for expr in "x.exp_m1()" "x.sin_cos().0" "f64::exp_m1(x)" "f64::sin_cos(x).0" "f64::powf(x, 2.0)"; do
        cat > "$tmp/bad_expr.rs" <<EOF
pub fn bad(x: f64) -> f64 { $expr }
EOF
        if check_tree "$tmp" >/dev/null 2>&1; then
            echo "self-test failed: expected $expr to be rejected" >&2
            exit 1
        fi
        rm -f "$tmp/bad_expr.rs"
    done

    echo "OK: check-core-stdlib-math self-test passed"
}

case "${1:-}" in
    --self-test)
        self_test
        ;;
    "")
        check_tree "$CORE_SRC"
        check_tree "$CORE_FIXTURES"
        check_tree "$SCRIPT_SRC"
        ;;
    *)
        echo "usage: $0 [--self-test]" >&2
        exit 2
        ;;
esac

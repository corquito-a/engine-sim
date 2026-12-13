# Repository tools

## Read-only numerical constants audit

Requirements: Python 3.8+; standard library only. No installation, network access, Rust toolchain, administrator access or unsafe code is needed.

From the repository root on Linux/macOS:

```sh
python3 -B tools/audit-numerical-constants.py
```

From the repository root in Windows PowerShell:

```powershell
py -3 -B tools/audit-numerical-constants.py
```

An absolute path to the script also works from another directory: source paths are resolved relative to the script. Output goes to the terminal; optionally capture with `> audit-output.txt`. No repository files are written. A zero exit status means the report ran, **not** that every production constant is correct. A nonzero status can indicate source-expression drift requiring review; do not automatically update its guards to hide a change.

The script calculates definition-based reference values with 70-digit decimal arithmetic and samples the existing error-function formula against Python's `math.erf`. It does not replace compiled-engine, boundary, convergence, audio or Windows validation. Findings and scope: [numerical audit](../docs/numerical-constants-audit.md).

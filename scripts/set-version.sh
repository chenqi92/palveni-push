#!/usr/bin/env bash
set -euo pipefail
version="${1:?version required (e.g. 0.1.0)}"
root="$(cd "$(dirname "$0")/.." && pwd)"
python3 - "$root/Cargo.toml" "$version" <<'PY'
import pathlib, re, sys
p = pathlib.Path(sys.argv[1])
ver = sys.argv[2]
txt = p.read_text(encoding="utf-8")
updated, n = re.subn(r'(?m)^version\s*=\s*"[^"]+"', f'version = "{ver}"', txt, count=1)
if n != 1:
    raise SystemExit("failed to update version in Cargo.toml")
p.write_text(updated, encoding="utf-8")
PY

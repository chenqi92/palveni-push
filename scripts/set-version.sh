#!/usr/bin/env bash
set -euo pipefail
version="${1:?version required (e.g. 0.1.0)}"
root="$(cd "$(dirname "$0")/.." && pwd)"
python3 - "$root/Cargo.toml" "$root/Cargo.lock" "$version" <<'PY'
import pathlib, re, sys

toml_path = pathlib.Path(sys.argv[1])
lock_path = pathlib.Path(sys.argv[2])
ver = sys.argv[3]

txt = toml_path.read_text(encoding="utf-8")
updated, n = re.subn(r'(?m)^version\s*=\s*"[^"]+"', f'version = "{ver}"', txt, count=1)
if n != 1:
    raise SystemExit("failed to update version in Cargo.toml")
toml_path.write_text(updated, encoding="utf-8")

if lock_path.is_file():
    lock_txt = lock_path.read_text(encoding="utf-8")
    updated_lock, ln = re.subn(
        r'(?m)(^\[\[package\]\]\nname\s*=\s*"palveni-push"\nversion\s*=\s*)"[^"]+"',
        rf'\1"{ver}"',
        lock_txt,
        count=1,
    )
    if ln != 1:
        raise SystemExit("failed to update palveni-push version in Cargo.lock")
    lock_path.write_text(updated_lock, encoding="utf-8")
PY

#!/usr/bin/env bash
# Structural verifier for built .tar.gz, .fpk and .spk packages.
set -euo pipefail

for pkg in "$@"; do
  [ -f "$pkg" ] || { echo "missing package: $pkg" >&2; exit 1; }
  work="$(mktemp -d)"
  case "$pkg" in
    *.tar.gz)
      tar -xzf "$pkg" -C "$work"
      bin="$(find "$work" -name palveni-push -type f | head -n 1)"
      [ -n "$bin" ] && [ -x "$bin" ] || { rm -rf "$work"; echo "invalid tarball: $pkg" >&2; exit 1; }
      ;;
    *.fpk)
      tar -xzf "$pkg" -C "$work"
      for req in manifest app.tgz ICON.PNG ICON_256.PNG cmd/main; do
        [ -e "$work/$req" ] || { rm -rf "$work"; echo "fpk missing $req in $pkg" >&2; exit 1; }
      done
      mkdir -p "$work/app"
      tar -xzf "$work/app.tgz" -C "$work/app"
      [ -x "$work/app/bin/palveni-push" ] || { rm -rf "$work"; echo "fpk missing binary in $pkg" >&2; exit 1; }
      ;;
    *.spk)
      tar -xf "$pkg" -C "$work"
      for req in INFO package.tgz PACKAGE_ICON.PNG PACKAGE_ICON_256.PNG scripts/start-stop-status; do
        [ -e "$work/$req" ] || { rm -rf "$work"; echo "spk missing $req in $pkg" >&2; exit 1; }
      done
      mkdir -p "$work/pkg"
      tar -xJf "$work/package.tgz" -C "$work/pkg"
      [ -x "$work/pkg/bin/palveni-push" ] || { rm -rf "$work"; echo "spk missing binary in $pkg" >&2; exit 1; }
      ;;
  esac
  rm -rf "$work"
  echo "verified: $pkg"
done

#!/usr/bin/env bash
# Builds the fnOS .fpk package without fnpack:
#   scripts/package/fpk.sh <x86|arm> <binary> <version> <out_dir>
set -euo pipefail
export COPYFILE_DISABLE=1

platform="${1:?x86 or arm}"
binary="${2:?binary}"
version="${3:?version}"
out="${4:?out_dir}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
src="$root/packaging/fnos"
icons="$root/packaging/icons"
case "$platform" in x86|arm) ;; *) echo "platform must be x86 or arm" >&2; exit 1 ;; esac

work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

md5_file() {
  if command -v md5sum >/dev/null 2>&1; then
    md5sum "$1" | cut -d' ' -f1
  else
    md5 -q "$1"
  fi
}

tar_gz() {
  local dest="$1"; shift
  tar --owner=0 --group=0 --numeric-owner -czf "$dest" "$@" 2>/dev/null \
    || tar -czf "$dest" "$@"
}

app="$work/app"
mkdir -p "$app/bin" "$app/ui/images"
install -m 755 "$binary" "$app/bin/palveni-push"
install -m 755 "$src/app/bin/palp" "$app/bin/palp"
install -m 644 "$src/app/ui/config" "$app/ui/config"
install -m 644 "$icons/icon_64.png" "$app/ui/images/icon_64.png"
install -m 644 "$icons/icon_256.png" "$app/ui/images/icon_256.png"

fpk="$work/fpk"
mkdir -p "$fpk"
tar_gz "$fpk/app.tgz" -C "$app" bin ui
checksum="$(md5_file "$fpk/app.tgz")"
sed -e "s/@VERSION@/$version/" -e "s/@PLATFORM@/$platform/" "$src/manifest.in" > "$fpk/manifest"
echo "checksum=$checksum" >> "$fpk/manifest"
cp -R "$src/cmd" "$src/config" "$src/wizard" "$fpk/"
chmod 755 "$fpk"/cmd/*
cp -R "$app/ui" "$fpk/ui"
install -m 644 "$root/LICENSE" "$fpk/LICENSE"
install -m 644 "$icons/icon_64.png" "$fpk/ICON.PNG"
install -m 644 "$icons/icon_256.png" "$fpk/ICON_256.PNG"

mkdir -p "$out"
name="palvenipush_${version}_${platform}.fpk"
tar_gz "$out/$name" -C "$fpk" \
  manifest cmd config wizard ui app.tgz LICENSE ICON.PNG ICON_256.PNG
echo "$out/$name"

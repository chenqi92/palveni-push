#!/usr/bin/env bash
# Builds the Synology DSM 7 .spk package without Synology toolkit:
#   scripts/package/spk.sh <x86_64|armv8> <binary> <version> <out_dir>
set -euo pipefail
export COPYFILE_DISABLE=1

arch="${1:?x86_64 or armv8}"
binary="${2:?binary}"
version="${3:?version}"
out="${4:?out_dir}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
src="$root/packaging/synology"
icons="$root/packaging/icons"
case "$arch" in x86_64|armv8) ;; *) echo "arch must be x86_64 or armv8" >&2; exit 1 ;; esac

IFS=. read -r major minor patch <<<"$version"
build=$((major * 1000000 + minor * 1000 + patch))
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

md5_file() {
  if command -v md5sum >/dev/null 2>&1; then
    md5sum "$1" | cut -d' ' -f1
  else
    md5 -q "$1"
  fi
}

pkg="$work/package"
mkdir -p "$pkg/bin" "$pkg/ui/images"
install -m 755 "$binary" "$pkg/bin/palveni-push"
install -m 755 "$src/bin/palp" "$pkg/bin/palp"
install -m 644 "$src/ui/config" "$src/ui/PalveniPush.sc" "$pkg/ui/"
for size in 16 24 32 48 64 72 256; do
  install -m 644 "$icons/icon_$size.png" "$pkg/ui/images/icon_$size.png"
done

spk="$work/spk"
mkdir -p "$spk"
tar --owner=0 --group=0 --numeric-owner -cJf "$spk/package.tgz" -C "$pkg" bin ui 2>/dev/null \
  || tar -cJf "$spk/package.tgz" -C "$pkg" bin ui
checksum="$(md5_file "$spk/package.tgz")"
extract_kb="$(du -sk "$pkg" | cut -f1 | tr -d ' ')"
sed -e "s/@VERSION@/$version/" -e "s/@BUILD@/$build/" -e "s/@ARCH@/$arch/" "$src/INFO.in" > "$spk/INFO"
{
  echo "checksum=\"$checksum\""
  echo "extractsize=\"$extract_kb\""
} >> "$spk/INFO"
cp -R "$src/scripts" "$src/conf" "$src/WIZARD_UIFILES" "$spk/"
chmod 755 "$spk"/scripts/*
install -m 644 "$root/LICENSE" "$spk/LICENSE"
install -m 644 "$icons/icon_64.png" "$spk/PACKAGE_ICON.PNG"
install -m 644 "$icons/icon_256.png" "$spk/PACKAGE_ICON_256.PNG"

mkdir -p "$out"
name="PalveniPush-${arch}-${version}-${build}.spk"
tar --owner=0 --group=0 --numeric-owner -cf "$out/$name" -C "$spk" \
  INFO package.tgz scripts conf WIZARD_UIFILES LICENSE PACKAGE_ICON.PNG PACKAGE_ICON_256.PNG 2>/dev/null \
  || tar -cf "$out/$name" -C "$spk" \
  INFO package.tgz scripts conf WIZARD_UIFILES LICENSE PACKAGE_ICON.PNG PACKAGE_ICON_256.PNG
echo "$out/$name"

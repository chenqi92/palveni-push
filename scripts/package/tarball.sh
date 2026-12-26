#!/usr/bin/env bash
# Usage: scripts/package/tarball.sh <linux-x86_64|linux-aarch64|macos-universal> <binary> <version> <out_dir>
set -euo pipefail
export COPYFILE_DISABLE=1

platform="${1:?platform}"
binary="${2:?binary}"
version="${3:?version}"
out="${4:?out_dir}"
root="$(cd "$(dirname "$0")/../.." && pwd)"
name="palveni-push-${version}-${platform}"
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT

mkdir -p "$work/$name" "$out"
install -m 755 "$binary" "$work/$name/palveni-push"
ln -s palveni-push "$work/$name/palp"
install -m 644 "$root/LICENSE" "$work/$name/LICENSE"
install -m 644 "$root/packaging/README-push.txt" "$work/$name/README.txt"

case "$platform" in
  linux-*)
    install -m 644 "$root/deploy/push.toml" "$work/$name/push.toml"
    install -m 644 "$root/packaging/linux/palveni-push.service" "$work/$name/palveni-push.service"
    ;;
  macos-*)
    sed 's|^data_dir = .*|data_dir = "data"|' "$root/deploy/push.toml" > "$work/$name/push.toml"
    ;;
  *)
    echo "unknown platform: $platform" >&2
    exit 1
    ;;
esac

tar --sort=name --owner=0 --group=0 --numeric-owner -C "$work" -czf "$out/$name.tar.gz" "$name" 2>/dev/null \
  || tar -C "$work" -czf "$out/$name.tar.gz" "$name"
echo "$out/$name.tar.gz"

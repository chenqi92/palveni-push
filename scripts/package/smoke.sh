#!/usr/bin/env bash
# Unpacks a built Synology .spk or fnOS .fpk in an isolated temp directory and
# exercises its real install -> start -> status -> HTTP healthz/auth -> stop ->
# uninstall lifecycle on a free ephemeral localhost port:
#   scripts/package/smoke.sh <PalveniPush-….spk | palvenipush_….fpk>
set -euo pipefail

package="$(cd "$(dirname "$1")" && pwd)/$(basename "$1")"
work="$(mktemp -d)"
pid=""
cleanup() {
  if [ -n "$pid" ]; then kill "$pid" 2>/dev/null || true; fi
  rm -rf "$work"
}
trap cleanup EXIT

free_port() {
  python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1])'
}

rewrite_port() {
  python3 -I - "$1" "$2" <<'PY'
import pathlib, sys
p = pathlib.Path(sys.argv[1])
p.write_text(p.read_text().replace("0.0.0.0:7280", f"127.0.0.1:{sys.argv[2]}"))
PY
}

wait_for_url() {
  for _ in $(seq 1 40); do
    if curl -fsS -o /dev/null "$1" 2>/dev/null; then return 0; fi
    sleep 0.2
  done
  echo "timed out waiting for $1" >&2
  return 1
}

mkdir -p "$work/pkg" "$work/target" "$work/var"
port="$(free_port)"

case "$package" in
  *.spk)
    tar -xf "$package" -C "$work/pkg"
    tar -xJf "$work/pkg/package.tgz" -C "$work/target"
    export SYNOPKG_PKGDEST="$work/target" SYNOPKG_PKGVAR="$work/var" SYNOPKG_PKG_STATUS=INSTALL
    sh "$work/pkg/scripts/postinst"
    test -f "$work/var/push.toml"
    rewrite_port "$work/var/push.toml" "$port"
    sh "$work/pkg/scripts/start-stop-status" start
    pid="$(cat "$work/var/palveni-push.pid")"
    sh "$work/pkg/scripts/start-stop-status" status
    wait_for_url "http://127.0.0.1:$port/healthz"
    curl -fsS "http://127.0.0.1:$port/api/auth/state" | grep -q '"initialized":false'
    sh "$work/pkg/scripts/start-stop-status" stop
    pid=""
    if sh "$work/pkg/scripts/start-stop-status" status; then
      echo "Synology package still running after stop" >&2
      exit 1
    fi
    SYNOPKG_PKG_STATUS=UNINSTALL wizard_delete_data=false sh "$work/pkg/scripts/postuninst"
    test -f "$work/var/push.toml"
    SYNOPKG_PKG_STATUS=UNINSTALL wizard_delete_data=true sh "$work/pkg/scripts/postuninst"
    test ! -e "$work/var/push.toml"
    ;;
  *.fpk)
    tar -xzf "$package" -C "$work/pkg"
    tar -xzf "$work/pkg/app.tgz" -C "$work/target"
    export TRIM_APPDEST="$work/target" TRIM_PKGVAR="$work/var" TRIM_APP_STATUS=INSTALL
    bash "$work/pkg/cmd/install_callback"
    test -f "$work/var/push.toml"
    rewrite_port "$work/var/push.toml" "$port"
    bash "$work/pkg/cmd/main" start
    pid="$(cat "$work/var/palveni-push.pid")"
    bash "$work/pkg/cmd/main" status
    wait_for_url "http://127.0.0.1:$port/healthz"
    curl -fsS "http://127.0.0.1:$port/api/auth/state" | grep -q '"initialized":false'
    bash "$work/pkg/cmd/main" stop
    pid=""
    if bash "$work/pkg/cmd/main" status; then
      echo "fnOS package still running after stop" >&2
      exit 1
    fi
    wizard_delete_data=false bash "$work/pkg/cmd/uninstall_callback"
    test -f "$work/var/push.toml"
    wizard_delete_data=true bash "$work/pkg/cmd/uninstall_callback"
    test ! -e "$work/var/push.toml"
    # Install wizard path: the administrator password collected by wizard/install
    # initializes the console so no setup code is needed.
    wizard_admin_password='smoke-pass-1234' bash "$work/pkg/cmd/install_callback"
    rewrite_port "$work/var/push.toml" "$port"
    bash "$work/pkg/cmd/main" start
    pid="$(cat "$work/var/palveni-push.pid")"
    wait_for_url "http://127.0.0.1:$port/healthz"
    curl -fsS "http://127.0.0.1:$port/api/auth/state" | grep -q '"initialized":true'
    curl -fsS -X POST -H 'Content-Type: application/json' -H 'X-Palveni-Request: 1' \
      -d '{"password":"smoke-pass-1234","remember":false}' \
      "http://127.0.0.1:$port/api/auth/login" | grep -q '"token"'
    bash "$work/pkg/cmd/main" stop
    pid=""
    wizard_delete_data=true bash "$work/pkg/cmd/uninstall_callback"
    test ! -e "$work/var/push.toml"
    ;;
  *)
    echo "expected .spk or .fpk: $package" >&2
    exit 1
    ;;
esac
echo "smoke test passed: $(basename "$package")"

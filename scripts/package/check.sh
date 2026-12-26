#!/usr/bin/env bash
# Structural verifier for built .tar.gz, .fpk and .spk packages:
#   scripts/package/check.sh [--allow-host-macho] dist/*
set -euo pipefail
exec python3 -I - "$@" <<'PY'
import hashlib, io, json, re, struct, sys, tarfile

allow_host_macho = False
args = []
for a in sys.argv[1:]:
    if a == "--allow-host-macho":
        allow_host_macho = True
    else:
        args.append(a)

problems = []

def fail(package, message):
    problems.append(f"{package}: {message}")

def machine(data):
    if data[:4] == b"\x7fELF":
        return {62: "x86_64", 183: "aarch64"}.get(struct.unpack("<H", data[18:20])[0])
    if data[:4] in (b"\xca\xfe\xba\xbe", b"\xbe\xba\xfe\xca"):
        return "universal"
    if data[:4] == b"\xcf\xfa\xed\xfe":
        return "macho64"
    return None

def arch_ok(actual, want):
    if actual == want:
        return True
    if allow_host_macho and actual in ("macho64", "universal"):
        return True
    return False

def png_size(data):
    if data[:8] != b"\x89PNG\r\n\x1a\n":
        return None
    return struct.unpack(">II", data[16:24])

def members(tar):
    return {m.name.lstrip("./"): m for m in tar.getmembers() if m.name not in (".", "./")}

def read(tar, member):
    return tar.extractfile(member).read()

def key_values(text):
    values = {}
    for line in text.splitlines():
        match = re.match(r'\s*([A-Za-z_][A-Za-z0-9_]*)\s*=\s*"?(.*?)"?\s*$', line)
        if match:
            values[match.group(1)] = match.group(2)
    return values

def check_privilege(package, text):
    privilege = json.loads(text)
    if privilege.get("defaults", {}).get("run-as") != "package":
        fail(package, "privilege must run as package user")
    if "root" in text or "system" in text:
        fail(package, "privilege must not mention root or system")

def check_script(package, name, data, mode):
    if not data.startswith(b"#!"):
        fail(package, f"{name} has no #! line")
    if mode & 0o111 == 0:
        fail(package, f"{name} is not executable")

def check_spk(path):
    package = path.rsplit("/", 1)[-1]
    match = re.match(r"PalveniPush-(x86_64|armv8)-(\d+\.\d+\.\d+)-(\d+)\.spk$", package)
    if not match:
        return fail(package, "name is not PalveniPush-<arch>-<version>-<build>.spk")
    arch, version, build = match.groups()
    with tarfile.open(path, "r:") as spk:
        found = members(spk)
        for needed in [
            "INFO", "package.tgz", "LICENSE", "PACKAGE_ICON.PNG", "PACKAGE_ICON_256.PNG",
            "conf/privilege", "conf/resource", "scripts/postinst", "scripts/start-stop-status",
            "scripts/postuninst", "scripts/preinst", "scripts/preuninst",
            "scripts/preupgrade", "scripts/postupgrade",
            "WIZARD_UIFILES/install_uifile", "WIZARD_UIFILES/uninstall_uifile",
            "WIZARD_UIFILES/uninstall_uifile_chs",
        ]:
            if needed not in found:
                fail(package, f"missing {needed}")
                return
        info = key_values(read(spk, found["INFO"]).decode())
        for field in ["package", "version", "os_min_ver", "description", "arch", "maintainer"]:
            if not info.get(field):
                fail(package, f"INFO lacks {field}")
        if info.get("package") != "PalveniPush":
            fail(package, "INFO package is not PalveniPush")
        if info.get("version") != f"{version}-{build}":
            fail(package, f"INFO version {info.get('version')} mismatch")
        if info.get("arch") != arch:
            fail(package, f"INFO arch {info.get('arch')} mismatch")
        for field, value in [("dsmuidir", "ui"), ("dsmappname", "com.palveni.push"), ("adminport", "7280")]:
            if info.get(field) != value:
                fail(package, f"INFO {field} should be {value}")
        inner = read(spk, found["package.tgz"])
        if info.get("checksum") != hashlib.md5(inner).hexdigest():
            fail(package, "INFO checksum does not match package.tgz MD5")
        check_privilege(package, read(spk, found["conf/privilege"]).decode())
        resource = json.loads(read(spk, found["conf/resource"]))
        if resource.get("port-config", {}).get("protocol-file") != "ui/PalveniPush.sc":
            fail(package, "conf/resource port-config must reference ui/PalveniPush.sc")
        for name, member in found.items():
            if name.startswith("scripts/") and member.isfile():
                check_script(package, name, read(spk, member), member.mode)
        for icon, size in [("PACKAGE_ICON.PNG", 64), ("PACKAGE_ICON_256.PNG", 256)]:
            if png_size(read(spk, found[icon])) != (size, size):
                fail(package, f"{icon} must be {size}x{size}")
        with tarfile.open(fileobj=io.BytesIO(inner), mode="r:xz") as tgz:
            files = members(tgz)
            binary = read(tgz, files["bin/palveni-push"])
            want = {"x86_64": "x86_64", "armv8": "aarch64"}[arch]
            if not arch_ok(machine(binary), want):
                fail(package, f"bin/palveni-push is {machine(binary)}, want {want}")
            if files["bin/palveni-push"].mode & 0o111 == 0 or files["bin/palp"].mode & 0o111 == 0:
                fail(package, "bin/ programs must be executable")
            entry = json.loads(read(tgz, files["ui/config"]))[".url"]["com.palveni.push"]
            if entry.get("port") != "7280" or entry.get("allUsers") is not False:
                fail(package, "ui/config must be port 7280 and admin-only")
            if "ui/PalveniPush.sc" not in files:
                fail(package, "ui/PalveniPush.sc missing")
            for size in [16, 24, 32, 48, 64, 72, 256]:
                icon = files.get(f"ui/images/icon_{size}.png")
                if not icon or png_size(read(tgz, icon)) != (size, size):
                    fail(package, f"ui/images/icon_{size}.png must be {size}x{size}")

def check_fpk(path):
    package = path.rsplit("/", 1)[-1]
    match = re.match(r"palvenipush_(\d+\.\d+\.\d+)_(x86|arm)\.fpk$", package)
    if not match:
        return fail(package, "name is not palvenipush_<version>_<x86|arm>.fpk")
    version, platform = match.groups()
    with tarfile.open(path, "r:gz") as fpk:
        found = members(fpk)
        scripts = [
            "main", "install_init", "install_callback", "upgrade_init", "upgrade_callback",
            "uninstall_init", "uninstall_callback", "config_init", "config_callback",
        ]
        for needed in [
            "manifest", "app.tgz", "ICON.PNG", "ICON_256.PNG",
            "config/privilege", "config/resource", "wizard/install", "wizard/uninstall",
            "i18n/en-US", "i18n/zh-CN", "i18n/ja-JP",
        ] + [f"cmd/{s}" for s in scripts]:
            if needed not in found:
                fail(package, f"missing {needed}")
                return
        manifest = key_values(read(fpk, found["manifest"]).decode())
        expected = {
            "appname": "palvenipush",
            "version": version,
            "platform": platform,
            "desktop_uidir": "ui",
            "desktop_applaunchname": "palvenipush.main",
            "source": "thirdparty",
        }
        for field, value in expected.items():
            if manifest.get(field) != value:
                fail(package, f"manifest {field} should be {value}, got {manifest.get(field)}")
        app = read(fpk, found["app.tgz"])
        if manifest.get("checksum") != hashlib.md5(app).hexdigest():
            fail(package, "manifest checksum does not match app.tgz MD5")
        check_privilege(package, read(fpk, found["config/privilege"]).decode())
        json.loads(read(fpk, found["config/resource"]))
        for name, member in found.items():
            if name.startswith("cmd/") and member.isfile() and not name.endswith("/common"):
                check_script(package, name, read(fpk, member), member.mode)
        for icon, size in [("ICON.PNG", 64), ("ICON_256.PNG", 256)]:
            if png_size(read(fpk, found[icon])) != (size, size):
                fail(package, f"{icon} must be {size}x{size}")
        with tarfile.open(fileobj=io.BytesIO(app), mode="r:gz") as tgz:
            files = members(tgz)
            binary = read(tgz, files["bin/palveni-push"])
            want = {"x86": "x86_64", "arm": "aarch64"}[platform]
            if not arch_ok(machine(binary), want):
                fail(package, f"bin/palveni-push is {machine(binary)}, want {want}")
            entry = json.loads(read(tgz, files["ui/config"]))[".url"]["palvenipush.main"]
            if entry.get("port") != "7280" or entry.get("allUsers") is not False:
                fail(package, "ui/config must be port 7280 and admin-only")
            for size in [64, 256]:
                icon = files.get(f"ui/images/icon_{size}.png")
                if not icon or png_size(read(tgz, icon)) != (size, size):
                    fail(package, f"ui/images/icon_{size}.png must be {size}x{size}")

def check_tarball(path):
    package = path.rsplit("/", 1)[-1]
    match = re.match(r"palveni-push-(\d+\.\d+\.\d+)-(linux-x86_64|linux-aarch64|macos-universal)\.tar\.gz$", package)
    if not match:
        return fail(package, "name is not palveni-push-<version>-<platform>.tar.gz")
    version, platform = match.groups()
    top = f"palveni-push-{version}-{platform}"
    with tarfile.open(path, "r:gz") as archive:
        found = members(archive)
        for needed in ["palveni-push", "palp", "README.txt", "LICENSE", "push.toml"]:
            if f"{top}/{needed}" not in found:
                fail(package, f"missing {top}/{needed}")
                return
        palp = found.get(f"{top}/palp")
        if palp and not (palp.issym() and palp.linkname == "palveni-push"):
            fail(package, "palp must be a symlink to palveni-push")
        binary = read(archive, found[f"{top}/palveni-push"])
        want = {"linux-x86_64": "x86_64", "linux-aarch64": "aarch64", "macos-universal": "universal"}[platform]
        if not arch_ok(machine(binary), want):
            fail(package, f"palveni-push is {machine(binary)}, want {want}")
        if platform.startswith("linux") and f"{top}/palveni-push.service" not in found:
            fail(package, "missing systemd unit palveni-push.service")

checked = 0
for path in args:
    if path.endswith(".spk"):
        check_spk(path)
    elif path.endswith(".fpk"):
        check_fpk(path)
    elif path.endswith(".tar.gz"):
        check_tarball(path)
    else:
        continue
    checked += 1
    print(f"verified: {path}")
if not checked:
    sys.exit("no packages given")
if problems:
    print("\n".join(problems), file=sys.stderr)
    sys.exit(1)
print(f"{checked} package(s) verified cleanly")
PY

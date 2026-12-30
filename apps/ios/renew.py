#!/usr/bin/env python3
"""Renew a registered Ritmiq release on one paired iPhone, from a macOS LaunchAgent."""
import argparse
import contextlib
import ctypes
import datetime as dt
import fcntl
import hashlib
import json
import os
from pathlib import Path
import plistlib
import subprocess
import sys
import time
import uuid

HOME = Path.home()
ROOT = HOME / "Library/Application Support/RitmiqFirma"
PROJECT = ROOT / "ios"
APP = ROOT / "build/Build/Products/Release-iphoneos/Ritmiq.app"
PROFILES = HOME / "Library/Developer/Xcode/UserData/Provisioning Profiles"
STATE = ROOT / "estado.json"
LABEL = "org.ritmiq.ios.renovar"
BUNDLE = "org.ritmiq.ios"
WINDOW = 4 * 86400
INTERVAL = 6 * 3600


class Pending(Exception):
    pass


def require(ok, message):
    if not ok:
        raise Pending(message)


def run(*args, timeout=60):
    # Never log raw command output: Xcode can include account details.
    result = subprocess.run(args, capture_output=True, timeout=timeout)
    if result.returncode:
        details = result.stderr + result.stdout
        if any(s in details for s in (b"No Accounts", b"Unable to log in", b"Xcode-Token")):
            raise Pending("Revisa la sesión en Xcode → Settings → Apple Accounts.")
        if b"Your team has no devices" in details or b"Unable to find a device matching" in details:
            raise Pending("Comprueba que Xcode reconoce el iPhone registrado como destino de firma.")
        if b"No profiles for" in details:
            raise Pending("Xcode no consiguió los perfiles de Ritmiq. Comprueba Signing & Capabilities.")
        if args[0] == "xcrun":
            raise Pending("Comprueba la conexión y el desbloqueo del iPhone.")
        raise Pending(f"Falló {args[0]} ({result.returncode}).")
    return result.stdout


def write(path, data):
    tmp = path.with_suffix(".tmp")
    tmp.write_bytes(data)
    tmp.replace(path)


def fingerprint():
    digest = hashlib.sha256()
    for name in ("Sources", "Bridge", "JamActivity", "JamWidget", "Generated",
                 "Ritmiq.xcodeproj/project.pbxproj", "Ritmiq.xcodeproj/xcshareddata/xcschemes/Ritmiq.xcscheme"):
        root = PROJECT / name
        require(root.exists(), "Faltan archivos de la versión registrada.")
        for path in sorted(root.rglob("*")) if root.is_dir() else [root]:
            if path.is_file() and path.name != ".DS_Store":
                digest.update(str(path.relative_to(PROJECT)).encode() + b"\0")
                digest.update(hashlib.sha256(path.read_bytes()).digest())
    return digest.hexdigest()


def device(state, *args, timeout=25):
    data = run("xcrun", "devicectl", "device", *args, "--device", state["udid"],
               "--timeout", str(timeout), "-q", "-j", "-", timeout=timeout + 15)
    return json.loads(data)["result"]


def installed(state):
    apps = device(state, "info", "apps", "--bundle-id", BUNDLE)["apps"]
    require(len(apps) == 1 and apps[0]["bundleIdentifier"] == BUNDLE and apps[0]["builtByDeveloper"],
            "Falta la app de desarrollo registrada.")
    app = apps[0]
    require([app["version"], app["bundleVersion"]] == state["release"],
            "Otra versión instalada. Registra el despliegue nuevo.")
    return app["url"]


def check_device(state, idle=False):
    info = device(state, "info", "details")
    require(info["hardwareProperties"]["udid"] == state["udid"] and
            info["connectionProperties"]["pairingState"] == "paired", "Comprueba el emparejamiento.")
    require(installed(state) == state["url"], "Cambió la instalación. Registra el despliegue nuevo.")
    if idle:
        require(not device(state, "info", "lockState")["passcodeRequired"], "Desbloquea el iPhone.")
        processes = device(state, "info", "processes")["runningProcesses"]
        require(not any("/Ritmiq.app/Ritmiq" in str(p.get("executable", "")) for p in processes),
                "Cierra Ritmiq cuando termines de escuchar para instalar la renovación.")
    return info["connectionProperties"]["transportType"]


def profile(path, state, bundle):
    p = plistlib.loads(run("security", "cms", "-D", "-i", path))
    require(p["Entitlements"]["application-identifier"] == state["team"] + "." + bundle
            and state["udid"] in p["ProvisionedDevices"], "Perfil ajeno al dispositivo o a la app.")
    return {"uuid": str(uuid.UUID(p["UUID"])),
            "expires": int(p["ExpirationDate"].replace(tzinfo=dt.timezone.utc).timestamp())}


def inspect(app, state):
    profiles = {}
    for path, bundle in ((app, BUNDLE), (app / "PlugIns/RitmiqJam.appex", BUNDLE + ".jam")):
        run("codesign", "--verify", "--deep", "--strict", path)
        info = plistlib.loads((path / "Info.plist").read_bytes())
        require(info["CFBundleIdentifier"] == bundle and
                [info["CFBundleShortVersionString"], info["CFBundleVersion"]] == state["release"],
                "La compilación no corresponde a la versión registrada.")
        profiles[bundle] = profile(path / "embedded.mobileprovision", state, bundle)
    return profiles


def expiry(profiles):
    return min(p["expires"] for p in profiles.values())


def stamp(seconds):
    return dt.datetime.fromtimestamp(seconds).astimezone().isoformat(timespec="seconds")


@contextlib.contextmanager
def unlocked(state):
    keychain = Path(state["keychain"])
    security = ctypes.CDLL("/System/Library/Frameworks/Security.framework/Security")
    handle, flags = ctypes.c_void_p(), ctypes.c_uint32()
    require(security.SecKeychainOpen(os.fsencode(keychain), ctypes.byref(handle)) == 0
            and security.SecKeychainGetStatus(handle, ctypes.byref(flags)) == 0,
            "No se puede consultar el llavero de firma.")
    locked = not flags.value & 1
    if locked:
        source = Path(state["unlock_file"])
        require(source.is_file() and not source.is_symlink() and source.stat().st_uid == os.getuid()
                and not (source.stat().st_mode & 0o077), "Comprueba los permisos del archivo de desbloqueo.")
        secret = source.read_bytes().rstrip(b"\n")
        require(security.SecKeychainUnlock(handle, len(secret), secret, True) == 0,
                "No se pudo desbloquear el llavero de firma.")
        del secret
    try:
        yield keychain
    finally:
        if locked:
            require(security.SecKeychainLock(handle) == 0, "Comprueba el bloqueo del llavero.")


def restore_profiles():
    for path in ROOT.glob("*.mobileprovision"):
        dest = PROFILES / path.name
        if not dest.exists():
            path.replace(dest)


def build(state, refresh=False):
    require(fingerprint() == state["fingerprint"], "Cambió el proyecto; registra la nueva versión.")
    restore_profiles()
    try:
        # If Xcode keeps using a soon-to-expire profile, temporarily set
        # aside only the two registered Ritmiq profiles. Never revoke them.
        if refresh:
            for bundle, recorded in state["profiles"].items():
                require(bundle in (BUNDLE, BUNDLE + ".jam"), "Identificador inesperado.")
                path = PROFILES / (str(uuid.UUID(recorded["uuid"])) + ".mobileprovision")
                if path.exists() and profile(path, state, bundle) == recorded:
                    backup = ROOT / path.name
                    require(not backup.exists(), "Comprueba la copia de seguridad del perfil.")
                    path.replace(backup)
        with unlocked(state) as keychain:
            # A cached extension signature can still seal yesterday's profile
            # even after Xcode copies the new embedded.mobileprovision.
            run("xcodebuild", "-quiet", "-project", PROJECT / "Ritmiq.xcodeproj",
                "-scheme", "Ritmiq", "-configuration", "Release",
                "-destination", "platform=iOS,id=" + state["udid"], "-destination-timeout", "40",
                "-derivedDataPath", ROOT / "build", "-disableAutomaticPackageResolution",
                "-allowProvisioningUpdates", "-allowProvisioningDeviceRegistration",
                "DEVELOPMENT_TEAM=" + state["team"],
                "OTHER_CODE_SIGN_FLAGS=--keychain=" + str(keychain), "clean", "build", timeout=900)
    finally:
        restore_profiles()
    require(fingerprint() == state["fingerprint"], "El proyecto cambió durante la firma.")
    return inspect(APP, state)


def register(args):
    root = Path(args.register).resolve()
    info = plistlib.loads((root / "Info.plist").read_bytes())
    state = dict(udid=args.udid, team=args.team, keychain=str(Path(args.keychain).resolve()),
                 unlock_file=str(Path(args.unlock_file).absolute()), fingerprint=fingerprint(),
                 release=[info["CFBundleShortVersionString"], info["CFBundleVersion"]])
    state["profiles"] = inspect(root, state)
    require(expiry(state["profiles"]) > time.time(), "Firma caducada.")
    state["url"] = installed(state)
    check_device(state)
    write(STATE, json.dumps(state).encode())
    target = ROOT / "renew.py"
    if Path(__file__).resolve() != target:
        write(target, Path(__file__).read_bytes())
    log = str(HOME / "Library/Logs/RitmiqFirma.log")
    agent = dict(Label=LABEL, ProgramArguments=["/usr/bin/python3", str(target)],
                 RunAtLoad=True, StartInterval=INTERVAL, ProcessType="Background",
                 StandardOutPath=log, StandardErrorPath=log)
    write(HOME / "Library/LaunchAgents" / (LABEL + ".plist"), plistlib.dumps(agent))
    return "Registro listo. Vigente hasta " + stamp(expiry(state["profiles"]))


def renew(state, test=False):
    now = time.time()
    current = expiry(state["profiles"])
    if not test and current - now > WINDOW:
        return "Vigente hasta " + stamp(current) + ". Próxima ventana: " + stamp(current - WINDOW)
    transport = check_device(state)
    profiles = build(state)
    if test:
        return f"Prueba sin instalar ({transport}): app y Jam firmadas hasta " + stamp(expiry(profiles))
    if expiry(profiles) <= max(current, time.time() + WINDOW):
        # A previous build can leave an intermediate profile in Xcode's cache
        # even when installation was postponed. Refresh what Xcode just used.
        profiles = build(dict(state, profiles=profiles), refresh=True)
    require(expiry(profiles) > max(current, time.time() + WINDOW),
            "Apple aún no amplió la vigencia de ambos perfiles.")
    check_device(state, idle=True)
    device(state, "install", "app", str(APP), timeout=180)
    new_url = installed(state)
    require(new_url != state["url"], "No se confirmó el reemplazo en el dispositivo.")
    state.update(profiles=profiles, url=new_url)
    write(STATE, json.dumps(state).encode())
    return f"Actualización instalada ({transport}). Vigente hasta " + stamp(expiry(profiles))


def main():
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--register", metavar="INSTALLED_APP")
    mode.add_argument("--test", action="store_true")
    mode.add_argument("--connection", action="store_true")
    for name in ("udid", "team", "keychain", "unlock-file"):
        parser.add_argument("--" + name)
    args = parser.parse_args()
    if args.register and not all((args.udid, args.team, args.keychain, args.unlock_file)):
        parser.error("Indica --udid, --team, --keychain y --unlock-file.")
    ROOT.mkdir(parents=True, exist_ok=True)
    code = 0
    try:
        with contextlib.ExitStack() as stack:
            # Coordinate with the existing signer while using the shared keychain.
            other = HOME / "Library/Application Support/KeplerFirma/lock"
            for path in [ROOT / "lock"] + ([other] if other.is_file() else []):
                lock = stack.enter_context(path.open("a"))
                fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
            restore_profiles()
            if args.register:
                message = register(args)
            else:
                state = json.loads(STATE.read_bytes())
                message = "Conexión: " + check_device(state) if args.connection else renew(state, args.test)
    except (Pending, OSError, subprocess.TimeoutExpired, ValueError, KeyError, plistlib.InvalidFileException) as exc:
        message = "Pendiente: " + (str(exc) if isinstance(exc, Pending) else type(exc).__name__)
        code = 1
    print(stamp(time.time()), message, flush=True)
    if not (args.register or args.test or args.connection) and (code or message.startswith("Actualización")):
        subprocess.run(["osascript", "-e", "on run argv", "-e",
                        'display notification (item 1 of argv) with title "Ritmiq · Firma iOS"',
                        "-e", "end run", message], capture_output=True, timeout=15)
    return code


if __name__ == "__main__":
    sys.exit(main())

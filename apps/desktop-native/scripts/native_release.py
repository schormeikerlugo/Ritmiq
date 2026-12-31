#!/usr/bin/env python3
"""Separate per-user Linux release channel for the GTK client."""
import argparse
import contextlib
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import sqlite3
import subprocess
import tempfile
import tomllib


ROOT = Path(__file__).resolve().parents[1]
HOME = Path.home()
LIB = HOME / ".local/lib/ritmiq-native"
DATA = Path(os.getenv("XDG_DATA_HOME", HOME / ".local/share"))
REMOTE = "ritmiq-native-releases/linux-x64"
TARGET = "ritmiq-native-linux-x64"
FILES = ("ritmiq-native", "icon.png")
SSH = ("-oBatchMode=yes", "-oStrictHostKeyChecking=yes", "-oUpdateHostKeys=no",
       "-oConnectTimeout=8", "-oForwardAgent=no")


def run(*args, timeout=180):
    subprocess.run(args, check=True, timeout=timeout, stdin=subprocess.DEVNULL)


def version(tag):
    match = re.fullmatch(r"(\d{1,6})\.(\d{1,6})\.(\d{1,6})(?:-(alpha|beta|rc)\.(\d{1,6}))?", tag)
    if not match:
        raise ValueError("Versión no válida")
    major, minor, patch, channel, number = match.groups()
    return int(major), int(minor), int(patch), ("alpha", "beta", "rc", None).index(channel), int(number or 0)


def digest(path):
    if path.is_symlink() or not path.is_file() or not 0 < path.stat().st_size <= 64 * 1024**2:
        raise ValueError("Archivo de la versión no válido")
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def verify(folder, key, *, manifest_only=False):
    run("openssl", "pkeyutl", "-verify", "-rawin", "-pubin", "-inkey", key,
        "-in", folder / "release.json", "-sigfile", folder / "release.sig")
    meta = json.loads((folder / "release.json").read_bytes())
    version(meta["version"])
    if meta["target"] != TARGET or set(meta["files"]) != set(FILES):
        raise ValueError("Canal o contenido incorrecto")
    if not manifest_only:
        for name in FILES:
            if digest(folder / name) != meta["files"][name]:
                raise ValueError("El contenido no coincide con la firma")
    return meta["version"]


def package(folder, key, binary, icon, tag):
    version(tag)
    if key.stat().st_mode & 0o077:
        raise ValueError("Se necesita una clave de publicación privada")
    folder.mkdir(mode=0o700, parents=True, exist_ok=False)
    for src, name in zip((binary, icon), FILES):
        shutil.copyfile(src, folder / name)
    (folder / FILES[0]).chmod(0o700)
    metadata = dict(target=TARGET, version=tag, files={f: digest(folder / f) for f in FILES})
    (folder / "release.json").write_text(json.dumps(metadata, sort_keys=True))
    run("openssl", "pkeyutl", "-sign", "-rawin", "-inkey", key,
        "-in", folder / "release.json", "-out", folder / "release.sig")
    run("openssl", "pkey", "-in", key, "-pubout", "-out", folder / "public.pem")
    verify(folder, folder / "public.pem")


def publish(folder, key):
    tag = verify(folder, key)
    run("ssh", *SSH, "cortex", f"install -d -m 700 {REMOTE}/{tag}")
    for name in (*FILES, "release.sig", "release.json"):
        dest = f"{REMOTE}/{tag}/{name}" if name in FILES else f"{REMOTE}/{name}"
        run("scp", "-q", *SSH, folder / name, f"cortex:{dest}.incoming")
        run("ssh", *SSH, "cortex", f"mv -f {dest}.incoming {dest}")


@contextlib.contextmanager
def locked():
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        raise ValueError("Se necesita Linux x86_64")
    LIB.mkdir(parents=True, mode=0o700, exist_ok=True)
    with (LIB / "update.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        with tempfile.TemporaryDirectory(dir=LIB) as tmp:
            yield Path(tmp)


def current(name):
    link = LIB / name
    if link.is_symlink():
        target = os.readlink(link)
        version(target)
        return target
    if link.exists():
        raise ValueError("Se conserva la instalación manual")
    return None


def activate(tag, stage):
    old = current("current")
    current("previous")
    if old == tag:
        return
    if old:
        (stage / "previous").symlink_to(old)
        (stage / "previous").replace(LIB / "previous")
    (stage / "current").symlink_to(tag)
    (stage / "current").replace(LIB / "current")


def backup(stage):
    db = DATA / "ritmiq-native/library.sqlite3"
    if db.is_file():
        with contextlib.closing(sqlite3.connect(db.as_uri() + "?mode=ro", uri=True)) as src:
            with contextlib.closing(sqlite3.connect(stage / "backup.sqlite3")) as dest:
                src.backup(dest)
                if dest.execute("PRAGMA quick_check").fetchone() != ("ok",):
                    raise ValueError("La copia de SQLite no supera la comprobación")
        (stage / "backup.sqlite3").chmod(0o600)
        (stage / "backup.sqlite3").replace(LIB / "before-update.sqlite3")


def update(folder=None, public_key=None):
    with locked() as stage:
        pinned = LIB / "public.pem"
        if pinned.exists() and public_key and pinned.read_bytes() != public_key.read_bytes():
            raise ValueError("La clave del canal ha cambiado")
        key = pinned if pinned.is_file() else public_key
        if key is None:
            raise ValueError("Primero instala el cliente con una clave pública de confianza")
        release = stage / "release"
        release.mkdir(mode=0o700)

        def fetch(name, prefix=""):
            if folder:
                shutil.copyfile(folder / name, release / name)
            else:
                run("scp", "-q", *SSH, f"cortex:{REMOTE}/{prefix}{name}", release / name)

        for name in ("release.json", "release.sig"):
            fetch(name)
        tag = verify(release, key, manifest_only=True)
        highest = LIB / "highest"
        if highest.exists() and version(tag) < version(highest.read_text()):
            raise ValueError("Versión anterior rechazada")
        dest = LIB / tag
        if dest.exists() or dest.is_symlink():
            if dest.is_symlink() or verify(dest, key) != tag or digest(dest / "release.json") != digest(release / "release.json"):
                raise ValueError("Versión local distinta de la publicada")
        else:
            for name in FILES:
                fetch(name, tag + "/")
            verify(release, key)
            (release / FILES[0]).chmod(0o700)
            subprocess.run([release / FILES[0], "--licenses"], stdin=subprocess.DEVNULL,
                           stdout=subprocess.DEVNULL, check=True, timeout=12)
            release.replace(dest)
        if not pinned.exists():
            shutil.copyfile(key, stage / "public.pem")
            (stage / "public.pem").replace(pinned)
        if folder is None and (LIB / "rolled-back").is_file() and (LIB / "rolled-back").read_text() == tag:
            print("Se conserva la reversión manual hasta que haya una versión nueva.")
            return
        if current("current") != tag:
            backup(stage)
            (stage / "highest").write_text(tag)
            (stage / "highest").replace(highest)
            activate(tag, stage)
            (LIB / "rolled-back").unlink(missing_ok=True)
        print(f"Ritmiq Native {tag} listo para el próximo inicio.")


def rollback():
    with locked() as stage:
        tag = current("previous")
        if not tag or (LIB / tag).is_symlink() or verify(LIB / tag, LIB / "public.pem") != tag:
            raise ValueError("No hay una versión anterior verificada")
        (stage / "rolled-back").write_text(current("current"))
        (stage / "rolled-back").replace(LIB / "rolled-back")
        activate(tag, stage)
        print(f"Versión restaurada: {tag}. Los datos del perfil se conservan.")


def install(folder, key, automatic):
    update(folder, key)
    script = LIB / "native_release.py"
    if script.resolve() != Path(__file__).resolve():
        shutil.copyfile(__file__, script)
    desktop = DATA / "applications/org.ritmiq.Native.desktop"
    desktop.parent.mkdir(parents=True, exist_ok=True)
    desktop.write_text(f"""[Desktop Entry]
Type=Application
Name=Ritmiq Native
Exec="{LIB}/current/ritmiq-native" %F
Icon={LIB}/current/icon.png
Terminal=false
Categories=AudioVideo;Audio;Player;
""")
    if automatic:
        units = HOME / ".config/systemd/user"
        units.mkdir(parents=True, exist_ok=True)
        (units / "ritmiq-native-update.service").write_text("""[Unit]
Description=Comprobar versión firmada de Ritmiq Native
[Service]
Type=oneshot
ExecStart=/usr/bin/python3 -B %h/.local/lib/ritmiq-native/native_release.py update
""")
        (units / "ritmiq-native-update.timer").write_text("""[Unit]
Description=Actualizar Ritmiq Native
[Timer]
OnStartupSec=4min
OnUnitActiveSec=12h
RandomizedDelaySec=120
[Install]
WantedBy=timers.target
""")
        run("systemctl", "--user", "daemon-reload")
        run("systemctl", "--user", "enable", "--now", "ritmiq-native-update.timer")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="command", required=True)
    for name in ("package", "publish", "install"):
        cmd = commands.add_parser(name)
        cmd.add_argument("folder", type=Path)
        cmd.add_argument("key", type=Path, help="clave privada para package; pública de confianza para install/publish")
        if name == "install":
            cmd.add_argument("--automatic", action="store_true")
    commands.add_parser("update")
    commands.add_parser("rollback")
    args = parser.parse_args()
    if args.command == "package":
        run("cargo", "build", "--release", "--locked", "--manifest-path", ROOT / "Cargo.toml", timeout=900)
        package(args.folder, args.key, ROOT / "target/release/ritmiq-native",
                ROOT.parents[1] / "packages/ui/src/assets/icon-mark.png",
                tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"])
    elif args.command == "publish":
        publish(args.folder, args.key)
    elif args.command == "install":
        install(args.folder, args.key, args.automatic)
    elif args.command == "update":
        update()
    else:
        rollback()

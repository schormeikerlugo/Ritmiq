#!/usr/bin/env python3
"""Publish a signed AppImage to a private SSH host, or install a verified update."""
import argparse
import fcntl
import hashlib
import json
import os
from pathlib import Path
import platform
import re
import shutil
import subprocess
import tempfile


HOME = Path.home()
KEY = HOME / ".config/ritmiq-release/key.pem"
LIB = HOME / ".local/lib/ritmiq-desktop"
APPS = HOME / "Applications"
CURRENT = APPS / "Ritmiq.AppImage"
REMOTE = "ritmiq-desktop-releases/linux-x64"
SSH = ["-o", "BatchMode=yes", "-o", "StrictHostKeyChecking=yes", "-o", "UpdateHostKeys=no",
       "-o", "ConnectTimeout=6", "-o", "ForwardAgent=no"]


def run(*args, timeout=300):
    subprocess.run(args, timeout=timeout, check=True, stdin=subprocess.DEVNULL)


def version(value):
    if not isinstance(value, str) or not re.fullmatch(r"(?:0|[1-9]\d{0,6})(?:\.(?:0|[1-9]\d{0,6})){2}", value):
        raise ValueError("Versión no válida")
    return tuple(map(int, value.split(".")))


def digest(path):
    h = hashlib.sha256()
    with path.open("rb") as f:
        for chunk in iter(lambda: f.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def check_file(path, meta):
    if path.stat().st_size != meta["size"] or digest(path) != meta["sha256"]:
        raise ValueError("El archivo recibido no coincide con la versión firmada.")


def verify(folder, public_key):
    manifest = folder / "release.json"
    run("openssl", "pkeyutl", "-verify", "-rawin", "-pubin", "-inkey", public_key,
        "-in", manifest, "-sigfile", folder / "release.sig")
    data = json.loads(manifest.read_bytes())
    version(data["version"])
    if data["target"] != "ritmiq-linux-x64" or not 0 < data["size"] <= 512 * 1024 * 1024:
        raise ValueError("Paquete no compatible")
    return data


def init_key():
    KEY.parent.mkdir(parents=True, mode=0o700, exist_ok=True)
    if KEY.exists():
        raise ValueError("Ya existe una clave de publicación. Se conserva sin cambios.")
    with KEY.open("xb") as f:
        subprocess.run(["openssl", "genpkey", "-algorithm", "Ed25519"], stdout=f, check=True)
    run("openssl", "pkey", "-in", KEY, "-pubout", "-out", KEY.with_name("public.pem"))


def publish(image):
    info = json.loads((Path(__file__).resolve().parents[1] / "package.json").read_bytes())
    tag = info["version"]
    version(tag)
    if image.name != f"Ritmiq-{tag}.AppImage" or not image.is_file():
        raise ValueError("El nombre no corresponde a la versión de Desktop.")
    if KEY.stat().st_mode & 0o077:
        raise ValueError("La clave debe ser privada.")
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp)
        manifest = folder / "release.json"
        sig = folder / "release.sig"
        manifest.write_text(json.dumps(dict(target="ritmiq-linux-x64", version=tag,
                                            size=image.stat().st_size, sha256=digest(image))))
        run("openssl", "pkeyutl", "-sign", "-rawin", "-inkey", KEY, "-in", manifest, "-out", sig)
        verify(folder, KEY.with_name("public.pem"))
        # Upload the large file first. Switch both metadata files only after
        # all copies succeeded. A concurrent reader rejects mixed signatures.
        run("ssh", *SSH, "cortex", f"install -d -m 700 {REMOTE}")
        for path in [image, manifest, sig]:
            run("scp", "-q", *SSH, path, f"cortex:{REMOTE}/{path.name}.incoming")
        for path in [image, sig, manifest]:
            run("ssh", *SSH, "cortex", f"mv -f {REMOTE}/{path.name}.incoming {REMOTE}/{path.name}")
    print(f"Ritmiq {tag} publicado en Cortex.")


def fetch(name, destination):
    run("scp", "-q", *SSH, f"cortex:{REMOTE}/{name}", destination)


def update():
    if platform.system() != "Linux" or platform.machine() != "x86_64":
        raise ValueError("Se necesita Linux x86_64.")
    APPS.mkdir(mode=0o700, exist_ok=True)
    with (LIB / "update.lock").open("a") as lock, tempfile.TemporaryDirectory(dir=APPS) as tmp:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        folder = Path(tmp)
        for name in ("release.json", "release.sig"):
            fetch(name, folder / name)
        meta = verify(folder, LIB / "public.pem")
        tag = meta["version"]
        if CURRENT.is_symlink():
            match = re.fullmatch(r"Ritmiq-([0-9.]+)\.AppImage", os.readlink(CURRENT))
            if not match:
                raise ValueError("Enlace local no administrado por Ritmiq.")
            if version(match[1]) > version(tag):
                raise ValueError("Se rechazó una versión anterior.")
            if match[1] == tag and CURRENT.is_file():
                check_file(CURRENT, meta)
                print(f"Ritmiq {tag} está al día.")
                return
        elif CURRENT.exists():
            raise ValueError("Se conserva la instalación manual existente.")
        name = f"Ritmiq-{tag}.AppImage"
        image = APPS / name
        if image.exists() or image.is_symlink():
            if image.is_symlink():
                raise ValueError("Archivo de destino inesperado.")
            check_file(image, meta)
        else:
            download = folder / name
            fetch(name, download)
            check_file(download, meta)
            download.chmod(0o700)
            download.replace(image)
        # Running instances continue using their original inode.
        link = folder / "current"
        link.symlink_to(name)
        link.replace(CURRENT)
        print(f"Ritmiq {tag} listo para el próximo inicio.")


def install(public_key, icon):
    LIB.mkdir(parents=True, exist_ok=True, mode=0o700)
    target = LIB / "public.pem"
    if target.exists() and target.read_bytes() != public_key.read_bytes():
        raise ValueError("La clave de actualización ha cambiado. Se necesita revisión manual.")
    if not target.exists():
        shutil.copyfile(public_key, target)
    update()
    shutil.copyfile(__file__, LIB / "update.py")
    shutil.copyfile(icon, LIB / "icon.png")
    launch = LIB / "launch"
    launch.write_text('''#!/bin/sh
set -eu
if ! ldconfig -p 2>/dev/null | grep -q 'libfuse.so.2' || [ ! -r /dev/fuse ]; then
    export APPIMAGE_EXTRACT_AND_RUN=1
fi
exec "$HOME/Applications/Ritmiq.AppImage" "$@"
''')
    launch.chmod(0o700)
    entry = HOME / ".local/share/applications/ritmiq.desktop"
    entry.parent.mkdir(parents=True, exist_ok=True)
    if entry.exists() and not (LIB / "previous.desktop").exists():
        shutil.copy2(entry, LIB / "previous.desktop")
    entry.write_text(f"""[Desktop Entry]
Name=Ritmiq
Comment=Reproductor de música y biblioteca sin conexión
Exec="{launch}"
TryExec={launch}
Icon={LIB / 'icon.png'}
Terminal=false
Type=Application
StartupWMClass=@ritmiq/desktop
Categories=AudioVideo;Audio;Player;
""")
    entry.chmod(0o644)
    units = HOME / ".config/systemd/user"
    units.mkdir(parents=True, exist_ok=True)
    (units / "ritmiq-desktop-update.service").write_text("""[Unit]
Description=Comprobar la actualización firmada de Ritmiq Desktop
[Service]
Type=oneshot
ExecStart=/usr/bin/python3 -I %h/.local/lib/ritmiq-desktop/update.py update
TimeoutStartSec=10min
UMask=0077
""")
    (units / "ritmiq-desktop-update.timer").write_text("""[Unit]
Description=Revisar Ritmiq al iniciar sesión y cada doce horas
[Timer]
OnStartupSec=10min
OnUnitActiveSec=12h
RandomizedDelaySec=2min
[Install]
WantedBy=timers.target
""")
    if shutil.which("update-desktop-database"):
        run("update-desktop-database", entry.parent)
    run("systemctl", "--user", "daemon-reload")
    run("systemctl", "--user", "enable", "--now", "ritmiq-desktop-update.timer")


if __name__ == "__main__":
    os.umask(0o077)
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action", required=True)
    commands.add_parser("init-key")
    commands.add_parser("publish").add_argument("image", type=Path)
    setup = commands.add_parser("install")
    setup.add_argument("public_key", type=Path)
    setup.add_argument("icon", type=Path)
    commands.add_parser("update")
    args = parser.parse_args()
    if args.action == "init-key":
        init_key()
    elif args.action == "publish":
        publish(args.image.resolve())
    elif args.action == "install":
        install(args.public_key, args.icon)
    else:
        update()

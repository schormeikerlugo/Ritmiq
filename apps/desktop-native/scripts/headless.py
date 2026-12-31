"""Run GTK tests in a private Broadway or headless Wayland session."""
import os
import shutil
from pathlib import Path
import subprocess
import sys
import tempfile
import time


def main(argv):
    with tempfile.TemporaryDirectory(prefix="ritmiq-gtk-") as tmp:
        if argv[0] == "--host-theme":
            # Reproduce the user's CSS priority without sharing the real
            # profile, SQLite, settings, session bus or credentials.
            argv = argv[1:]
            source = Path(os.getenv("XDG_CONFIG_HOME", Path.home()/".config"))/"gtk-4.0"
            target = Path(tmp)/"gtk-4.0"
            target.mkdir()
            for name in ("gtk.css", "gtk-dark.css"):
                css = (source/name).resolve()
                if css.is_file():
                    shutil.copyfile(css, target/name)
                    for imported in css.parent.glob("*.css"):
                        if imported.is_file() and not (target/imported.name).exists():
                            shutil.copyfile(imported, target/imported.name)
            if (source/"assets").is_dir():
                (target/"assets").symlink_to((source/"assets").resolve(), target_is_directory=True)
        env = dict(os.environ, XDG_RUNTIME_DIR=tmp, HOME=tmp, XDG_CONFIG_HOME=tmp,
                   XDG_CACHE_HOME=tmp, XDG_DATA_HOME=tmp, GDK_BACKEND="broadway",
                   BROADWAY_DISPLAY=":7", GTK_A11Y="none", GSK_RENDERER="cairo",
                   GSETTINGS_BACKEND="memory", GDK_SCALE="1", GDK_DPI_SCALE="1")
        for key in ["DISPLAY", "WAYLAND_DISPLAY", "GTK_THEME", "DBUS_SESSION_BUS_ADDRESS",
                    "HYPRLAND_INSTANCE_SIGNATURE"]:
            env.pop(key, None)
        if argv[0] == "--wayland":
            env.update(GDK_BACKEND="wayland", WLR_BACKENDS="headless", WLR_RENDERER="pixman",
                       WLR_LIBINPUT_NO_DEVICES="1", WLR_HEADLESS_OUTPUTS="1")
            return subprocess.run(["cage", "-d", "--", *argv[1:]], env=env, timeout=220).returncode
        socket = Path(tmp) / "web.socket"
        with subprocess.Popen(["gtk4-broadwayd", "--unixsocket", socket, ":7"], env=env) as display:
            try:
                deadline = time.monotonic() + 5
                while not socket.exists():
                    if display.poll() is not None or time.monotonic() >= deadline:
                        raise RuntimeError("Falló la creación de la pantalla GTK aislada")
                    time.sleep(0.01)
                # Without a browser, Broadway can limit each window to one
                # frame per second. Allow for the extra resize test cases.
                return subprocess.run(argv, env=env, timeout=180).returncode
            finally:
                display.terminate()


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))

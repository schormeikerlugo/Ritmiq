"""Time complete Linux clients to a visible login screen on private headless Wayland."""
import argparse
from contextlib import contextmanager
import hashlib
import io
import json
import os
from pathlib import Path
import signal
import statistics
import subprocess
import tempfile
import time

from PIL import Image, ImageChops
from benchmark import ASAR_HASH, ROOT, measure, tree


def screen():
    # Never capture the desktop: accept only the headless output of our test cage.
    ppm = subprocess.check_output(['grim', '-o', 'HEADLESS-1', '-s', '0.25', '-t', 'ppm', '-'],
                                  timeout=4, stderr=subprocess.PIPE)
    return Image.open(io.BytesIO(ppm)).convert('RGB')


def matches(screen, target, electron):
    if screen.size != target.size:
        return False
    # Electron's left-hand waveform animates continuously. Compare only
    # the login form region of each client, never the moving backdrop.
    x = 0.75 if electron else 0.60
    w, h = target.size
    region = (round((x-.13)*w), round(.24*h), round((x+.13)*w), round(.75*h))
    diff = ImageChops.difference(screen.crop(region), target.crop(region)).convert('L')
    pixels = diff.histogram()
    return sum(pixels[9:]) / sum(pixels) < 0.005


@contextmanager
def isolated(binary, electron):
    runtime = Path(os.environ['XDG_RUNTIME_DIR'])
    with tempfile.TemporaryDirectory(prefix='ritmiq-clean-') as tmp:
        # A separate network namespace keeps the production LAN server, local
        # port and updater isolated. Do not mount the real HOME or session bus.
        cmd = ['bwrap', '--unshare-net', '--unshare-pid', '--die-with-parent',
               '--ro-bind', '/usr', '/usr', '--ro-bind', '/etc', '/etc',
               '--proc', '/proc', '--dev', '/dev', '--tmpfs', '/tmp',
               '--bind', tmp, '/profile', '--bind', str(runtime), '/session']
        for folder in ['/bin', '/sbin', '/lib', '/lib64']:
            if Path(folder).exists():
                cmd.extend(['--ro-bind', folder, folder])
        cmd.extend(['--ro-bind', str(binary.parent), '/client', '--chdir', '/profile',
                    'dbus-run-session', '--', '/client/'+binary.name])
        if electron:
            cmd.extend(['--disable-gpu', '--ozone-platform=wayland', '--password-store=basic'])
        env = dict(PATH='/usr/bin:/bin', HOME='/profile', XDG_CONFIG_HOME='/profile/.config',
                   XDG_DATA_HOME='/profile/.local/share', XDG_CACHE_HOME='/profile/.cache',
                   XDG_STATE_HOME='/profile/.state', XDG_RUNTIME_DIR='/session',
                   WAYLAND_DISPLAY=os.environ['WAYLAND_DISPLAY'], GDK_BACKEND='wayland',
                   LANG=os.getenv('LANG', 'C.UTF-8'), GSK_RENDERER='cairo', GTK_A11Y='none',
                   GSETTINGS_BACKEND='memory')
        start = time.monotonic()
        with subprocess.Popen(cmd, start_new_session=True, env=env, stdout=subprocess.DEVNULL,
                              stderr=subprocess.DEVNULL) as runner:
            try:
                yield runner, start
            finally:
                if runner.poll() is None:
                    os.killpg(runner.pid, signal.SIGTERM)
                    try:
                        runner.wait(timeout=3)
                    except subprocess.TimeoutExpired:
                        os.killpg(runner.pid, signal.SIGKILL)


def executable(runner, name):
    for pid in tree(runner.pid):
        if (Path('/proc')/str(pid)/'comm').read_text().strip() == name[:15]:
            return pid
    raise RuntimeError(f'No se encontró el cliente {name}')


def run(binary, electron, repeats, seconds):
    # Each client has its own reference, captured after its login view settles.
    with isolated(binary, electron) as (app, _):
        time.sleep(4)
        if app.poll() is not None:
            raise RuntimeError(f'No arrancó {binary.name}: {app.returncode}')
        target = screen()
        if target.getcolors(40) is not None:
            raise RuntimeError('El cliente no pintó la pantalla de acceso')
        executable(app, binary.name)
    starts = []
    for i in range(repeats):
        deadline=time.monotonic()+3
        while screen().getbbox() is not None:
            if time.monotonic()>deadline:
                raise RuntimeError('El compositor aún muestra la ventana anterior')
            time.sleep(0.03)
        with isolated(binary, electron) as (app, start):
            while True:
                if app.poll() is not None or time.monotonic()-start > 10:
                    raise RuntimeError('No apareció la pantalla de acceso')
                if matches(screen(), target, electron):
                    starts.append(round((time.monotonic()-start)*1000, 1))
                    break
                time.sleep(0.012)
            if i == repeats-1:
                time.sleep(3)
                pid = executable(app, binary.name)
                idle = measure(pid, seconds)
                if not matches(screen(), target, electron):
                    raise RuntimeError('La pantalla cambió durante el ensayo')
    return dict(login_ms=starts, median_ms=statistics.median(starts), idle=idle,
                binary_mib=round(binary.stat().st_size/1048576, 2))


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--unpacked', type=Path)
    parser.add_argument('--native-only', type=Path, metavar='BINARY',
                        help='Medir otro ejecutable nativo sin volver a iniciar Electron')
    parser.add_argument('--seconds', type=int, default=20, choices=range(2, 31))
    parser.add_argument('--repeats', type=int, default=3, choices=range(1, 6))
    args = parser.parse_args()
    if (os.getenv('WLR_BACKENDS') != 'headless' or os.getenv('GDK_BACKEND') != 'wayland'
            or os.getenv('HOME') != os.getenv('XDG_RUNTIME_DIR')
            or not Path.home().name.startswith('ritmiq-gtk-')
            or '/' in os.environ['WAYLAND_DISPLAY']
            or not (Path.home()/os.environ['WAYLAND_DISPLAY']).is_socket()):
        parser.error('Usar scripts/headless.py --wayland')
    if args.native_only:
        binaries = [('native',args.native_only)]
    else:
        if not args.unpacked:
            parser.error('Especifica --unpacked o --native-only')
        archive = args.unpacked/'resources/app.asar'
        if hashlib.sha256(archive.read_bytes()).hexdigest() != ASAR_HASH:
            parser.error('La referencia de Electron no coincide con la versión auditada')
        binaries = [('electron', args.unpacked/'ritmiq'), ('native', ROOT/'target/release/ritmiq-native')]
    args.output.parent.mkdir(exist_ok=True, parents=True)
    results = {}
    for name, path in binaries:
        results[name] = run(path.resolve(), name == 'electron', args.repeats, args.seconds)
        print(name, results[name], flush=True)
        args.output.write_text(json.dumps(results, indent=2)+'\n')

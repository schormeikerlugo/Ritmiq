"""Verify that the login waveform moves and honors reduced motion on private Wayland."""
import argparse
import io
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import time

from PIL import Image, ImageChops


def frame():
    raw = subprocess.check_output(['grim', '-o', 'HEADLESS-1', '-t', 'ppm', '-'], timeout=4)
    return Image.open(io.BytesIO(raw)).convert('RGB')


def trial(binary, output, reduced):
    with tempfile.TemporaryDirectory(prefix='ritmiq-motion-') as tmp:
        env = dict(os.environ, HOME=tmp, XDG_CONFIG_HOME=tmp, XDG_CACHE_HOME=tmp,
                   XDG_DATA_HOME=tmp, XDG_STATE_HOME=tmp, G_DEBUG='fatal-warnings')
        folder = Path(tmp)/'ritmiq-native'
        folder.mkdir()
        db = sqlite3.connect(folder/'library.sqlite3')
        db.execute('CREATE TABLE preferences(key TEXT PRIMARY KEY, value TEXT NOT NULL)')
        db.execute('INSERT INTO preferences VALUES(?, ?)', ['desktop', json.dumps(['dark', reduced, 75, 75])])
        db.commit()
        db.close()
        with subprocess.Popen([binary], env=env) as app:
            try:
                subprocess.run(['gdbus', 'wait', '--session', '--timeout', '8',
                                'org.mpris.MediaPlayer2.ritmiq_native'], check=True)
                time.sleep(1.7)
                first = frame()
                time.sleep(.65)
                second = frame()
                if app.poll() is not None or first.size != (1280,720):
                    raise RuntimeError('La ventana de prueba no está disponible')
                zone = (35, 285, 600, 442)
                cropped = second.crop(zone)
                if sum(cropped.convert('L').histogram()[100:]) < 2000:
                    raise RuntimeError('No se encontró la onda')
                diff = ImageChops.difference(first.crop(zone), cropped)
                changed = sum(diff.convert('L').histogram()[9:])
                if (reduced and changed) or (not reduced and changed < 1000):
                    raise RuntimeError(f'Movimiento inesperado: {changed} píxeles')
                tag = 'reduced' if reduced else 'motion'
                second.save(output/f'{tag}.png')
                print(tag, changed, 'píxeles cambiaron en la onda')
            finally:
                app.terminate()


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('binary', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    if (os.getenv('WLR_BACKENDS') != 'headless' or os.getenv('GDK_BACKEND') != 'wayland'
            or os.getenv('HOME') != os.getenv('XDG_RUNTIME_DIR')
            or not Path.home().name.startswith('ritmiq-gtk-')
            or '/' in os.environ['WAYLAND_DISPLAY']
            or not (Path.home()/os.environ['WAYLAND_DISPLAY']).is_socket()):
        parser.error('Se requiere scripts/headless.py --wayland dbus-run-session -- …')
    args.output.mkdir(parents=True, exist_ok=True)
    for reduced in (False, True):
        trial(args.binary.resolve(), args.output, reduced)

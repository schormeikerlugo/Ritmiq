"""Compare the two Linux renderers in a private Wayland and PipeWire session."""
from contextlib import ExitStack, contextmanager
from pathlib import Path
import argparse
import hashlib
import json
import os
import runpy
import select
import signal
import sqlite3
import statistics
import subprocess
import tempfile
import time
import uuid


ROOT = Path(__file__).resolve().parents[1]
DESKTOP = ROOT.parent / 'desktop'
AUDIO = runpy.run_path(str(ROOT / 'scripts/audio-test.py'))
ASAR_HASH = '4967f0a69f28e5b38b2868c9bf87385571d92fca85d26a68ef662539f8b84c86'


def seed(home, count, tone):
    """Use the visual reference's identifiers and order, never a user's files."""
    data = json.loads(subprocess.check_output([
        'node', '-e', "console.log(JSON.stringify(require('./fixtures.cjs')))"
    ], cwd=DESKTOP / 'visual'))
    tracks = data['tracks']
    media = []
    for i in range(count):
        t = tracks[i % len(tracks)]
        media.append(dict(title=t['title'], artist=t['artist'], album=t['album'],
                          art=i % 32 if t['cover_url'] else None, seconds=t['duration_seconds'],
                          plays=0, path=str(tone)))
    index = {t['id']: i for i, t in enumerate(tracks)}
    lists = {}
    for i, item in enumerate(data['lists']):
        ids = [index[m['track_id']] for m in data['membership'] if m['playlist_id'] == item['id']]
        lists[i] = dict(key=str(uuid.UUID(item['id'])), title=item['name'], album=None,
                        art=i+9 if item['cover_url'] else None, tracks=list(range(count)) if i == 1 else ids)
    snapshot = dict(media=media, lists=lists, order=list(lists), next_id=len(lists),
                    library=list(range(count)), downloaded=list(range(0, count, 3)))
    db = home / 'ritmiq-native/library.sqlite3'
    db.parent.mkdir()
    with sqlite3.connect(db) as conn:
        conn.execute('CREATE TABLE profiles(owner TEXT PRIMARY KEY, version INTEGER, snapshot TEXT)')
        conn.execute("INSERT INTO profiles VALUES('local',1,?)", [json.dumps(snapshot)])
    conn.close()


def tree(pid):
    """All descendants, including Chromium zygote children. Never count unrelated clients."""
    todo = [pid]
    ticks = {}
    while todo:
        child = todo.pop()
        if child in ticks:
            continue
        proc = Path('/proc') / str(child)
        try:
            stat = (proc / 'stat').read_text().rsplit(')', 1)[1].split()
            ticks[child] = int(stat[11]) + int(stat[12])
            for path in (proc / 'task').glob('*/children'):
                todo.extend(map(int, path.read_text().split()))
        except (FileNotFoundError, ProcessLookupError):
            continue
    if pid not in ticks:
        raise RuntimeError('El proceso terminó antes de tiempo')
    return ticks


def memory(pids):
    rss, pss, missing = 0, 0, 0
    for pid in pids:
        proc = Path('/proc') / str(pid)
        rss += int((proc / 'statm').read_text().split()[1]) * os.sysconf('SC_PAGE_SIZE') // 1024
        try:
            lines = (proc / 'smaps_rollup').read_text().splitlines()
            pss += int(next(l.split()[1] for l in lines if l.startswith('Pss:')))
        except PermissionError:
            missing += 1
    return dict(processes=len(pids), rss_sum_mib=round(rss/1024, 2),
                pss_mib=None if missing else round(pss/1024, 2), inaccessible=missing)


def measure(pid, seconds):
    before = tree(pid)
    start = time.monotonic()
    time.sleep(seconds)
    after = tree(pid)
    elapsed = time.monotonic()-start
    if after.keys() != before.keys():
        raise RuntimeError('Cambió el árbol de procesos durante la muestra; repite el ensayo')
    ticks = sum(after.values())-sum(before.values())
    return dict(seconds=round(elapsed, 2), **memory(after),
                cpu_percent_one_core=round(100*ticks/os.sysconf('SC_CLK_TCK')/elapsed, 2))


def ready(app, command=None):
    if command:
        app.stdin.write((command+'\n').encode())
        app.stdin.flush()
    deadline = time.monotonic()+15
    while time.monotonic() < deadline:
        if not select.select([app.stdout], [], [], max(0, deadline-time.monotonic()))[0]:
            break
        line = app.stdout.readline()
        if not line:
            break
        if line.startswith(b'READY '):
            _, w, h, seconds, playing = line.split()
            if int(w) < 900 or int(h) < 500:
                raise RuntimeError('La ventana no está visible')
            return [int(w), int(h)], float(seconds), playing == b'true'
    raise RuntimeError(f'Sin respuesta del cliente ({command or "inicio"})')


@contextmanager
def client(cmd, env, count):
    with tempfile.TemporaryDirectory(prefix='ritmiq-client-') as tmp:
        home = Path(tmp)
        (home/'.ritmiq-benchmark').touch()
        if count and len(cmd) == 1:
            seed(home, count, env['RQ_TONE'])
        clean = dict(env, HOME=tmp, XDG_DATA_HOME=tmp, XDG_CONFIG_HOME=tmp, XDG_STATE_HOME=tmp,
                     XDG_CACHE_HOME=tmp, RQ_COUNT=str(count))
        start = time.monotonic()
        with subprocess.Popen(cmd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                              env=clean, start_new_session=True) as app:
            try:
                size, _, _ = ready(app)
                yield app, size, round((time.monotonic()-start)*1000, 1)
            finally:
                if app.poll() is None:
                    try:
                        app.stdin.write(b'quit\n')
                        app.stdin.flush()
                        app.wait(timeout=4)
                    except (BrokenPipeError, subprocess.TimeoutExpired):
                        if app.poll() is None:
                            os.killpg(app.pid, signal.SIGKILL)


def output_active(env):
    graph = AUDIO['graph'](env)
    return any(n['type'] == 'PipeWire:Interface:Node' and
               n['info']['props'].get('media.class') == 'Stream/Output/Audio' and
               n['info']['state'] == 'running' for n in graph)


def compare(cmd, env, seconds, repeats):
    starts = []
    for _ in range(repeats):
        with client(cmd, env, 0) as (_, size, ms):
            starts.append(ms)
    result = dict(login_ms=starts, median_ms=statistics.median(starts), size=size)
    with client(cmd, env, 48) as (app, size, _):
        assert size == result['size']
        time.sleep(3)
        if output_active(env):
            raise RuntimeError('Salida activa en reposo')
        result['playlist'] = measure(app.pid, seconds)
        ready(app, 'play')
        time.sleep(3)
        _, start, playing = ready(app, 'position')
        if not playing or not output_active(env):
            raise RuntimeError(f'No hay reproducción en la salida privada: {start}, {playing}')
        result['flac'] = measure(app.pid, seconds)
        _, end, playing = ready(app, 'position')
        if not playing or not output_active(env) or abs(end-start-seconds) > 1.5:
            raise RuntimeError('No avanzó el audio durante todo el intervalo')
        result['flac']['advanced_s'] = round(end-start, 2)
    return result


def large(cmd, env):
    result = {}
    with client(cmd, env, 1065) as (app, size, _):
        ready(app, 'play')
        time.sleep(2)
        if not output_active(env):
            raise RuntimeError('Falta el flujo de audio')
        result['playlist'] = memory(tree(app.pid))
        for key, action in [('queue', 'queue'), ('close_queue', 'queue'), ('add', 'add'), ('back', 'list')]:
            start = time.monotonic()
            ready(app, action)
            ms = round((time.monotonic()-start)*1000, 1)
            result[key] = dict(paint_ms=ms, **memory(tree(app.pid)))
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--seconds', type=int, default=20, choices=range(2, 31))
    parser.add_argument('--repeats', type=int, default=3, choices=range(1, 6))
    parser.add_argument('--client', choices=['native','electron','both'], default='both')
    parser.add_argument('--native', type=Path, default=ROOT/'target/release/examples/performance')
    args = parser.parse_args()
    if (os.getenv('WLR_BACKENDS') != 'headless' or os.getenv('GDK_BACKEND') != 'wayland'
            or not os.getenv('DBUS_SESSION_BUS_ADDRESS') or os.getenv('HOME') != os.getenv('XDG_RUNTIME_DIR')):
        parser.error('Usar scripts/headless.py --wayland dbus-run-session -- python3 …')
    commands = {}
    archive = Path(os.getenv('RQ_ASAR', DESKTOP/'release/linux-unpacked/resources/app.asar')).resolve()
    if args.client != 'native':
        if hashlib.sha256(archive.read_bytes()).hexdigest() != ASAR_HASH:
            parser.error('Se requiere app.asar de Ritmiq 1.13.0')
        binary = os.getenv('RQ_ELECTRON') or subprocess.check_output(
            ['node','-p',"require('electron')"], cwd=DESKTOP, text=True).strip()
        commands['electron'] = [binary, ROOT/'scripts/electron-benchmark.cjs', '--ozone-platform=wayland',
                                '--disable-gpu', '--lang=es-419', '--password-store=basic']
    if args.client != 'electron':
        commands['native'] = [args.native.resolve()]
    args.output.parent.mkdir(exist_ok=True, parents=True)
    results = {}
    with tempfile.TemporaryDirectory(prefix='ritmiq-graph-') as tmp, ExitStack() as stack:
        root = Path(tmp)
        tone = root/'tone.flac'
        AUDIO['tone'](tone, 'flac', args.seconds+45)
        env = {k:os.environ[k] for k in ['PATH','LD_LIBRARY_PATH','WAYLAND_DISPLAY','XDG_RUNTIME_DIR',
               'HOME','LANG','GDK_BACKEND','GSK_RENDERER','GTK_A11Y','GSETTINGS_BACKEND','DBUS_SESSION_BUS_ADDRESS',
               'GST_PLUGIN_PATH_1_0','WLR_BACKENDS'] if k in os.environ}
        env.update(XDG_CONFIG_HOME=tmp, XDG_STATE_HOME=tmp, PIPEWIRE_RUNTIME_DIR=tmp,
                   PIPEWIRE_REMOTE='ritmiq-test', PULSE_RUNTIME_PATH=tmp+'/pulse',
                   PULSE_SERVER='unix:'+tmp+'/pulse/native', RQ_ASAR=str(archive), RQ_TONE=str(tone))
        AUDIO['server'](env, stack)
        pulse = stack.enter_context(subprocess.Popen(['pipewire-pulse'], env=env))
        stack.callback(pulse.terminate)
        for name, cmd in commands.items():
            print('Midiendo', name, flush=True)
            entry = compare(cmd, env, args.seconds, args.repeats)
            if name == 'native':
                entry['large'] = large(cmd, env)
            results[name] = entry
            print(entry, flush=True)
            args.output.write_text(json.dumps(results, indent=2)+'\n')
        if len(results) == 2 and results['native']['size'] != results['electron']['size']:
            raise RuntimeError('Los tamaños de las ventanas no coinciden')


if __name__ == '__main__':
    main()

"""Check matched Linux runs and optionally enforce Ritmiq's performance targets."""
import argparse
import json
import math
from pathlib import Path
import statistics


def check(condition, message):
    if not condition:
        raise ValueError(message)


def validate_run(data):
    starts = data['login_ms']
    check(len(starts) >= 3 and all(math.isfinite(x) and x > 0 for x in starts),
          'Se requieren al menos tres arranques')
    check(statistics.median(starts) == data['median_ms'], 'Mediana incorrecta')


def validate_sample(data):
    check(data['seconds'] >= 20, 'La muestra debe durar al menos 20 s')
    check(data['processes'] >= 1 and data['inaccessible'] == 0, 'Árbol de procesos incompleto')
    check(data['pss_mib'] and 0 < data['pss_mib'] <= data['rss_sum_mib'] + 1,
          'Memoria proporcional inválida')
    check(0 <= data['cpu_percent_one_core'] < math.inf, 'Porcentaje de CPU inválido')


def summarize(results):
    launch = results.get('launch_repeat', results['launch'])
    previous, current = results['alpha7'], results['alpha8']
    for client in ('native', 'electron'):
        validate_run(launch[client])
        validate_sample(launch[client]['idle'])
        for pair in (previous, current):
            run = pair[client]
            validate_run(run)
            check(run['size'] == [1280, 720], 'Tamaño de ventana inesperado')
            for case in ('playlist', 'flac'):
                validate_sample(run[case])
            check(abs(run['flac']['advanced_s']-run['flac']['seconds']) <= 1.5,
                  'La reproducción no avanzó durante toda la prueba')
    a, b = current['electron'], current['native']
    for case in ('playlist', 'flac'):
        check(abs(a[case]['seconds']-b[case]['seconds']) < 0.1, 'Intervalos incompatibles')
    def saved(before, after):
        check(before > 0, 'Referencia nula')
        return round(100*(1-after/before), 1)
    savings = {
        'login_ms': saved(launch['electron']['median_ms'], launch['native']['median_ms']),
        'playlist_pss': saved(a['playlist']['pss_mib'], b['playlist']['pss_mib']),
        'flac_pss': saved(a['flac']['pss_mib'], b['flac']['pss_mib']),
        'flac_cpu': saved(a['flac']['cpu_percent_one_core'], b['flac']['cpu_percent_one_core']),
        'native_queue_ms_vs_alpha7': saved(previous['native']['large']['queue']['paint_ms'],
                                           b['large']['queue']['paint_ms']),
    }
    goals = {
        'arranque': launch['native']['median_ms'] < 1500,
        'CPU en reposo': b['playlist']['cpu_percent_one_core'] < 1,
        'CPU con FLAC': b['flac']['cpu_percent_one_core'] < 5,
        'memoria en reposo': b['playlist']['pss_mib'] <= 120,
        'memoria con FLAC': b['flac']['pss_mib'] <= 160,
    }
    return savings, [name for name, ok in goals.items() if not ok]


def collect(folder):
    def load(stem):
        return json.loads((folder / f'{stem}.json').read_text())

    data = {
        'description': 'Ritmiq Linux 1.13.0 vs 2.0.0-alpha.7 and 2.0.0-alpha.8',
        'display': 'Wayland · Cage 0.3.1 · wlroots 0.20.3 · Pixman · Cairo · Chromium software',
        'launch_protocol': 'Full applications, private network, fresh profiles, visible form, three runs',
        'playback_protocol': '48-track synthetic playlist, 48 kHz mono FLAC, null sink, real renderer and test main',
        'large_tracks': 1065,
    }
    for system in ('arch', 'fedora'):
        data[system] = {
            'launch': load(f'launch-{system}'),
            'alpha7': load(f'{system}-before'),
            'alpha8': load(f'{system}-final'),
        }
        for suffix in ('alpha7', 'repeat'):
            name = f'launch-{system}-{suffix}'
            if (folder / f'{name}.json').is_file():
                data[system][f'launch_{suffix}'] = load(name)
    if (folder / 'audio8full/resources.json').is_file():
        data['arch']['local_audio'] = load('audio8full/resources')
    return data


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('input', type=Path)
    parser.add_argument('--enforce', action='store_true')
    parser.add_argument('--collect', type=Path, help='Combinar la carpeta de ensayos en un JSON nuevo')
    args = parser.parse_args()
    data = collect(args.collect) if args.collect else json.loads(args.input.read_text())
    missed = False
    for platform in ('arch', 'fedora'):
        savings, errors = summarize(data[platform])
        print(platform, 'reducción porcentual:', savings)
        if errors:
            print('Objetivos pendientes:', ', '.join(errors))
            missed = True
    if args.collect:
        with args.input.open('x') as out:
            json.dump(data, out, indent=2, ensure_ascii=False)
            out.write('\n')
    raise SystemExit(int(args.enforce and missed))

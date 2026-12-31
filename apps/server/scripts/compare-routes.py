"""Low-volume LAN + tunnel probe. Persist aggregate timings only, never IDs."""
import argparse
import concurrent.futures
import json
import math
import pathlib
import subprocess
import time
import requests

parser = argparse.ArgumentParser()
parser.add_argument("release", help="Versión esperada en /health, por ejemplo beta36")
parser.add_argument("--rounds",type=int,choices=range(2,11),default=5)
parser.add_argument("--output",type=pathlib.Path)
parser.add_argument("--health-only",action="store_true")
parser.add_argument("--compare",type=pathlib.Path,help="Última línea de referencia con pruebas autenticadas")
args = parser.parse_args()
if not args.release.startswith("beta") or not args.release[4:].isascii() or not args.release[4:].isdigit():
    parser.error("Se requiere beta seguida por un número")

def health(base):
    with requests.Session() as session:
        sample = []
        for _ in range(args.rounds+1):
            start = time.perf_counter()
            response = session.get(base+'/health',timeout=8,allow_redirects=False)
            assert response.status_code == 200 and response.json()['service']=='ritmiq'
            sample.append(round((time.perf_counter()-start)*1000,2))
        ordered = sorted(sample[1:])
        return dict(first=sample[0],p50=ordered[math.ceil(args.rounds*.5)-1],
                    p95=ordered[math.ceil(args.rounds*.95)-1],server=response.json().get("release","beta24"))

def backend():
    if args.health_only:
        return dict(release=args.release,rounds=args.rounds)
    ssh = ['ssh','-oBatchMode=yes','-oStrictHostKeyChecking=yes','-oUpdateHostKeys=no',
           '-oForwardAgent=no','-oConnectTimeout=6','cortex']
    cmd = ['docker','exec','-i','-e',f'PROBE_RELEASE={args.release}','-e',f'PROBE_ROUNDS={args.rounds}',
           '-e','PROBE_CLIENT=yes','ritmiq-server','node','--input-type=module','-']
    src = pathlib.Path(__file__).with_name('measure-routes.mjs').read_bytes()
    run = subprocess.run(ssh+cmd,input=src,capture_output=True,timeout=160)
    if run.returncode:
        raise RuntimeError(json.loads(run.stdout).get('error') if run.stdout else 'Cortex no disponible')
    stats=json.loads(run.stdout)
    # A track-specific five-minute permission, only in process memory, for an
    # existing server file. Never transmit the service account session to LAN.
    grant=stats.pop("clientGrant",None)
    if not grant or not grant.startswith("/stream/yt%3A"):
        raise RuntimeError("Cortex no devolvió un permiso de prueba")
    def audio(base):
        first,complete=[],[]
        try:
            with requests.Session() as session:
                session.trust_env=False
                for _ in range(args.rounds):
                    start=time.perf_counter()
                    with session.get(base+grant,headers={'Range':'bytes=0-65535'},timeout=12,
                                     stream=True,allow_redirects=False) as response:
                        if response.status_code!=206: raise ValueError()
                        size=0
                        for block in response.iter_content(4096):
                            if not size:first.append((time.perf_counter()-start)*1000)
                            size+=len(block)
                        if size!=65536:raise ValueError()
                        complete.append((time.perf_counter()-start)*1000)
        except Exception:
            raise RuntimeError("No se pudo leer el rango de prueba") from None
        def summarize(v):
            return {k:round(t,2) for k,t in [('first',v[0]),('p50',sorted(v)[math.ceil(.50*len(v))-1]),
                                             ('p95',sorted(v)[math.ceil(.95*len(v))-1])]}
        return {'first4KiB':summarize(first),'range':summarize(complete)}
    with concurrent.futures.ThreadPoolExecutor(2) as readers:
        stats['clientAudio']=dict(zip(['lan','tunnel'],readers.map(audio,['http://192.168.50.10:3939','https://ritmiq.org'])))
    return stats

with concurrent.futures.ThreadPoolExecutor(3) as pool:
    probe=pool.submit(backend)
    routes=list(pool.map(health, ['http://192.168.50.10:3939','https://ritmiq.org']))
    result=probe.result()
result["clientHealth"]=dict(zip(["lan","tunnel"],routes))
if args.compare:
    previous=next(json.loads(line) for line in reversed(args.compare.read_text().splitlines()) if '"routes"' in line)
    alerts=[]
    for group in ('clientHealth','clientAudio','routes'):
        for path,values in result.get(group,{}).items():
            if group=='clientHealth':values={'health':values}
            old=previous.get(group,{}).get(path,{})
            if group=='clientHealth':old={'health':old}
            for operation,measurement in values.items():
                baseline=old.get(operation,{}).get('p50')
                if baseline and measurement['p50']>max(1.25*baseline,baseline+(50 if path=='tunnel' else 5)):
                    alerts.append(f'{group}.{path}.{operation}')
    result['regressions']=alerts
print(json.dumps(result,ensure_ascii=False))
if args.output:
    with args.output.open('a', encoding='utf8') as out:
        out.write(json.dumps(result)+'\n')
if result.get('regressions'):
    raise SystemExit(2)

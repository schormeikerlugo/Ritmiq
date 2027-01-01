"""Build/test the Cortex overlay on the approved host. Activation is explicit."""
import argparse
import hashlib
import io
import pathlib
import re
import subprocess
import tarfile

root=pathlib.Path(__file__).resolve().parents[3]
parser=argparse.ArgumentParser()
parser.add_argument('version', help='Versión esperada en /health, por ejemplo beta36')
parser.add_argument('--activate',action='store_true')
args=parser.parse_args()
if not re.fullmatch('beta[0-9]+',args.version):
    parser.error('Versión no válida')
ssh=['ssh','-oBatchMode=yes','-oStrictHostKeyChecking=yes','-oUpdateHostKeys=no',
     '-oForwardAgent=no','-oConnectTimeout=6','cortex']
def remote(cmd, data=None, timeout=160):
    p=subprocess.run(ssh+[cmd],input=data,capture_output=True,timeout=timeout)
    if p.returncode:
        lines=(p.stdout+p.stderr).decode(errors='replace').splitlines()
        print('\n'.join(l[:240] for l in lines if l.startswith(('not ok','ERROR','FAILED','ROLLBACK','STOP:','  error:')))[:1200])
        raise SystemExit('Falló la operación aislada de Cortex')
    return p.stdout.decode().strip()

base='ritmiq-server:beta24-22b47ea783'
assert remote('docker image inspect --format "{{.Id}}" '+base).startswith('sha256:7b37e74878a064')
payload=io.BytesIO()
digest=hashlib.sha256()
with tarfile.open(fileobj=payload,mode='w:gz') as archive:
    for path in ['packages/server-core/src','packages/server-core/package.json','apps/server/src',
                 'packages/ui/src/lib/playback-metrics.js','packages/ui/package.json','packages/api/src/supabase.js']:
        tree=root/path
        for file in sorted(tree.glob('*.js') if tree.is_dir() else [tree]):
            assert not file.is_symlink()
            digest.update(str(file.relative_to(root)).encode())
            digest.update(file.read_bytes())
            archive.add(file,arcname=str(file.relative_to(root)))
    content=f'FROM {base}\nCOPY packages/ /app/packages/\nCOPY apps/server/src/ /app/apps/server/src/\n'.encode()
    info=tarfile.TarInfo('Dockerfile')
    info.size=len(content)
    archive.addfile(info,io.BytesIO(content))
tag=f'ritmiq-server:{args.version}-{digest.hexdigest()[:10]}'
print(tag,flush=True)
if not args.activate:
    remote(f'docker build --network=none --pull=false -q -t {tag} -',payload.getvalue())
    output=remote(f'''docker run --rm --cpus=2 --memory=768m --network none --entrypoint sh -w /app {tag} -ec 'node --test apps/server/src/cortex.integration.test.js packages/server-core/src/*.test.js' ''')
    assert '# fail 0' in output
    print('\n'.join(l for l in output.splitlines() if re.search('ALBUM_96|LOAD_JSON|primer byte|FTS |# (pass|fail|duration_ms)',l)))
    raise SystemExit()

manifest=(root/'apps/server/deploy/cortex-compose.yml').read_text()
assert f'image: {tag}\n' in manifest
script=r'''
import os,subprocess,shutil,json,pathlib,urllib.request
os.umask(0o077)
home=pathlib.Path.home()
live=home/'ritmiq/apps/server'
cfg=live/'docker-compose.yml'
backup=home/'ritmiq-deploy'/tag.split(':')[1]
backup.mkdir(mode=0o700,parents=True,exist_ok=True)
def run(*cmd):
    return subprocess.check_output(cmd,stderr=subprocess.PIPE,text=True,timeout=100).strip()
def compose(*cmd):
    return run('docker','compose','-p','server','-f',str(cfg),*cmd)
def current():
    return run('docker','inspect','--format','{{.Config.Image}} {{.State.Health.Status}}','ritmiq-server')
previous=current()
assert previous.endswith(' healthy') and previous.split()[0].startswith('ritmiq-server:beta')
assert previous.split()[0]!=tag and previous.split()[0] in cfg.read_text()
assert run('docker','image','inspect','--format','{{.Id}}',tag).startswith('sha256:')
assert cfg.read_text().replace(previous.split()[0],tag)==manifest
shutil.copy2(cfg,backup/'before.yml')
check="""const DB=require('better-sqlite3');const db=new DB('/source/ritmiq.sqlite',{fileMustExist:true,readonly:true});
const {catalogue}=await import('/app/packages/server-core/src/catalogue.js');
await db.backup('/backup/backup.sqlite');db.close();
require('fs').copyFileSync('/backup/backup.sqlite','/tmp/smoke.sqlite');
const copy=new DB('/tmp/smoke.sqlite');catalogue(copy);
if(copy.pragma('integrity_check',{simple:true})!=='ok')throw Error();
console.log(JSON.stringify(['devices','shared_audio','listening_history'].map(t=>copy.prepare('select count(*) n from '+t).get().n)));copy.close();"""
counts=json.loads(run('docker','run','--rm','--network','none','-v','server_ritmiq-data:/source:ro','-v',str(backup)+':/backup',
    '--entrypoint','node',tag,'-e','(async()=>{'+check+'})()'))
if run('ss','-tnH','state','established','sport','=',':3939'):
    print('STOP: conexiones activas; se conserva el contenedor.');raise SystemExit(2)
candidate=backup/'new.yml'
candidate.write_text(manifest)
shutil.copy2(candidate,live/'compose.next')
os.replace(live/'compose.next',cfg)
def start():
    compose('up','-d','--no-build','--pull','never','--wait','--wait-timeout','75')
try:
    start()
    with urllib.request.urlopen('http://127.0.0.1:3939/health',timeout=6) as r:
        assert json.load(r)['release']==version
    assert current()==tag+' healthy'
    after=json.loads(run('docker','exec','ritmiq-server','node','-e',"""const db=require('better-sqlite3')('/data/ritmiq.sqlite',{readonly:true});
    console.log(JSON.stringify(['devices','shared_audio','listening_history'].map(t=>db.prepare('select count(*) n from '+t).get().n)))"""))
    assert all(a>=b for a,b in zip(after,counts))
    print('OK',current(),'devices/audio/history',after)
except BaseException:
    shutil.copy2(backup/'before.yml',cfg)
    start()
    print('ROLLBACK:',current())
    raise
'''
print(remote("python3 -B -",(f'tag={tag!r}\nversion={args.version!r}\nmanifest={manifest!r}\n'+script).encode(),timeout=210))

# Measurements are mandatory after a successful rollout. A public network
# regression requires inspection, not an unattended rollback of healthy data.
history=pathlib.Path.home()/'.local/state/ritmiq-release'
history.mkdir(parents=True,mode=0o700,exist_ok=True)
previous=history/'routes.jsonl'
baseline=previous if previous.exists() and previous.stat().st_size else root/'apps/server/benchmarks/beta36.jsonl'
subprocess.run(['python3','-B',str(root/'apps/server/scripts/compare-routes.py'),args.version,
                '--output',str(previous),'--compare',str(baseline)],check=True)

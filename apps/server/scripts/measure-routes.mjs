// Feed to `docker exec -i ritmiq-server node --input-type=module -` via SSH.
// The service session stays inside Cortex. compare-routes.py receives one
// short-lived preview grant over SSH; never invoke this script interactively.
import { getOwnerAccessToken } from './src/endpoint-registry.js';
import DB from 'better-sqlite3';
import { existsSync } from 'node:fs';

const print = console.log;
console.log = console.warn = console.error = () => {};
const rounds = Number(process.env.PROBE_ROUNDS ?? 5);
const result = {
  release: process.env.PROBE_RELEASE,
  rounds,
  measured: new Date().toISOString(),
  routes: {},
};
let step = 'startup';
try {
  if (!Number.isInteger(rounds) || rounds < 2 || rounds > 10) throw Error();
  const db = new DB('/data/ritmiq.sqlite', { readonly: true, fileMustExist: true });
  const items = db.prepare(`SELECT yt_id,file_path FROM shared_audio
    WHERE size>524288 AND file_path LIKE '/data/shared-audio/%.m4a' ORDER BY yt_id LIMIT 20`)
    .all().filter((row) => /^[\w-]{11}$/.test(row.yt_id) && existsSync(row.file_path))
    .slice(0,3).map(({yt_id:video})=>({video,track:`yt:${video}`}));
  db.close();
  if (items.length!==3) throw Error();
  const token = await getOwnerAccessToken();
  if (!token) throw Error();
  const {video,track}=items[0];
  for (const [name, base] of [['loopback', 'http://127.0.0.1:3939'], ['tunnel', 'https://ritmiq.org']]) {
    const samples = {};
    function add(label, time) {
      (samples[label] ??= []).push(Math.round(time * 100) / 100);
    }
    async function request(label, path, body) {
      step = name + ':' + label;
      const start = performance.now();
      const media = label === 'range';
      const response = await fetch(base + path, {
        method: body ? 'POST' : 'GET',
        redirect: 'error',
        signal: AbortSignal.timeout(14000),
        headers: body
          ? {
            Authorization: `Bearer ${token}`,
            'Content-Type': 'application/json',
            'Accept-Encoding': 'gzip',
          }
          : media
          ? { Range: 'bytes=0-65535' }
          : {},
        body: body ? JSON.stringify(body) : undefined,
      });
      if (response.status !== (media ? 206 : 200)) throw Error();
      if (media) {
        let length = 0;
        for await (const chunk of response.body) {
          if (!length) add('firstByte', performance.now() - start);
          length += chunk.length;
        }
        if (length !== 65536) throw Error();
      }
      const payload = media ? null : await response.text();
      const data = media ? null : JSON.parse(payload);
      add(label, performance.now() - start);
      if (label === 'music') add('jsonBytes', Buffer.byteLength(payload));
      if (label === 'music' && response.headers.has('content-length')) {
        add('bodyBytes', Number(response.headers.get('content-length')));
      }
      return data;
    }
    const health = await request('firstHealth', '/health');
    if (health.release && health.release !== result.release) throw Error();
    for (let i = 0; i < rounds; i++) {
      await request('health', '/health');
      const page = await request('music', '/v2/music', { query: 'Cigarettes After Sex' });
      if (!page.music?.length) throw Error();
      if (health.features?.includes('music-index')) {
        const quick = await request('suggest', '/v2/music', {
          query: 'cigarettes after sex',
          quick: true,
        });
        if (!quick.music?.length) throw Error();
      }
      const supportsBatch=health.features?.includes('batch');
      const grouped=async()=>{
        const batch=await request('batch3','/v2/tickets',{items});
        if(!items.every(({video},index)=>batch.tickets?.[index]?.yt===video))throw Error();
      };
      if(supportsBatch && i%2===0)await grouped();
      const start=performance.now();
      const t = await request('ticket', '/v2/ticket', { video, track });
      if (t.yt !== video || !t.sig) throw Error();
      if(supportsBatch){
        for(const item of items.slice(1)){
          if((await request('additionalTicket','/v2/ticket',item)).yt!==item.video)throw Error();
        }
        add('sequential3',performance.now()-start);
        if(i%2!==0)await grouped();
      }
      await request('range', `/stream/${encodeURIComponent(track)}?${new URLSearchParams(t)}`);
    }
    result.routes[name] = Object.fromEntries(
      Object.entries(samples).map(([k, v]) => {
        const sorted = v.slice().sort((a, b) => a - b);
        return [k, {
          first: v[0],
          p50: sorted[Math.ceil(v.length * .5) - 1],
          p95: sorted[Math.ceil(v.length * .95) - 1],
        }];
      }),
    );
  }
  if(process.env.PROBE_CLIENT==='yes'){
    const grant=await fetch('http://127.0.0.1:3939/v2/ticket',{
      method:'POST',redirect:'error',headers:{Authorization:`Bearer ${token}`,'Content-Type':'application/json'},
      body:JSON.stringify({video,track}),signal:AbortSignal.timeout(5000)
    });
    if (!grant.ok) throw Error();
    result.clientGrant=`/stream/${encodeURIComponent(track)}?${new URLSearchParams(await grant.json())}`;
  }
  print(JSON.stringify(result));
  process.exit(0);
} catch {
  print(JSON.stringify({ error: step }));
  process.exit(1);
}

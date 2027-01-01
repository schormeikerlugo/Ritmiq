// Isolated server contract. No production config, browser, service or stored account.
import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createHmac, randomBytes, randomUUID } from 'node:crypto';
import { mkdtemp, rm, writeFile } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { initDb, setHost, startLanServer } from '@ritmiq/server-core';

test('Cortex: authorization, ranged playback, private data, restart and cache recovery', async (t) => {
  const dir = await mkdtemp(join(tmpdir(), 'ritmiq-integration-'));
  const owner = randomUUID(), other = randomUUID(), video = 'testABC1234', track = randomUUID();
  const secret = randomBytes(32).toString('hex');
  // Synthetic provider: never resolve or download public media in this test.
  const provider = join(dir,'fixture-provider');
  await writeFile(provider, `#!/bin/sh
set -eu
while [ "$1" != "-o" ]; do shift; done
sleep 0.06
dd if=/dev/zero of="\${2%.*}.m4a" bs=65536 count=1 2>/dev/null
`, {mode:0o700});
  Object.assign(process.env, {
    RITMIQ_YTDLP_PATH: provider,
    RITMIQ_YTDLP_COOKIES_BROWSER: 'none',
    RITMIQ_ACCEPT_UNSIGNED_STREAMS: 'true',
    RITMIQ_ADMIN_USER_IDS: `${owner},${other}`,
    RITMIQ_STREAM_SIGNING_SECRET: secret,
    RITMIQ_COOKIES_KEY: randomBytes(32).toString('hex'),
    RITMIQ_PUBLISH_URL_CACHE: 'false',
  });
  const token = (sub) => {
    const encode = (v) => Buffer.from(JSON.stringify(v)).toString('base64url');
    const input = encode({ alg: 'HS256', typ: 'JWT' }) + '.' +
      encode({
        sub,
        role: 'authenticated',
        aud: 'authenticated',
        exp: Math.floor(Date.now() / 1000) + 600,
      });
    return input + '.' + createHmac('sha256', secret).update(input).digest('base64url');
  };
  setHost({ dataDir: dir, safeStorage: null });
  const db = initDb();
  let server;
  const boot = async () => {
    server = await startLanServer({
      port: 0,
      db,
      catalogServer: true,
      accessToken: secret,
      supabaseJwtSecret: secret,
    });
    return `http://127.0.0.1:${server.port}`;
  };
  t.after(async () => {
    await server?.stop();
    db.close();
    await rm(dir, { recursive: true, force: true });
  });
  let base = await boot();
  const post = async (path, data, sub = owner) =>
    fetch(`${base}/v2/${path}`, {
      method: 'POST',
      headers: { authorization: `Bearer ${token(sub)}`, 'content-type': 'application/json' },
      body: JSON.stringify(data),
    });
  assert.equal((await post('ticket', { track, video }, randomUUID())).status, 403);
  assert.equal((await fetch(`${base}/stream/${track}?yt=${video}`)).status, 401);
  const file = join(dir, 'synthetic.wav'), audio = Buffer.alloc(1_048_576, 7);
  await writeFile(file, audio);
  db.prepare('INSERT INTO shared_audio(yt_id,file_path,mime,size,downloaded_at) VALUES(?,?,?,?,?)').run(
    video,
    file,
    'audio/wav',
    audio.length,
    new Date().toISOString(),
  );
  const ticket = await (await post('ticket', { track, video })).json();
  assert.equal((await post('cache',{ids:[video]},randomUUID())).status,403);
  assert.equal((await post('cache',{ids:Array(101).fill(video)})).status,400);
  assert.equal((await post('cache',{ids:['bad']})).status,400);
  assert.deepEqual(await (await post('cache',{ids:[video,video,'demo0000000']})).json(),{cached:[video]});
  assert.equal((await fetch(`${base}/download/${track}?yt=${video}`)).status,401);
  for (const headers of [{},{'cf-ray':'test'}]) {
    const download=await fetch(`${base}/download/${track}?${new URLSearchParams(ticket)}`,{headers});
    assert.equal(download.status,200);
    assert.equal((await download.arrayBuffer()).byteLength,audio.length);
  }
  const metrics = await (await fetch(`${base}/admin/api/metrics`,{headers:{authorization:`Bearer ${secret}`}})).json();
  assert.equal(metrics['download.lan.hit'].count,1);
  assert.equal(metrics['download.tunnel.hit'].count,1);
  assert.equal(metrics['download.lan.401'].count,1);
  const pair={track,video};
  const batch=await (await post('tickets',{items:[pair,pair,{track:randomUUID(),video}]})).json();
  assert.equal(batch.tickets.length,3);
  assert.deepEqual(batch.tickets[0],batch.tickets[1]);
  assert.notEqual(batch.tickets[0].sig,batch.tickets[2].sig);
  assert.equal((await post('tickets',{items:Array(6).fill(pair)})).status,400);
  const link = `${base}/stream/${track}?${new URLSearchParams(ticket)}`;
  assert.equal((await fetch(link.replace(track, randomUUID()))).status, 403);
  const r = await fetch(link, { headers: { range: 'bytes=0-4095' } });
  assert.equal(r.status, 206);
  assert.equal((await r.arrayBuffer()).byteLength, 4096);
  const album = Array.from({length:96},(_,i)=>({
    video: `demo${String(i).padStart(7,'0')}`, track:randomUUID(),
  }));
  const urls = [];
  for(let offset=0;offset<album.length;offset+=5){
    const items=album.slice(offset,offset+5);
    const {tickets}=await (await post('tickets',{items})).json();
    items.forEach((item,i)=>urls.push(`${base}/download/${item.track}?${new URLSearchParams(tickets[i])}`));
  }
  const read=async url=>{
    const res=await fetch(url);
    assert.equal(res.status,200);
    assert.equal((await res.arrayBuffer()).byteLength,65536);
  };
  const start=performance.now();
  for(let i=0;i<urls.length;i+=6){
    await Promise.all([...urls.slice(i,i+6),urls[i]].map(read));
  }
  const summary=await (await fetch(`${base}/admin/api/metrics`,{headers:{authorization:`Bearer ${secret}`}})).json();
  assert.equal(summary['download.duration'].count,96);
  assert.equal(summary.current.workers.download.busy,0);
  assert.equal(summary.current.workers.download.peak,3);
  assert.ok(summary['download.wait'].count>0 && summary['download.joined'].count>0);
  assert.equal((await (await post('cache',{ids:album.map(t=>t.video)})).json()).cached.length,96);
  console.log(`ALBUM_96 simulated ms ${Math.round(performance.now()-start)}; wait p95 ${summary['download.wait'].p95Ms}; busy 0`);
  const rows = [{
    id: randomUUID(),
    user_id: owner,
    yt_id: video,
    title: 'Fixture',
    artist: 'Demo',
    played_at: new Date().toISOString(),
    duration_played_seconds: 60,
  }];
  assert.equal((await post('plays', { rows })).status, 200);
  assert.equal((await post('plays', { rows }, other)).status, 400);
  assert.equal((await (await post('history', {}, other)).json()).length, 0);
  const session = '.youtube.com\tTRUE\t/\tTRUE\t0\tTEST\tfake-value';
  assert.equal((await post('account', { action: 'link', session })).status, 200);
  assert.equal((await (await post('account', { action: 'status' }, other)).json()).linked, false);
  await server.stop();
  base = await boot();
  assert.equal((await (await post('account', { action: 'status' })).json()).linked, true);
  assert.equal((await (await post('stats', {})).json()).seconds, 60);
  assert.equal((await (await post('account', { action: 'unlink' })).json()).linked, false);
  assert.equal((await fetch(`${base}/admin/api/metrics`)).status, 401);
});

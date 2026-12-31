import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdtemp, readFile, readdir, rm, writeFile } from 'node:fs/promises';
import { join } from 'node:path';
import { tmpdir } from 'node:os';
import { createCortex } from './cortex.js';

const trackId = '12345678-0000-4000-8000-0123456789ab';
const receipt = '12345678-0000-4000-8000-0123456789cd';
const audio = Buffer.from('0000ftypisom0000test');
const health = () => Response.json({ service: 'ritmiq', ok: true });
const file = (data = audio) => new Response(data, { headers: {
  'Content-Length': String(audio.length), 'Content-Type': 'audio/mp4', 'X-Ritmiq-Delivery': receipt,
} });
test('Cortex v2: JWT stays on HTTPS, LAN receives only a temporary grant',async t=>{
  const calls=[];
  const {download,args}=await setup(t,async(url,opts)=>{
    calls.push({url,opts});
    if(url.endsWith('/health'))return health();
    if(url.endsWith('/v2/ticket'))return Response.json({yt:'Example1234',exp:Math.floor(Date.now()/1000)+300,sig:'a'.repeat(43)});
    return file();
  });
  assert.equal((await download({...args,session:'fixture-only'})).local,true);
  const grant=calls.find(c=>c.url.endsWith('/v2/ticket'));
  assert.equal(grant.url,'https://ritmiq.org/v2/ticket');
  assert.equal(grant.opts.headers.Authorization,'Bearer fixture-only');
  const local=calls.find(c=>c.url.includes('/download/'));
  assert.equal(new URL(local.url).searchParams.get('sig'),'a'.repeat(43));
  assert.equal(local.opts.headers.Authorization,undefined);
  assert.ok(!JSON.stringify(local).includes('fixture-only'));
});
async function setup(t, fetchImpl) {
  const folder = await mkdtemp(join(tmpdir(), 'ritmiq-desktop-'));
  t.after(() => rm(folder, { force: true, recursive: true }));
  const destination = join(folder, 'test.m4a');
  const args = { trackId, video: 'Example1234', token: 'test-device', destination };
  return { ...createCortex({ fetchImpl }), folder, args };
}
test('LAN: one probe, no tokens, complete file and receipt', async t => {
  const calls = [];
  const { download, args, folder } = await setup(t, async (url, opts) => {
    calls.push(url);
    assert.equal(opts.headers?.Authorization, undefined);
    assert.equal(opts.redirect, 'error');
    return url.endsWith('/health') ? health() : file();
  });
  const [a,b] = await Promise.all([download(args), download({ ...args, destination: join(folder,'b.m4a') })]);
  assert.deepEqual(a, { local: true, receipt });
  assert.deepEqual(a,b);
  assert.equal(calls.filter(x => x.endsWith('/health')).length, 1);
  assert.ok(calls[1].endsWith(`/download/${trackId}?yt=Example1234&confirm=1`));
  assert.deepEqual(await readFile(args.destination), audio);
});
test('truncated LAN response is discarded; only HTTPS gets the device token', async t => {
  const { download, args, folder } = await setup(t, async (url, opts) => {
    if (url.endsWith('/health')) return health();
    if (url.startsWith('http:')) return file(audio.subarray(0, 15));
    assert.equal(new URL(url).origin, 'https://ritmiq.org');
    assert.equal(opts.headers.Authorization, 'Bearer test-device');
    return file();
  });
  assert.deepEqual(await download(args), { local: false, receipt });
  assert.deepEqual(await readFile(args.destination),audio);
  assert.deepEqual(await readdir(folder),['test.m4a']);
});
test('offline or invalid responses preserve existing files; PC mode skips Cortex', async t => {
  let hits = 0;
  const { download, folder, args } = await setup(t, async url => {
    hits++;
    if (url.endsWith('/health')) throw new Error('offline');
    return file(Buffer.alloc(audio.length));
  });
  await writeFile(args.destination,'original');
  assert.equal(await download({ ...args, mode: 'prefer-desktop' }), null);
  assert.equal(await download({ ...args, trackId: '../../wrong' }), null);
  assert.equal(hits,0);
  assert.equal(await download(args),null);
  assert.equal(await readFile(args.destination,'utf8'),'original');
  assert.deepEqual(await readdir(folder),['test.m4a']);
});

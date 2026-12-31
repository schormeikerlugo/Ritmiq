// Browser verification with generated silence. No account or real media.
import { chromium } from '@playwright/test';
import { build } from 'vite';
import { execFileSync } from 'node:child_process';
import assert from 'node:assert/strict';
import { fileURLToPath } from 'node:url';
const entry = fileURLToPath(new URL('../../../packages/ui/src/lib/replay.js', import.meta.url));
const out = await build({
  configFile: false,
  logLevel: 'error',
  build: { write: false, lib: { entry, name: 'Replay', formats: ['iife'] } },
});
const code = (Array.isArray(out) ? out[0] : out).output.find((f) => f.type === 'chunk').code;
const body = execFileSync('ffmpeg', [
  '-v',
  'error',
  '-f',
  'lavfi',
  '-i',
  'anullsrc',
  '-t',
  '1.2',
  '-c:a',
  'aac',
  '-movflags',
  '+empty_moov+frag_keyframe+default_base_moof',
  '-f',
  'mp4',
  'pipe:1',
]);
const browser = await chromium.launch();
try {
  const page = await browser.newPage();
  let requests = 0;
  await page.route('**/*', (route) => {
    if (route.request().url() === 'http://localhost/') {
      return route.fulfill({ contentType: 'text/html', body: '<audio muted></audio>' });
    }
    if (!route.request().url().startsWith('https://ritmiq.org/stream/')) return route.abort();
    requests++;
    return route.fulfill({
      status: 200,
      body,
      headers: {
        'Content-Type': 'audio/mp4',
        'Content-Length': String(body.length),
        'Access-Control-Allow-Origin': '*',
      },
    });
  });
  await page.goto('http://localhost/');
  await page.addScriptTag({ content: code });
  const stats = await page.evaluate(async () => {
    const owner = crypto.randomUUID(), track = { id: crypto.randomUUID(), ytId: 'testABC1234' };
    const source = `https://ritmiq.org/stream/${track.id}?yt=${track.ytId}&sig=fixture&replay=aac`;
    const player = document.querySelector('audio');
    const start = performance.now();
    const stream = Replay.streamReplay(owner, track, source);
    player.src = stream.url;
    await player.play();
    const first = performance.now() - start;
    await new Promise((resolve) => player.onended = resolve);
    stream.stop();
    const again = performance.now();
    const url = await Replay.replayURL(owner, track);
    if (!url) throw Error('Missing local audio');
    player.src = url;
    await player.play();
    const second = performance.now() - again;
    const other = await Replay.replayURL(crypto.randomUUID(), track);
    const size = await Replay.replaySize(owner);
    await Replay.replaySize(owner, true);
    return { first, second, other, size, cleared: await Replay.replayURL(owner, track) };
  });
  assert.equal(requests, 1);
  assert.equal(stats.size, body.length);
  assert.equal(stats.other, null);
  assert.equal(stats.cleared, null);
  console.log('Reproducción HTTP y local (ms), solicitudes', stats.first, stats.second, requests);
} finally {
  await browser.close();
}

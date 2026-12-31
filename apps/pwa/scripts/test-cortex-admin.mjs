import { chromium } from '@playwright/test';
import { ADMIN_PAGE_HTML } from '../../../packages/server-core/src/admin-page.js';
import assert from 'node:assert/strict';

const browser = await chromium.launch();
try {
  for (const width of [360, 1280]) {
    const page = await browser.newPage({ viewport: { width, height: 900 } });
    const errors = [];
    page.on('pageerror', (e) => errors.push(e.name));
    const pool = { active: 2, limit: 8, peak: 4, busy: 1 };
    await page.route('**/*', (route) => {
      const path = new URL(route.request().url()).pathname;
      if (path === '/admin') return route.fulfill({ contentType: 'text/html', body: ADMIN_PAGE_HTML });
      if (path === '/admin/api/overview') {
        return route.fulfill({ json: { waiting: [], people: [], pins: [], invites: [] } });
      }
      if (path === '/admin/api/metrics') {
        return route.fulfill({
          json: {
            current: {
              active: { stream: 2 },
              accounts60s: 4,
              mbps10s: 3.26,
              cpu: 1.9,
              rssMiB: 122,
              waiting: 0,
              traffic: { limited: true, backgroundMbps: 4 },
              workers: { search: pool, quick: pool, browse: pool, registration: pool, download: pool },
            },
            cloud: {
              requests: 3,
              month: '2026-12',
              bytes: 4000000000,
              bytesLimit: 5000000000,
              edge: 55,
              edgeLimit: 500000,
              alert: 75,
            },
            music: { count: 11, p50Ms: 1.2, p95Ms: 17, errors: 0 },
            'metadata.ram': { count: 9 },
            'metadata.miss': { count: 1 },
          },
        });
      }
      return route.abort();
    });
    await page.goto('http://localhost/admin');
    await page.fill('#token', 'fixture');
    await page.click('#login-btn');
    await page.waitForSelector('#meters strong', { timeout: 5000 });
    await page.click('#monitor summary');
    assert.match(await page.textContent('#allowance'), /75/);
    assert.match(await page.textContent('#meters'), /90 %/);
    assert.equal(await page.evaluate(() => document.documentElement.scrollWidth > innerWidth), false);
    assert.deepEqual(errors, []);
    await page.click('#logout');
    assert.equal(await page.locator('#monitor').isVisible(), false);
    await page.close();
    console.log(`Cortex /admin ${width}: OK`);
  }
} finally {
  await browser.close();
}

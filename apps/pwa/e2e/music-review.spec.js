import { test, expect } from '@playwright/test';

test.use({ serviceWorkers: 'block', viewport: { width: 390, height: 844 } });

test('la revisión espera confirmación y mantiene separadas las dudas', async ({ page }) => {
  const me = '20000000-0000-4000-8000-000000000001';
  const changes = ['safe', 'safe', 'review'].map((kind, i) => ({
    id: `row${i}`, title: `Grupo - Canción ${i}`, artist: 'Grupo', proposed: `Canción ${i}`,
    performer: 'Grupo', updated_at: '2026-12-30T00:00:00Z', kind,
  }));
  const submissions = [];
  await page.addInitScript(() => localStorage.setItem('ritmiq.onboarding-completed.v2', '1'));
  await page.route('**/*', route => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.port === '4173') return route.continue();
    let json = [];
    if (url.pathname === '/auth/v1/user') json = { id: me, email: 'test@example.com', email_confirmed_at: '2026-01-01T00:00:00Z' };
    if (url.pathname === '/rest/v1/profiles') json = { user_id: me, username: 'test' };
    if (url.pathname === '/rest/v1/rpc/music_review') {
      json = { changes: submissions.length ? changes.slice(2) : changes, total: 3, matched: 0, protected: 0, unknown: 0, inbox: [] };
    }
    if (url.pathname === '/rest/v1/rpc/music_apply') {
      submissions.push(request.postDataJSON().p_items);
      json = 2;
    }
    return route.fulfill({ json });
  });
  await page.goto('/#type=signup&access_token=fixture&refresh_token=fixture&token_type=bearer&expires_in=3600');
  await page.getByRole('button', { name: /Empezar a escuchar/ }).click();
  await page.getByRole('button', { name: 'Ajustes', exact: true }).first().click();
  await page.getByRole('button', { name: 'Revisar', exact: true }).click();
  const apply = page.getByRole('button', { name: 'Aplicar las 2 seguras' });
  await expect(apply).toBeVisible();
  page.once('dialog', d => d.dismiss());
  await apply.click();
  expect(submissions).toEqual([]);
  page.once('dialog', d => d.accept());
  await apply.click();
  await expect(page.getByText('Cambios guardados. Las descargas se conservan.')).toBeVisible();
  expect(submissions).toEqual([changes.slice(0, 2)]);
  await page.getByRole('button', { name: 'Por revisar · 1' }).click();
  await expect(page.getByText('Grupo - Canción 2 · Grupo')).toBeVisible();
});

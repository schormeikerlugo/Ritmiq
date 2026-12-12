import { test, expect } from '@playwright/test';

test.use({ serviceWorkers: 'block' });

const me = '20000000-0000-4000-8000-000000000001';
const friend = '20000000-0000-4000-8000-000000000002';
const profile = { user_id: friend, username: 'lua', display_name: 'Lua', show_activity: true };
const song = { user_id: friend, yt_id: 'sampleTrack', title: 'La marea', artist: 'Mar' };

async function openFriends(page, network = {}) {
  const tracks = [];
  const memberships = [];
  await page.addInitScript(() => localStorage.setItem('ritmiq.onboarding-completed.v2', '1'));
  await page.route('**/*', route => {
    const request = route.request();
    const url = new URL(request.url());
    if (url.port === '4173') return route.continue();
    let json = [];
    switch (url.pathname) {
      case '/auth/v1/user':
        json = { id: me, email: 'test@example.com', email_confirmed_at: '2026-01-01T00:00:00Z' };
        break;
      case '/rest/v1/mutual_friends':
        if (network.failed) return route.fulfill({ status: 400, json: { message: 'Error de prueba' } });
        json = [{ friend_id: friend }];
        break;
      case '/rest/v1/profiles':
        json = url.searchParams.get('user_id')?.startsWith('in.') ? [profile]
          : url.searchParams.get('user_id') === `eq.${friend}` ? profile : { user_id: me, username: 'test' };
        break;
      case '/rest/v1/presence':
        json = [{ ...song, expires_at: new Date(Date.now() + 60000).toISOString() }];
        break;
      case '/rest/v1/playlists':
        json = [{ id: 'favs', user_id: me, name: 'Favoritas', is_favorites: true },
          { id: 'mix', user_id: me, name: 'Mi mezcla' }];
        break;
      case '/rest/v1/tracks':
        if (request.method() === 'POST') {
          json = request.postDataJSON();
          tracks.push(json);
        } else json = url.searchParams.has('yt_id') ? tracks.slice(0, 1) : tracks;
        break;
      case '/rest/v1/playlist_tracks':
        if (request.method() === 'POST') memberships.push(request.postDataJSON());
        json = memberships;
        break;
    }
    return route.fulfill({ json });
  });
  await page.goto('/#type=signup&access_token=fixture&refresh_token=fixture&token_type=bearer&expires_in=3600');
  await page.getByRole('button', { name: /Empezar a escuchar/ }).click();
  await page.getByRole('button', { name: 'Amigos', exact: true }).first().click();
  return { tracks, memberships };
}

test('Amigos vuelve a la lista y conserva los perfiles si falla la actualización', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const network = { failed: true };
  await openFriends(page, network);
  await expect(page.getByText('No pudimos cargar tus amigos')).toBeVisible();
  network.failed = false;
  await page.getByRole('button', { name: 'Reintentar' }).click();
  const lua = page.getByText('@lua', { exact: true });
  await expect(lua).toBeInViewport();
  await page.getByRole('tab', { name: 'Actividad' }).click();
  const friends = page.getByRole('button', { name: 'Amigos', exact: true }).first();
  await friends.click();
  await expect(lua).toBeInViewport();
  await page.getByRole('button', { name: 'Inicio', exact: true }).first().click();
  await expect(lua).toHaveCount(0);
  network.failed = true;
  await friends.click();
  await expect(page.getByText(/No se pudo actualizar la lista/)).toBeVisible();
  await expect(lua).toBeInViewport();
});

test('móvil: guardar desde Amigos y marcar dos playlists usa una sola canción propia', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  const { tracks, memberships } = await openFriends(page);
  await page.getByRole('button', { name: 'Guardar La marea' }).click();
  const fav = page.getByRole('button', { name: 'Favoritas', exact: true });
  await fav.click();
  await expect(fav).toHaveAttribute('aria-pressed', 'true');
  await page.getByRole('button', { name: 'Mi mezcla', exact: true }).click();
  await expect.poll(() => memberships.length).toBe(2);
  expect(tracks).toHaveLength(1);
  expect(tracks[0]).toMatchObject({ user_id: me, yt_id: song.yt_id });
  expect(tracks[0].id).toMatch(/^[\da-f-]{36}$/i);
  expect(memberships.map(m => m.track_id)).toEqual([tracks[0].id, tracks[0].id]);
});

test('escritorio: escuchar desde el perfil y guardar desde el reproductor', async ({ page }) => {
  const { tracks } = await openFriends(page);
  await page.getByText('@lua', { exact: true }).click();
  await page.getByRole('button', { name: 'Escuchar La marea' }).click();
  await page.getByRole('button', { name: 'Guardar en biblioteca o playlist' }).click();
  await page.getByRole('button', { name: 'Solo añadir a biblioteca' }).click();
  await expect(page.getByRole('button', { name: 'Gestionar playlists de La marea' })).toBeVisible();
  expect(tracks).toHaveLength(1);
  expect(tracks[0]).toMatchObject({ user_id: me, yt_id: song.yt_id });
});

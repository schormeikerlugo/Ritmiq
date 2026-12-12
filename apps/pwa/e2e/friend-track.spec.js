import { test, expect } from '@playwright/test';

test.use({ serviceWorkers: 'block' });

test.describe('caché de imágenes de la PWA', () => {
  test.use({ serviceWorkers: 'allow' });
  test('recupera avatar y portada oficial sin red tras la primera visita', async ({ page, context }) => {
    const urls = [
      'https://fixture.supabase.co/storage/v1/object/public/avatars/test/avatar-1234-sm.webp',
      'https://is1-ssl.mzstatic.com/image/thumb/test/300x300bb.jpg',
    ];
    for (const url of urls) {
      await context.route(url, route => route.fulfill({
        contentType: 'image/svg+xml', headers: { 'Cache-Control': 'no-store' },
        body: '<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"/>',
      }));
    }
    await page.goto('/');
    await page.evaluate(() => navigator.serviceWorker.ready.then(() => true));
    await page.reload();
    const load = () => page.evaluate(list => Promise.all(list.map(async url => {
      const img = new Image();
      img.src = url;
      await img.decode();
      return img.naturalWidth;
    })), urls);
    expect(await load()).toEqual([96, 96]);
    await expect.poll(() => page.evaluate(async list => Promise.all(list.map(async url =>
      !!await caches.match(url))), urls)).toEqual([true, true]);
    await context.unrouteAll();
    await context.setOffline(true);
    await page.reload();
    expect(await load()).toEqual([96, 96]);
  });
});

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
      case '/rest/v1/rpc/friend_changes':
        (network.calls ??= []).push(request.postDataJSON().p_known);
        if (network.failed) return route.fulfill({ status: 400, json: { message: 'Error de prueba' } });
        json = { changed: [{ ...profile, version: '2026-12-12T01:00:00Z', avatar_url: network.avatar ?? null }], removed: [] };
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
  const count = network.calls.length;
  await friends.click();
  await expect(lua).toBeInViewport();
  expect(network.calls).toHaveLength(count);
  network.failed = true;
  await page.evaluate(() => window.dispatchEvent(new Event('online')));
  await expect(page.getByText(/No se pudo actualizar la lista/)).toBeVisible();
  expect(network.calls.at(-1)).toEqual({ [friend]: '2026-12-12T01:00:00Z' });
  await expect(lua).toBeInViewport();
});

test('la lista persiste al recargar sin red y usa la miniatura versionada', async ({ page }) => {
  const network = { avatar: 'https://example.com/avatar-1234.webp' };
  await openFriends(page, network);
  await expect(page.getByText('@lua', { exact: true })).toBeVisible();
  network.failed = true;
  await page.route('**/avatar-1234-sm.webp', route => route.fulfill({
    contentType: 'image/svg+xml', body: '<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"/>',
  }));
  await page.reload();
  await page.getByRole('button', { name: 'Amigos', exact: true }).first().click();
  await expect(page.getByText(/No se pudo actualizar la lista/)).toBeVisible();
  await expect(page.locator('img[src$="avatar-1234-sm.webp"]')).toBeInViewport();
  await expect(page.getByText('@lua', { exact: true })).toBeVisible();
});

test('Realtime actualiza y quita la foto de un amigo sin recargar la lista', async ({ page }) => {
  let publish;
  await page.routeWebSocket(/\/realtime\/v1\/websocket/, socket => {
    socket.onMessage(raw => {
      const packet = JSON.parse(raw);
      const [join, ref, topic, event, payload] = Array.isArray(packet) ? packet
        : [packet.join_ref, packet.ref, packet.topic, packet.event, packet.payload];
      if (event !== 'phx_join' || !topic.includes('rt-friend-profiles')) return;
      const [filter] = payload.config.postgres_changes;
      if (filter.table !== 'profiles' || filter.filter !== `user_id=in.(${friend})`) return;
      const send = (event, payload, id = null) => socket.send(JSON.stringify(Array.isArray(packet)
        ? [join, id, topic, event, payload] : { join_ref: join, ref: id, topic, event, payload }));
      send('phx_reply', { status: 'ok', response: { postgres_changes: [{ ...filter, id: 1 }] } }, ref);
      publish = row => send('postgres_changes', { ids: [1], data: {
        type: 'UPDATE', schema: 'public', table: 'profiles', columns: [], record: { ...profile, ...row },
      } });
    });
  });
  const network = {};
  await openFriends(page, network);
  await expect.poll(() => !!publish).toBe(true);
  await expect.poll(() => network.calls.length).toBe(2);
  await page.route('**/avatar-5678-sm.webp', route => route.fulfill({
    contentType: 'image/svg+xml', body: '<svg xmlns="http://www.w3.org/2000/svg" width="96" height="96"/>',
  }));
  publish({ updated_at: '2026-12-12T02:00:00Z', avatar_url: 'https://example.com/avatar-5678.webp' });
  const photo = page.locator('img[src$="avatar-5678-sm.webp"]');
  await expect(photo).toBeInViewport();
  publish({ updated_at: '2026-12-12T03:00:00Z', avatar_url: null });
  await expect(photo).toHaveCount(0);
  expect(network.calls).toHaveLength(2);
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

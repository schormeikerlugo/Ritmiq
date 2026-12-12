import { expect, test } from '@playwright/test';

test.use({ serviceWorkers: 'block', viewport: { width: 375, height: 780 } });

const fixture = {
  id: '6e1501ed-6d0a-4082-959a-28404358ee65',
  email: 'oyente@example.com',
  email_confirmed_at: '2026-01-01T12:00:00Z',
  user_metadata: { display_name: 'Lua Prueba' },
};
const callback = type => `/#type=${type}&access_token=fixture&refresh_token=fixture&token_type=bearer&expires_in=3600`;

test.beforeEach(async ({ page }) => {
  await page.route('**/*', route => {
    const url = new URL(route.request().url());
    if (url.port === '4173') return route.continue();
    if (url.pathname === '/auth/v1/user') return route.fulfill({ json: fixture });
    return route.fulfill({ json: [] });
  });
});

test('confirmación: limpia el enlace y entra al recorrido de bienvenida', async ({ page }) => {
  await page.goto(callback('signup'));
  await expect(page.getByRole('heading', { name: /cuenta está verificada/ })).toBeVisible();
  await expect(page.getByText(/Hola, Lua/)).toBeVisible();
  await expect(page).toHaveURL('http://localhost:4173/');
  await expect(page.getByText('Bienvenido a Ritmiq')).toBeVisible({ timeout: 12000 });
});

test('un enlace usado ofrece reenvío sin intentar iniciar sesión', async ({ page }) => {
  await page.goto('/#error=access_denied&error_code=otp_expired');
  await page.getByLabel('Correo electrónico').fill(fixture.email);
  const request = page.waitForRequest('**/auth/v1/resend*');
  await page.getByRole('button', { name: 'Reenviar confirmación' }).click();
  expect((await request).postDataJSON()).toMatchObject({ type: 'signup', email: fixture.email });
  await expect(page.getByText('Revisa tu correo')).toBeVisible();
  await expect(page.getByText('Este enlace ya no funciona')).not.toBeVisible();
  await expect(page.getByRole('button', { name: /Reenviar en/ })).toBeDisabled();
});

test('recuperación: exige un enlace validado, no basta el fragmento', async ({ page }) => {
  await page.goto('/#reset-password');
  await expect(page.getByRole('button', { name: 'Enviar enlace de recuperación' })).toBeVisible();
  await expect(page.locator('input[type=password]')).toHaveCount(0);
  await page.goto('/?source=mail' + callback('recovery').slice(1));
  await expect(page.getByRole('heading', { name: 'Nueva contraseña' })).toBeVisible();
  await expect(page).toHaveURL('http://localhost:4173/?source=mail');
  await page.locator('input[type=password]').first().fill('ClaveSimulada!94');
  await page.locator('input[type=password]').last().fill('ClaveSimulada!94');
  await page.getByRole('button', { name: 'Actualizar contraseña' }).click();
  await expect(page.getByText('Tu contraseña se actualizó correctamente.')).toBeVisible();
});

test('un enlace rechazado no usa la sesión anterior para restablecer la contraseña', async ({ page }) => {
  await page.goto(callback('signup'));
  await expect(page.getByText('¡Tu cuenta está verificada!')).toBeVisible();
  await page.goto('/?error=access_denied&error_code=otp_expired&type=recovery');
  await expect(page.getByText(/ya está verificada/)).toBeVisible();
  await expect(page.getByRole('button', { name: 'Enviar enlace de recuperación' })).toBeVisible();
  await expect(page.locator('input[type=password]')).toHaveCount(0);
  await expect(page).toHaveURL('http://localhost:4173/');
});

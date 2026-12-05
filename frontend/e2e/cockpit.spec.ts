import { expect, test } from '@playwright/test';

test('renders the globe and map, shares selection, and records a predicted sample', async ({
  page,
}, testInfo) => {
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(e.message));
  await page.goto('/?renderer=webgl');
  await expect(page.getByTestId('viewport')).toHaveAttribute('data-renderer', 'webgl2');
  await expect(page.locator('.catalog-item')).toHaveCount(5);
  await expect(page.locator('.viewport-message')).toHaveCount(0);
  await expect(page.locator('.detail-panel')).toContainText('ISS (ZARYA)');
  await expect(page.locator('.detail-coordinates')).toContainText('min');
  await page.screenshot({ path: testInfo.outputPath('desktop-3d.png'), fullPage: true });
  await page.getByRole('button', { name: '2D ground track' }).click();
  await expect(page.getByTestId('viewport')).toHaveAttribute('data-view', '2d');
  await page.locator('.catalog-item').filter({ hasText: 'HST' }).click();
  await expect(page.locator('.detail-panel')).toContainText('Hubble Space Telescope');
  await expect(page.locator('.selected-row')).toContainText('20580');
  await page.screenshot({ path: testInfo.outputPath('desktop-2d.png'), fullPage: true });
  await page.getByRole('button', { name: 'Pause view' }).click();
  await expect(page.getByRole('button', { name: 'Record predicted sample' })).toBeDisabled();
  await page.getByRole('button', { name: 'Resume view' }).click();
  await page.getByRole('button', { name: 'Record predicted sample' }).click();
  await expect(
    page.getByRole('status').filter({ hasText: 'Predicted sample added' }),
  ).toBeVisible();
  expect(errors).toEqual([]);
});

test('validates, adds, filters, selects and deletes a manual telemetry entry', async ({ page }) => {
  await page.goto('/?renderer=webgl');
  await page.getByRole('button', { name: 'Add entry' }).click();
  const dialog = page.getByRole('dialog');
  await dialog.getByLabel('Satellite ID', { exact: true }).fill('TEST-900');
  await dialog.getByLabel(/Altitude/).fill('-1');
  await dialog.getByLabel(/Velocity/).fill('7.5');
  await dialog.getByRole('button', { name: 'Save entry' }).click();
  await expect(dialog.getByRole('alert')).toContainText('Altitude must be greater than zero');
  await dialog.getByLabel(/Altitude/).fill('450');
  await dialog.getByLabel('Health status', { exact: true }).fill('healthy');
  await dialog.getByRole('button', { name: 'Save entry' }).click();
  await expect(dialog).toHaveCount(0);
  await page.getByLabel('Filter telemetry by satellite ID').fill('TEST-900');
  await page.getByLabel('Filter telemetry by health status').fill('healthy');
  await expect(page.locator('tbody tr')).toHaveCount(1);
  await page.getByRole('button', { name: 'Select satellite TEST-900' }).click();
  await expect(page.locator('.detail-panel')).toContainText('No orbital data available');
  await page.getByRole('button', { name: 'Delete entry for TEST-900' }).click();
  await expect(page.getByRole('heading', { name: 'No matching entries' })).toBeVisible();
});

test('sorts numeric data and paginates the filtered result', async ({ page, request }) => {
  const ids: string[] = [];
  try {
    for (const altitude of [9, 100, 20, 50, 200, 30, 70]) {
      const res = await request.post('/telemetry', {
        data: {
          satelliteId: 'PAGING-TEST',
          timestamp: '2026-12-04T21:00:00Z',
          altitude,
          velocity: 7,
          status: 'maintenance',
        },
      });
      expect(res.status()).toBe(201);
      ids.push((await res.json()).id);
    }
    await page.goto('/?renderer=webgl');
    await page.getByLabel('Filter telemetry by satellite ID').fill('PAGING-TEST');
    await expect(page.locator('tbody tr')).toHaveCount(6);
    await page.getByRole('button', { name: 'Altitude', exact: true }).click();
    await expect(page.locator('tbody tr').first().locator('td').nth(2)).toHaveText('200.00');
    await page.getByRole('button', { name: 'Altitude', exact: true }).click();
    await expect(page.locator('tbody tr').first().locator('td').nth(2)).toHaveText('9.00');
    await page.getByRole('button', { name: 'Next page' }).click();
    await expect(page.locator('tbody tr')).toHaveCount(1);
    await expect(page.locator('tbody tr').first().locator('td').nth(2)).toHaveText('200.00');
    await expect(page.getByRole('button', { name: 'Next page' })).toBeDisabled();
  } finally {
    for (const id of ids) await request.delete(`/telemetry/${id}`);
  }
});

test('retains the last scene and reports a disconnected backend', async ({ page }) => {
  await page.goto('/?renderer=webgl');
  await expect(page.locator('.catalog-item')).toHaveCount(5);
  await page.route('**/scene', (route) => route.abort('failed'));
  await expect(page.getByRole('alert')).toContainText('Showing the last received scene');
  await expect(page.locator('.catalog-item')).toHaveCount(5);
  await expect(page.getByRole('button', { name: 'Add entry' })).toBeEnabled();
  await expect(page.getByRole('button', { name: 'Record predicted sample' })).toBeDisabled();
});

test('keeps the cockpit usable on a narrow mobile screen', async ({ page }, testInfo) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/?renderer=webgl');
  await expect(page.getByTestId('viewport')).toHaveAttribute('data-renderer', 'webgl2');
  await page.getByRole('button', { name: '2D ground track' }).click();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.screenshot({ path: testInfo.outputPath('mobile.png'), fullPage: true });
  await page.getByRole('button', { name: 'Add entry' }).click();
  await expect(page.getByRole('dialog')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(page.getByRole('dialog')).toHaveCount(0);
});

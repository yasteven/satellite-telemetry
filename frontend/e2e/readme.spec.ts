import { expect, test } from '@playwright/test';

test('title opens repository documentation and restores the same cockpit', async ({
  page,
}, testInfo) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('/?renderer=webgl');
  await expect(page).toHaveTitle('Sat-Tel — Satellite telemetry');
  await expect(page.getByTestId('viewport')).toHaveAttribute('data-renderer', 'webgl2');
  await expect(page.getByRole('heading', { level: 1 })).toContainText('TRACKED OBJECTS');
  await expect(page.getByRole('heading', { level: 1 })).toContainText('1 Hz');
  await page.getByRole('button', { name: '2D ground track' }).click();
  await page.locator('.catalog-item').filter({ hasText: 'HST' }).click();
  await page.getByRole('button', { name: 'Pause view' }).click();
  await page.getByRole('button', { name: 'Zoom in' }).click();
  await page.getByLabel('Filter telemetry by satellite ID').fill('20580');
  await expect(page.getByRole('button', { name: 'Select satellite 20580' }).first()).toBeVisible();
  await expect(page.locator('tbody tr').filter({ hasNotText: '20580' })).toHaveCount(0);
  await page.getByLabel('Filter telemetry by health status').fill('unknown');
  await page.evaluate(() => {
    (window as Window & { testCanvas?: HTMLCanvasElement }).testCanvas =
      document.querySelector('canvas')!;
  });
  const title = page.getByRole('button', { name: 'Sat-Tel — Open README' });
  await title.focus();
  await page.keyboard.press('Enter');
  await expect(page.getByRole('region', { name: 'Project documentation' })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Sat-Tel', exact: true })).toBeVisible();
  await expect(page.getByRole('heading', { name: 'Run locally', exact: true })).toBeVisible();
  await expect(page.getByTestId('viewport')).toBeHidden();
  await page.screenshot({ path: testInfo.outputPath('readme-desktop.png'), fullPage: true });
  await page
    .getByRole('button', { name: 'requirements checklist and next steps', exact: true })
    .click();
  await expect(
    page.getByRole('heading', { name: 'Requirements and next steps', exact: true }),
  ).toBeVisible();
  await expect(page.getByRole('row').filter({ hasText: 'Backend repository link' })).toContainText(
    'Linked',
  );
  await expect(page.getByRole('row').filter({ hasText: 'Docker bonus' })).toContainText(
    'Verified on Jetson / Minikube',
  );
  await page.getByRole('button', { name: 'return to the README', exact: true }).click();
  await page.getByRole('button', { name: 'API guide', exact: true }).last().click();
  await expect(
    page.getByRole('heading', { name: 'API and operation guide', exact: true }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'architecture', exact: true }).last().click();
  await expect(
    page.getByRole('heading', { name: 'Browser cockpit and actor backend' }),
  ).toBeVisible();
  await page.getByRole('button', { name: 'Sat-Tel — Return to cockpit' }).click();
  await expect(page.getByTestId('viewport')).toBeVisible();
  await expect(page.getByTestId('viewport')).toHaveAttribute('data-view', '2d');
  await expect(page.locator('.detail-panel')).toContainText('HST');
  await expect(page.getByLabel('Filter telemetry by satellite ID')).toHaveValue('20580');
  await expect(page.getByLabel('Filter telemetry by health status')).toHaveValue('unknown');
  await expect(page.getByRole('button', { name: 'Resume view' })).toBeVisible();
  expect(
    await page.evaluate(
      () =>
        document.querySelector('canvas') ===
        (window as Window & { testCanvas?: HTMLCanvasElement }).testCanvas,
    ),
  ).toBe(true);
  await page.getByRole('button', { name: 'Resume view' }).click();
  await page.getByRole('button', { name: '3D globe' }).click();
  await page.getByRole('button', { name: 'Reset view' }).click();
  await page.screenshot({ path: testInfo.outputPath('cockpit-desktop.png'), fullPage: true });
  expect(errors).toEqual([]);
});

test('README, linked requirement tables and both overview metrics fit a phone', async ({
  page,
}, testInfo) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/?renderer=webgl');
  await expect(page.getByRole('heading', { level: 1 })).toContainText('1 Hz');
  await page.getByRole('button', { name: 'Sat-Tel — Open README' }).click();
  await expect(page.getByRole('heading', { name: 'Sat-Tel', exact: true })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.getByRole('button', { name: 'Requirements & next steps', exact: true }).click();
  await expect(
    page.getByRole('heading', { name: 'Requirements and next steps', exact: true }),
  ).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= innerWidth)).toBe(true);
  await page.screenshot({ path: testInfo.outputPath('requirements-mobile.png'), fullPage: true });
  await page.getByRole('button', { name: 'Sat-Tel — Return to cockpit' }).click();
  await expect(page.getByRole('heading', { level: 1 })).toContainText('TRACKED OBJECTS');
  await expect(page.getByRole('heading', { level: 1 })).toContainText('1 Hz');
});

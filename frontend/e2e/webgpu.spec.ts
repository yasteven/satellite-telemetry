import { expect, test } from '@playwright/test';

test('renders both portal views with WebGPU', async ({ page }) => {
  test.skip(!process.env.TEST_WEBGPU, 'Set TEST_WEBGPU=1 on a WebGPU-capable test host.');
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  page.on('console', (message) => {
    if (message.type() === 'error') errors.push(message.text());
  });
  await page.goto('/');
  await expect(page.getByTestId('viewport')).toHaveAttribute('data-renderer', 'webgpu');
  await expect(page.locator('.detail-coordinates')).toContainText('min');
  await expect(page.locator('.viewport-message')).toHaveCount(0);
  await page.getByRole('button', { name: '2D ground track' }).click();
  await expect(page.getByTestId('viewport')).toHaveAttribute('data-view', '2d');
  // Wait for both render passes, including asynchronous graphics error events.
  await page.screenshot();
  await page.getByRole('button', { name: '3D globe' }).click();
  await page.screenshot();
  await page.getByRole('button', { name: 'Sat-Tel — Open README' }).click();
  await expect(page.getByRole('heading', { name: 'Sat-Tel', exact: true })).toBeVisible();
  await page.getByRole('button', { name: 'Sat-Tel — Return to cockpit' }).click();
  await expect(page.getByTestId('viewport')).toBeVisible();
  await expect(page.getByTestId('viewport')).toHaveAttribute('data-renderer', 'webgpu');
  await page.screenshot();
  expect(errors).toEqual([]);
});

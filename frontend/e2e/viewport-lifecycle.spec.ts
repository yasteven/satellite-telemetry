import { expect, test } from '@playwright/test';

test('retains the actual Earth canvas through scene refreshes and cockpit controls', async ({
  page,
}) => {
  const errors: string[] = [];
  page.on('pageerror', (error) => errors.push(error.message));
  await page.goto('/?renderer=webgl');
  const viewport = page.getByTestId('viewport');
  await expect(viewport).toHaveAttribute('data-renderer', 'webgl2');
  await expect(page.locator('.catalog-item')).toHaveCount(5);
  const canvas = await viewport.locator('canvas').elementHandle();
  expect(canvas).not.toBeNull();
  const canvasStayedMounted = async () => {
    expect(
      await canvas!.evaluate(
        (element) =>
          element.isConnected &&
          element === document.querySelector('[data-testid="viewport"] canvas'),
      ),
    ).toBe(true);
    await expect(viewport.locator('canvas')).toHaveCount(1);
    await expect(page.locator('.viewport-message')).toHaveCount(0);
  };
  // Do not pause the clock: the original regression recreated the renderer on
  // every scene response, even if the user did not touch any controls.
  for (let refresh = 0; refresh < 4; refresh++) {
    const clock = page.locator('.viewport-topline .mono');
    const before = await clock.textContent();
    await expect(clock).not.toHaveText(before || '');
    await canvasStayedMounted();
  }
  await page.getByRole('button', { name: 'Zoom in' }).click();
  await page.getByRole('button', { name: 'Move information panes to the right' }).click();
  await canvasStayedMounted();
  await page.getByRole('button', { name: '2D ground track' }).click();
  await page.locator('.catalog-item').filter({ hasText: 'HST' }).click();
  await expect(page.locator('.detail-panel')).toContainText('Hubble Space Telescope');
  await canvasStayedMounted();
  await page.getByRole('button', { name: 'Sat-Tel — Open README' }).click();
  await expect(viewport).toBeHidden();
  await page.getByRole('button', { name: 'Sat-Tel — Return to cockpit' }).click();
  await expect(viewport).toBeVisible();
  await canvasStayedMounted();
  await expect(viewport).toHaveAttribute('data-view', '2d');
  await page.getByRole('button', { name: '3D globe' }).click();
  await canvasStayedMounted();
  expect(errors).toEqual([]);
});

import { test, expect } from '@playwright/test';

test('screen and microphone chunks reach the recorder before stop, then play and seek', async ({
  page,
  request,
}) => {
  await page.addInitScript(() => {
    // Controlled sources replace only the OS pickers. Encoding, transport, disk,
    // remux and browser playback are real. Physical permissions need a host check.
    navigator.mediaDevices.getDisplayMedia = async () => {
      const canvas = document.createElement('canvas');
      canvas.width = 320;
      canvas.height = 180;
      const context = canvas.getContext('2d')!;
      let frame = 0;
      const timer = setInterval(() => {
        context.fillStyle = frame++ % 2 ? '#1c6b5d' : '#173a50';
        context.fillRect(0, 0, 320, 180);
        context.fillStyle = '#fff';
        context.fillText(`Sat-Tel ${frame}`, 20, 60);
      }, 80);
      const stream = canvas.captureStream(10);
      stream.getVideoTracks()[0].addEventListener('ended', () => clearInterval(timer));
      return stream;
    };
    navigator.mediaDevices.getUserMedia = async () => {
      const audio = new AudioContext();
      const tone = audio.createOscillator();
      const destination = audio.createMediaStreamDestination();
      tone.connect(destination);
      tone.start();
      await audio.resume();
      return destination.stream;
    };
  });
  await page.goto('/?renderer=webgl');
  await page.getByRole('button', { name: 'WATCHME ▶' }).click();
  await page.getByLabel('Recording name', { exact: true }).fill('Browser capture');
  await page.getByRole('button', { name: 'Record screen + mic' }).click();
  await page.getByRole('button', { name: 'COCKPIT', exact: true }).click();
  await expect(page.getByRole('status').filter({ hasText: /^RECORDING/ })).toBeVisible();
  await expect
    .poll(async () => {
      const items = await (await request.get('/recordings')).json();
      return (
        items.find((item: { name: string; bytes: number }) => item.name === 'Browser capture')
          ?.bytes || 0
      );
    })
    .toBeGreaterThan(0);
  await page.getByRole('button', { name: 'Stop & save' }).click();
  await expect(page.getByText('Recording saved.', { exact: true })).toBeVisible({
    timeout: 20_000,
  });
  await page.getByRole('button', { name: 'WATCHME ▶' }).click();
  const video = page.getByLabel('Recording playback');
  await expect(video).toBeVisible();
  await expect
    .poll(() =>
      video.evaluate(
        (element) =>
          Number.isFinite((element as HTMLVideoElement).duration) &&
          (element as HTMLVideoElement).duration > 0,
      ),
    )
    .toBe(true);
  await video.evaluate(async (element) => {
    const video = element as HTMLVideoElement;
    await video.play();
    video.currentTime = video.duration / 2;
  });
  await expect
    .poll(() => video.evaluate((element) => (element as HTMLVideoElement).currentTime))
    .toBeGreaterThan(0);
  await page.getByRole('button', { name: 'Sat-Tel — Open README' }).click();
  await page.getByRole('button', { name: 'Sat-Tel — Return to cockpit' }).click();
  await expect(video).toBeVisible();
  await page.screenshot({ path: '../info/bonus-cockpit.png', fullPage: true });
  await page.getByRole('button', { name: 'Delete recording' }).click();
  await expect(page.getByText('No recordings yet.', { exact: true })).toBeVisible();
});

test('Python cockpit uses the Python API and renders the same scene', async ({ page }) => {
  await page.goto('/?renderer=webgl');
  await page.getByRole('link', { name: 'Python', exact: true }).click();
  await expect(page).toHaveURL(/\/python\//);
  await expect(page.getByText('Service connected', { exact: true })).toBeVisible();
  const response = page.waitForResponse(
    (response) =>
      response.url().includes('/python/satellites/25544/sample') &&
      response.request().method() === 'POST',
  );
  await page.getByRole('button', { name: 'Record predicted sample' }).click();
  expect((await response).status()).toBe(201);
  await expect(
    page.getByRole('status').filter({ hasText: 'Predicted sample added' }),
  ).toBeVisible();
  await page.getByRole('button', { name: '2D ground track', exact: true }).click();
  await expect(page.locator('canvas')).toBeVisible();
});

test('recording pane stays within a narrow screen', async ({ page }) => {
  await page.setViewportSize({ width: 390, height: 844 });
  await page.goto('/?renderer=webgl');
  await page.getByRole('button', { name: 'WATCHME ▶' }).click();
  await expect(page.getByRole('heading', { name: 'Recordings', exact: true })).toBeVisible();
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(390);
});

import { defineConfig } from '@playwright/test';

export default defineConfig({
  testDir: './e2e',
  testIgnore: 'bonus.spec.ts',
  fullyParallel: false,
  workers: 1,
  timeout: 30_000,
  reporter: 'list',
  use: {
    baseURL: 'http://127.0.0.1:18080',
    viewport: { width: 1440, height: 1100 },
    screenshot: 'only-on-failure',
    trace: 'retain-on-failure',
    launchOptions: {
      executablePath: process.env.PLAYWRIGHT_CHROMIUM_EXECUTABLE || undefined,
      args: [
        '--no-sandbox',
        '--use-angle=swiftshader',
        '--enable-unsafe-swiftshader',
        ...(process.env.TEST_WEBGPU
          ? [
              '--enable-unsafe-webgpu',
              '--enable-features=Vulkan',
              '--use-vulkan=swiftshader',
              '--disable-vulkan-surface',
            ]
          : []),
      ],
    },
  },
  webServer: {
    command: 'env -u SATELLITE_CSV ../target/debug/satellite-telemetry',
    url: 'http://127.0.0.1:18080/health',
    reuseExistingServer: false,
    timeout: 15_000,
    env: { BIND_ADDR: '127.0.0.1:18080', SATELLITE_FEED: 'demo', FRONTEND_DIR: 'dist' },
  },
});

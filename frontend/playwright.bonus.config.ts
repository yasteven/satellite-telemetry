import { defineConfig } from '@playwright/test';
import { mkdtempSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import base from './playwright.config';

const recordings = mkdtempSync(join(tmpdir(), 'sat-tel-browser-'));
process.env.SAT_TEL_E2E_RECORDING_DIR = recordings;
export default defineConfig({
  ...base,
  testMatch: 'bonus.spec.ts',
  testIgnore: [],
  globalTeardown: './e2e/bonus-teardown.ts',
  use: { ...base.use, baseURL: 'http://127.0.0.1:15173' },
  webServer: [
    {
      command: 'env -u SATELLITE_CSV ../target/debug/satellite-telemetry',
      url: 'http://127.0.0.1:18080/health',
      env: { BIND_ADDR: '127.0.0.1:18080', SATELLITE_FEED: 'demo', FRONTEND_DIR: 'dist' },
    },
    {
      command: 'env -u SATELLITE_CSV ../.venv/bin/python -m sattel',
      url: 'http://127.0.0.1:18081/health',
      env: {
        PYTHONPATH: '../python_backend',
        BIND_ADDR: '127.0.0.1:18081',
        SATELLITE_FEED: 'demo',
        FRONTEND_DIR: 'dist',
      },
    },
    {
      command: '../target/debug/sat-tel-recorder',
      url: 'http://127.0.0.1:18090/health',
      env: {
        RECORDING_BIND_ADDR: '127.0.0.1:18090',
        RECORDING_DIR: recordings,
        RECORDING_ORIGIN: 'http://127.0.0.1:15173',
      },
    },
    {
      command: 'npm run dev -- --port 15173 --strictPort',
      url: 'http://127.0.0.1:15173',
      env: {
        API_TARGET: 'http://127.0.0.1:18080',
        PYTHON_TARGET: 'http://127.0.0.1:18081',
        RECORDING_TARGET: 'http://127.0.0.1:18090',
        VITE_FULL_STACK: '1',
      },
    },
  ],
});

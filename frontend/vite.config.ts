import { defineConfig } from 'vitest/config';
import react from '@vitejs/plugin-react';
import { fileURLToPath } from 'node:url';

export default defineConfig({
  plugins: [react()],
  server: {
    // README and linked documents live in the repository root, shared with the cockpit.
    fs: { allow: [fileURLToPath(new URL('..', import.meta.url))] },
    proxy: {
      ...Object.fromEntries(
        ['/telemetry', '/scene', '/satellites', '/health', '/manual-orbits'].map((path) => [
          path,
          process.env.API_TARGET || 'http://127.0.0.1:8080',
        ]),
      ),
      '/recordings': { target: process.env.RECORDING_TARGET || 'http://127.0.0.1:8090', ws: true },
      '/python/telemetry': {
        target: process.env.PYTHON_TARGET || 'http://127.0.0.1:8081',
        rewrite: (path) => path.replace(/^\/python/, ''),
      },
      '/python/scene': {
        target: process.env.PYTHON_TARGET || 'http://127.0.0.1:8081',
        rewrite: (path) => path.replace(/^\/python/, ''),
      },
      '/python/satellites': {
        target: process.env.PYTHON_TARGET || 'http://127.0.0.1:8081',
        rewrite: (path) => path.replace(/^\/python/, ''),
      },
      '/python/manual-orbits': {
        target: process.env.PYTHON_TARGET || 'http://127.0.0.1:8081',
        rewrite: (path) => path.replace(/^\/python/, ''),
      },
      '/python/health': {
        target: process.env.PYTHON_TARGET || 'http://127.0.0.1:8081',
        rewrite: (path) => path.replace(/^\/python/, ''),
      },
    },
  },
  test: {
    // The Jetson also hosts Kubernetes and image compilation. Keep isolated
    // test files sequential so startup does not create a burst of Node forks.
    fileParallelism: false,
    maxWorkers: 1,
    // Multi-step cockpit tests exceeded Vitest's 5-second default in the
    // Jetson container build. Keep a finite deadline without skipping checks.
    testTimeout: 30_000,
    environment: 'jsdom',
    setupFiles: ['./src/test/setup.ts'],
    include: ['src/**/*.test.{ts,tsx}'],
  },
});

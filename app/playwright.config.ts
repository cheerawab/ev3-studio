import { defineConfig, devices } from '@playwright/test';

// Headless smoke test against the browser build (npm run dev:web on port 5178).
export default defineConfig({
  testDir: './e2e',
  timeout: 90_000,
  fullyParallel: false,
  workers: 1,
  reporter: [['list']],
  use: {
    baseURL: 'http://localhost:5178',
    headless: true,
    viewport: { width: 1440, height: 900 },
    acceptDownloads: true,
    trace: 'off',
  },
  projects: [{ name: 'chromium', use: { ...devices['Desktop Chrome'], viewport: { width: 1440, height: 900 } } }],
  webServer: {
    command: 'npm run dev:web',
    url: 'http://localhost:5178',
    reuseExistingServer: true,
    timeout: 180_000,
  },
});

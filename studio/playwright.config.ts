import { defineConfig, devices } from "@playwright/test";

// End-to-end tests run Studio (`vite preview`, which proxies /v1 to the API exactly
// like the container's nginx) against a REAL Cognivex server. They need:
//   COGNIVEX_TEST_URL          the API, e.g. http://127.0.0.1:8080
//   COGNIVEX_TEST_ADMIN_TOKEN  the operator token (only used by global setup, never by Studio)
// Each run creates its own tenant.
const api = process.env.COGNIVEX_TEST_URL ?? "http://127.0.0.1:8080";

export default defineConfig({
  testDir: "./e2e",
  globalSetup: "./e2e/global-setup.ts",
  fullyParallel: false,
  workers: 1,
  forbidOnly: Boolean(process.env.CI),
  retries: 0,
  timeout: 60_000,
  expect: { timeout: 10_000 },
  reporter: [["list"], ["html", { open: "never" }]],
  use: {
    baseURL: "http://127.0.0.1:4173",
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
    viewport: { width: 1440, height: 900 },
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"], viewport: { width: 1440, height: 900 } } }],
  webServer: {
    command: "npm run preview -- --host 127.0.0.1",
    url: "http://127.0.0.1:4173",
    reuseExistingServer: !process.env.CI,
    env: { COGNIVEX_STUDIO_API: api },
    timeout: 60_000,
  },
});

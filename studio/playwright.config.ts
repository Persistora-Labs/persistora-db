import { defineConfig, devices } from "@playwright/test";

// End-to-end tests run Studio (`vite preview`, which proxies /v1 to the API exactly
// like the container's nginx) against a REAL Persistora server. They need:
//   PERSISTORA_TEST_URL          the API, e.g. http://127.0.0.1:8080
//   PERSISTORA_TEST_ADMIN_TOKEN  the operator token (only used by global setup, never by Studio)
//   STUDIO_BASE_URL            optional: test an already running Studio (e.g. the
//                              container image, as CI does) instead of `vite preview`
// Each run creates its own tenant.
const api = process.env.PERSISTORA_TEST_URL ?? "http://127.0.0.1:8080";
const external = process.env.STUDIO_BASE_URL;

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
    baseURL: external ?? "http://127.0.0.1:4173",
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
    viewport: { width: 1440, height: 900 },
  },
  projects: [{ name: "chromium", use: { ...devices["Desktop Chrome"], viewport: { width: 1440, height: 900 } } }],
  webServer: external
    ? undefined
    : {
        command: "npm run preview -- --host 127.0.0.1",
        url: "http://127.0.0.1:4173",
        reuseExistingServer: !process.env.CI,
        env: { PERSISTORA_STUDIO_API: api },
        timeout: 60_000,
      },
});

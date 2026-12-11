import { defineConfig, devices } from "@playwright/test";

export default defineConfig({
  testDir: "./e2e",
  timeout: 30_000,
  // The two webServer instances share one Rust binary and throwaway DBs;
  // serial execution keeps the e2e state deterministic.
  fullyParallel: false,
  workers: 1,
  forbidOnly: !!process.env.CI,
  retries: process.env.CI ? 2 : 0,
  webServer: [
    {
      command: "node ./e2e/serve.mjs",
      url: "http://127.0.0.1:8799/healthz",
      timeout: 120_000,
      reuseExistingServer: false,
    },
    {
      command: "node ./e2e/serve.mjs",
      url: "http://127.0.0.1:8798/healthz",
      timeout: 120_000,
      reuseExistingServer: false,
      env: { RECALL_E2E_PORT: "8798", RECALL_E2E_API_KEY: "e2e-secret" },
    },
  ],
  use: {
    baseURL: "http://127.0.0.1:8799",
    trace: "retain-on-failure",
    screenshot: "only-on-failure",
    ...devices["Desktop Chrome"],
  },
  reporter: process.env.CI
    ? [["list"], ["html", { open: "never" }]]
    : [["list"]],
});

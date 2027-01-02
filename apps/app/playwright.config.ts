import { defineConfig, devices } from "@playwright/test";

const port = Number(process.env.STAYPUT_E2E_PORT ?? 4611);
const chrome = { ...devices["Desktop Chrome"], channel: "chrome", locale: "en-US", viewport: { width: 1280, height: 800 } };

export default defineConfig({
  testDir: "e2e",
  outputDir: "test-results",
  // One fake gateway holds the state, so the tests take turns.
  workers: 1,
  reporter: "line",
  use: { baseURL: `http://127.0.0.1:${port}` },
  projects: [
    { name: "light", use: { ...chrome, colorScheme: "light" }, testIgnore: /phone/ },
    { name: "dark", use: { ...chrome, colorScheme: "dark" }, testMatch: /a11y|shots/ },
    { name: "phone", use: { ...chrome, viewport: { width: 390, height: 844 }, hasTouch: true, isMobile: true }, testMatch: /a11y|shots|phone/ },
    { name: "phone-dark", use: { ...chrome, viewport: { width: 390, height: 844 }, colorScheme: "dark" }, testMatch: /a11y/ },
  ],
  webServer: {
    command: "bun ../../packages/client/fake/main.ts --test",
    url: `http://127.0.0.1:${port}`,
    env: { PORT: String(port), STEP_MS: "30" },
    reuseExistingServer: false,
  },
});

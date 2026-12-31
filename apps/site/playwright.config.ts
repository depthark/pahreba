import { defineConfig, devices } from "@playwright/test";

const port = Number(process.env.PAHREBA_SITE_PORT ?? 4621);
const chrome = { ...devices["Desktop Chrome"], channel: "chrome", locale: "en-US" };
const widths = { phone: 320, middle: 768, wide: 1280 };

export default defineConfig({
  testDir: "e2e",
  outputDir: "test-results",
  reporter: "line",
  workers: 3,
  use: { baseURL: `http://127.0.0.1:${port}` },
  projects: (["light", "dark"] as const).flatMap((colorScheme) =>
    Object.entries(widths).map(([name, width]) => ({ name: `${colorScheme}-${name}`, use: { ...chrome, colorScheme, viewport: { width, height: 800 } } })),
  ),
  webServer: { command: "bun src/serve.ts", url: `http://127.0.0.1:${port}`, env: { PORT: String(port) }, reuseExistingServer: false },
});

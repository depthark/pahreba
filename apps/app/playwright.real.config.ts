import { defineConfig, devices } from "@playwright/test";

/** The built program, its real gateway and sessions, a scripted model. Needs `bun run build && cargo build`. */
export default defineConfig({
  testDir: "e2e-real",
  timeout: 60_000,
  workers: 1,
  // Real processes on a slow computer.
  expect: { timeout: 20_000 },
  use: { ...devices["Desktop Chrome"], channel: "chrome", locale: "en-US" },
});

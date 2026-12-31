import { resolve } from "node:path";
import { startFake } from "./gateway.ts";

const fake = startFake({
  port: Number(process.env.PORT ?? 4600),
  token: process.env.PAHREBA_FAKE_TOKEN ?? "demo",
  stepMs: Number(process.env.STEP_MS ?? 400),
  web: resolve(import.meta.dir, "../../../apps/app/dist"),
  testControls: process.argv.includes("--test"),
});
process.stdout.write(`fake gateway on http://127.0.0.1:${fake.port}, token "${process.env.PAHREBA_FAKE_TOKEN ?? "demo"}"\n`);

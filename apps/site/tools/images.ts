// Takes the pictures of the site: the app as it is now, with the made up sessions of the fake gateway,
// and the card that other places show next to a link. Run it after `bun run build` when the app changes:
// `bun apps/site/tools/images.ts`. Needs an installed Google Chrome and `cwebp`.
import { execFileSync } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { type Browser, chromium, type Page } from "@playwright/test";
import { startFake } from "../../../packages/client/fake/gateway.ts";

const images = resolve(import.meta.dirname, "../images");
const temp = mkdtempSync(join(tmpdir(), "stayput-images-"));
const row = (page: Page, name: string) => page.locator("button.row", { hasText: name });

async function enter(browser: Browser, width: number, height: number, colorScheme: "light" | "dark") {
  const fake = startFake({ port: 0, token: "demo", stepMs: 5, web: resolve(import.meta.dirname, "../../app/dist") });
  const page = await browser.newPage({ viewport: { width, height }, deviceScaleFactor: 2, colorScheme, locale: "en-US", hasTouch: width < 500, isMobile: width < 500 });
  await page.goto(`http://127.0.0.1:${fake.port}/`);
  await page.getByLabel("Code").fill("demo");
  await page.getByRole("button", { name: "Connect" }).click();
  await row(page, "Send the order notice").click();
  await page.locator('.approval button[aria-disabled="false"]').last().waitFor();
  return page;
}

async function save(page: Page, name: string) {
  const png = join(temp, `${name}.png`);
  await page.screenshot({ path: png });
  execFileSync("cwebp", ["-quiet", "-q", "86", png, "-o", join(images, `${name}.webp`)]);
  await page.close();
}

const browser = await chromium.launch({ channel: "chrome" });
for (const scheme of ["light", "dark"] as const) {
  const desk = await enter(browser, 1440, 900, scheme);
  await desk.keyboard.press("Alt+Shift+KeyR");
  await row(desk, "Fix the price total").click();
  await desk.getByRole("button", { name: "Changes", exact: true }).last().click();
  await desk.getByRole("table").first().waitFor();
  await row(desk, "Send the order notice").click();
  await desk.mouse.move(0, 0);
  await desk.waitForTimeout(800);
  await save(desk, `desk-${scheme}`);
  await save(await enter(browser, 390, 844, scheme), `phone-${scheme}`);
}
const card = await browser.newPage({ viewport: { width: 1200, height: 630 }, colorScheme: "light" });
await card.goto(`file://${resolve(import.meta.dirname, "../dist/index.html")}`);
await card.screenshot({ path: join(images, "card.png") });
await browser.close();
rmSync(temp, { recursive: true });
process.exit(0);

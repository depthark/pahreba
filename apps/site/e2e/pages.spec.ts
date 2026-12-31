import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";
import { pageNames, folder } from "../src/page.ts";
import { langs } from "../src/sources.ts";

const paths = langs.flatMap((lang) => pageNames.map((name) => ({ lang, path: `/${folder(lang, name)}` })));

/** Errors, refused resources and requests to another host. */
function watch(page: Page): string[] {
  const problems: string[] = [];
  page.on("pageerror", (error) => problems.push(String(error)));
  page.on("console", (message) => message.type() === "error" && problems.push(message.text()));
  page.on("requestfailed", (sent) => problems.push(`failed ${sent.url()}`));
  page.on("request", (sent) => new URL(sent.url()).hostname !== "127.0.0.1" && problems.push(sent.url()));
  return problems;
}

async function clean(page: Page) {
  const { violations } = await new AxeBuilder({ page }).withTags(["wcag2a", "wcag2aa", "wcag21a", "wcag21aa", "wcag22aa", "best-practice"]).analyze();
  expect(violations.map((v) => `${v.id}: ${v.help} ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
}

for (const { lang, path } of paths) {
  test(path, async ({ page }) => {
    const problems = watch(page);
    await page.goto(path);
    await expect(page.locator("html")).toHaveAttribute("lang", lang);
    await expect(page.locator("h1")).toHaveCount(1);
    await clean(page);
    // Nothing sticks out to the side, and no word of the picture leaves its box.
    expect(await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth)).toBeLessThanOrEqual(0);
    expect(await page.evaluate(crowded)).toEqual([]);
    expect(problems).toEqual([]);
  });
}

test("text at 200 % makes no page scroll sideways", async ({ page }) => {
  // The browser's own default size, not zoom, so that rem and media queries follow.
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Page.enable");
  await cdp.send("Page.setFontSizes", { fontSizes: { standard: 32, fixed: 26 } });
  const wide: string[] = [];
  for (const { path } of paths) {
    await page.goto(path);
    const over = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
    if (over > 0) wide.push(`${path} by ${over} px`);
  }
  expect(wide).toEqual([]);
});

/** Texts of the picture that are wider than their place. Runs in the page. */
function crowded(): string[] {
  return [...document.querySelectorAll<SVGTextElement>(".picture text")].flatMap((text) => {
    const { x, width, y } = text.getBBox();
    const boxed = y > 284 && y < 372;
    const centre = x + width / 2;
    const room = boxed ? 108 : text.classList.contains("start") ? 360 : 2 * Math.min(centre, 360 - centre);
    return width > room || x < 0 || x + width > 360 ? [`${text.textContent}: ${Math.round(width)} of ${room}`] : [];
  });
}

test("the keyboard reaches the content first", async ({ page }) => {
  await page.goto("/");
  await page.keyboard.press("Tab");
  const skip = page.getByRole("link", { name: "Skip to content" });
  await expect(skip).toBeFocused();
  await expect(skip).toBeInViewport();
  await page.keyboard.press("Enter");
  await expect(page.locator("main")).toBeFocused();
});

test("reads without JavaScript", async ({ browser, baseURL, viewport, colorScheme }) => {
  const context = await browser.newContext({ javaScriptEnabled: false, viewport, colorScheme: colorScheme ?? null });
  const page = await context.newPage();
  await page.goto(`${baseURL}/`);
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Pahreba");
  await expect(page.locator("pre").first()).toContainText("pahreba");
  await context.close();
});

test("prints on white with dark ink", async ({ page }) => {
  for (const path of ["/", "/docs/", "/sk/security/"]) {
    await page.emulateMedia({ media: "print" });
    await page.goto(path);
    await expect(page.locator("body")).toHaveCSS("color", "rgb(0, 0, 0)");
    await expect(page.locator(".top nav").first()).toBeHidden();
    await clean(page);
  }
});

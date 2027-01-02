import AxeBuilder from "@axe-core/playwright";
import { expect, type Page, test } from "@playwright/test";
import { folder, pageNames } from "../src/page.ts";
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
  const measure = async (font: string) => {
    for (const { path } of paths) {
      await page.goto(path);
      await page.evaluate(() => document.fonts.ready);
      const over = await page.evaluate(() => document.documentElement.scrollWidth - window.innerWidth);
      if (over > 0) wide.push(`${path} by ${over} px, ${font}`);
    }
  };
  await measure("own fonts");
  // Until the fonts arrive, or when they never do, the page has a font of the system. This one is wide.
  await page.route("**/fonts/**", (route) => route.abort());
  await page.route("**/style.css", async (route) => {
    const answer = await route.fetch();
    await route.fulfill({ response: answer, body: `${await answer.text()}\n* { font-family: Verdana, "DejaVu Sans", sans-serif !important; }` });
  });
  await measure("font of the system");
  expect(wide).toEqual([]);
});

/** Words of the picture that are wider than their room or that the window cuts. Runs in the page. */
function crowded(): string[] {
  return [...document.querySelectorAll<SVGTextElement>(".picture text")].flatMap((text) => {
    const { left, right } = text.getBoundingClientRect();
    const { width } = text.getBBox();
    const outside = text.classList.contains("p-outside");
    return width > 166 || (!outside && (left < 0 || right > window.innerWidth)) ? [`${text.textContent}: ${Math.round(width)}`] : [];
  });
}

test("the picture never lies under the words", async ({ page }) => {
  for (const width of [320, 390, 640, 820, 900, 1100, 1440, 2200]) {
    await page.setViewportSize({ width, height: 900 });
    for (const path of ["/", "/sk/", "/cs/"]) {
      await page.goto(path);
      const under = await page.evaluate(() => {
        const words = [...document.querySelectorAll(".words > *")].map((one) => {
          const range = document.createRange();
          range.selectNodeContents(one);
          return range.getBoundingClientRect();
        });
        const parts = [...document.querySelectorAll(".picture :is(.p-roof, .p-roof-shade, .p-wall, .p-sun, .p-cloud, .p-tree, .p-hedge)")].map((one) => one.getBoundingClientRect());
        return words.filter((a) => parts.some((b) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom)).length;
      });
      expect(`${path} at ${width}: ${under}`).toBe(`${path} at ${width}: 0`);
    }
  }
});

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
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("The AI agent that stays in its folder");
  await expect(page.locator(".how pre").first()).toContainText("stayput");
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

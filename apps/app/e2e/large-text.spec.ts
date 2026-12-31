// The text at 200 %: the browser's own default size, not zoom, so that rem and media queries follow.
import type { Page } from "@playwright/test";
import { enter, expect, row, test } from "./helpers.ts";

async function bigText(page: Page) {
  const cdp = await page.context().newCDPSession(page);
  await cdp.send("Page.enable");
  await cdp.send("Page.setFontSizes", { fontSizes: { standard: 32, fixed: 26 } });
  // The font of the system differs from computer to computer. Verdana with some space is wider than
  // the ones of Linux.
  await page.addInitScript(() => addEventListener("DOMContentLoaded", () => {
    const sheet = new CSSStyleSheet();
    sheet.replaceSync("* { font-family: Verdana, 'DejaVu Sans', sans-serif !important; letter-spacing: 0.08em; }");
    document.adoptedStyleSheets.push(sheet);
  }));
}

/** What sticks out to the right, for the message of a failed test. */
const sideways = (page: Page) =>
  page.evaluate(() => {
    if (document.documentElement.scrollWidth <= innerWidth) return [];
    return [...document.querySelectorAll("body *")].filter((el) => el.getBoundingClientRect().right > innerWidth + 1).map((el) => `${el.className || el.tagName}: ${el.textContent?.slice(0, 40)}`);
  });
/** Texts inside these that are cut off instead of wrapped. */
const cut = (page: Page, selector: string) =>
  page.evaluate((selector) => [...document.querySelectorAll<HTMLElement>(selector)].filter((el) => el.scrollWidth > el.clientWidth + 1).map((el) => el.textContent), selector);

for (const viewport of [
  { width: 320, height: 800 },
  { width: 1280, height: 800 },
]) {
  test(`200 % text at ${viewport.width} px: nothing is cut and the history stays usable`, async ({ page }) => {
    await page.setViewportSize(viewport);
    await bigText(page);
    await enter(page);
    await expect(row(page, "Look for slow queries")).toBeVisible();
    expect(await page.evaluate(() => getComputedStyle(document.documentElement).fontSize)).toBe("32px");
    expect(await sideways(page)).toEqual([]);
    expect(await cut(page, ".row-name, .row-detail, .state, .btn")).toEqual([]);
    for (const name of ["Approvals", "Commands"]) {
      await expect(page.getByRole("button", { name: new RegExp(`^${name}`) })).toBeInViewport({ ratio: 1 });
    }

    await row(page, "Look for slow queries").click();
    await expect(page.getByText("no index on the date column")).toBeVisible();
    expect(await sideways(page)).toEqual([]);
    expect(await cut(page, "h1, .btn, .state")).toEqual([]);
    const history = page.getByRole("region", { name: "Messages and steps" });
    await history.scrollIntoViewIfNeeded();
    // Six lines of this text or more can be seen at once.
    expect((await history.boundingBox())?.height).toBeGreaterThanOrEqual(270);
    await expect(history).toBeInViewport({ ratio: 0.9 });
    // The message box is still reached.
    const message = page.getByRole("textbox", { name: "Message" });
    await message.focus();
    await expect(message).toBeInViewport({ ratio: 1 });
  });

  test(`200 % text at ${viewport.width} px: no other screen scrolls sideways either`, async ({ page }) => {
    await page.setViewportSize(viewport);
    await bigText(page);
    await enter(page);
    // Also inside the parts that scroll: an answer to a question must not be read sideways.
    const fits = async () => {
      expect(await sideways(page)).toEqual([]);
      expect(await cut(page, ".stack, .approval, .facts dd, .changes, .new, .dialog, .options, .keys")).toEqual([]);
    };
    await page.getByRole("button", { name: /^Approvals/ }).click();
    await expect(page.locator(".approval")).toBeVisible();
    await fits();
    await page.getByRole("button", { name: "Back to the list" }).click();
    await row(page, "Fix the price total").click();
    await page.getByRole("button", { name: "Changes", exact: true }).click();
    await expect(page.getByRole("table").first()).toBeVisible();
    await fits();
    await page.getByRole("button", { name: "New session" }).click();
    await fits();
    await page.getByRole("button", { name: "Commands" }).click();
    await fits();
    await page.getByRole("combobox", { name: "Search commands" }).fill("shortcuts");
    await page.keyboard.press("Enter");
    await expect(page.getByRole("dialog", { name: "Shortcuts" })).toBeVisible();
    await fits();
  });
}

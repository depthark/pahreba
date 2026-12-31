// The whole way through without a pointer.
import type { Locator, Page } from "@playwright/test";
import { expect, test } from "./helpers.ts";

async function tabTo(page: Page, target: Locator, back = false) {
  for (let i = 0; i < 60; i++) {
    if (await target.evaluate((el) => el === document.activeElement).catch(() => false)) return;
    await page.keyboard.press(back ? "Shift+Tab" : "Tab");
  }
  throw new Error("not reachable by keyboard");
}

const focusIsSomewhere = (page: Page) => expect.poll(() => page.evaluate(() => document.activeElement !== document.body)).toBe(true);

test("start a task, answer the approval, split, close", async ({ page }) => {
  await page.goto("/");
  await tabTo(page, page.getByLabel("Token"));
  await page.keyboard.type("demo");
  await page.keyboard.press("Enter");
  await expect(page.getByText("Connected to demo-computer")).toBeVisible();

  await page.keyboard.press("Alt+Shift+KeyN");
  await focusIsSomewhere(page);
  const task = page.getByRole("textbox", { name: "What should be done" });
  await tabTo(page, task);
  await page.keyboard.type("Please send the report");
  await expect(page.getByRole("combobox", { name: "Folder" })).toHaveValue("/home/demo/shop");
  await tabTo(page, page.getByRole("button", { name: "Start" }));
  await page.keyboard.press("Enter");

  const pane = page.locator("[data-pane=p1]");
  await expect(pane.getByRole("heading", { level: 2, name: "Please send the report" })).toBeFocused();
  const approval = pane.locator(".approval");
  await expect(approval).toBeVisible();
  await expect(page.locator("[data-live=assertive]")).toContainText("Approval needed in Please send the report");

  // Enter in the message box must never answer.
  const message = pane.getByRole("textbox", { name: "Message" });
  await tabTo(page, message);
  await page.keyboard.press("Enter");
  await page.keyboard.type("thanks");
  await page.keyboard.press("Enter");
  await expect(approval).toBeVisible();
  await expect(message).toHaveValue("");

  const send = approval.getByRole("button", { name: "Send", exact: true });
  await expect(send).toHaveAttribute("aria-disabled", "false");
  await tabTo(page, send, true);
  await page.keyboard.press("Enter");
  await expect(approval).toHaveCount(0);
  await expect(pane.getByText("You allowed: Send 214 bytes to orders@example.test")).toBeVisible();
  await focusIsSomewhere(page);
  await expect(page.locator("[data-live=polite]")).toContainText("Please send the report: finished. Read src/price.ts.");

  await page.keyboard.press("Alt+Shift+KeyR");
  await expect(page.locator("[data-pane]")).toHaveCount(2);
  await expect(page.locator("[data-pane=p2] [data-heading]")).toBeFocused();

  const divider = page.getByRole("separator");
  await tabTo(page, divider);
  await page.keyboard.press("ArrowRight");
  await expect(divider).toHaveAttribute("aria-valuenow", "55");

  await page.keyboard.press("Alt+Shift+KeyW");
  await expect(page.locator("[data-pane]")).toHaveCount(1);
  await expect(pane.locator("[data-heading]")).toBeFocused();
  await expect(page.locator(".statusline")).toHaveText("View closed. The session keeps running.");

  await page.keyboard.press("Alt+Shift+KeyU");
  await expect(page.locator("[data-pane]")).toHaveCount(2);
  await focusIsSomewhere(page);
});

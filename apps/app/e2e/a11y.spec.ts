import AxeBuilder from "@axe-core/playwright";
import type { Page } from "@playwright/test";
import { enter, expect, row, test } from "./helpers.ts";

async function clean(page: Page) {
  const { violations } = await new AxeBuilder({ page }).analyze();
  expect(violations.map((v) => `${v.id}: ${v.help} ${v.nodes.map((n) => n.target.join(" ")).join(", ")}`)).toEqual([]);
  await expect(page.locator("h1")).toHaveCount(1);
}

test("entering", async ({ page }) => {
  await page.goto("/");
  await clean(page);
});

test("list", async ({ page }) => {
  await enter(page);
  await expect(row(page, "Send the order notice")).toBeVisible();
  await clean(page);
});

test("session", async ({ page }) => {
  await enter(page);
  await row(page, "Look for slow queries").click();
  await expect(page.getByText("Pahreba’s promise does not hold")).toBeVisible();
  await expect(page.getByText("no index on the date column")).toBeVisible();
  await clean(page);
});

test("approval", async ({ page }) => {
  await enter(page);
  await page.getByRole("button", { name: /^Approvals/ }).click();
  await expect(page.getByRole("button", { name: "Send", exact: true })).toHaveAttribute("aria-disabled", "false");
  await expect(page.locator(".approval")).toContainText("invoice⟨U+202E⟩fdp.exe");
  await clean(page);
});

test("diff", async ({ page }) => {
  await enter(page);
  await row(page, "Fix the price total").click();
  await page.getByRole("button", { name: "Changes", exact: true }).click();
  await expect(page.getByRole("table").first()).toContainText("added");
  await clean(page);
});

test("terminal", async ({ page }) => {
  await enter(page);
  await row(page, "Shell in shop").click();
  await expect(page.locator(".xterm-rows")).toContainText("README.md");
  await clean(page);
});

test("new session, commands and shortcuts", async ({ page }) => {
  await enter(page);
  await page.getByRole("button", { name: "New session" }).click();
  await clean(page);
  await page.getByRole("button", { name: "Commands" }).click();
  await clean(page);
  await page.getByRole("combobox", { name: "Search commands" }).fill("shortcuts");
  await page.keyboard.press("Enter");
  await expect(page.getByRole("dialog", { name: "Shortcuts" })).toBeVisible();
  await clean(page);
});

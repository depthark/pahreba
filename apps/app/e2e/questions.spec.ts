import type { Page } from "@playwright/test";
import { enter, expect, row, test } from "./helpers.ts";

const approvals = (page: Page) => page.getByRole("button", { name: /^Approvals/ }).click();
const urgent = (page: Page) => page.locator("[data-live=assertive]");
const polite = (page: Page) => page.locator("[data-live=polite] p");

async function second(page: Page) {
  await page.getByRole("button", { name: "New session" }).click();
  await page.getByRole("textbox", { name: "What should be done" }).fill("Please send the report");
  await expect(page.getByRole("combobox", { name: "Folder" })).toHaveValue("/home/demo/shop");
  await page.getByRole("button", { name: "Start" }).click();
  await expect(urgent(page)).toContainText("Approval needed in Please send the report");
}

test("each Refuse button names its session", async ({ page }) => {
  await enter(page);
  await second(page);
  await approvals(page);
  await expect(page.getByRole("button", { name: "Refuse: Send the order notice" })).toBeVisible();
  await expect(page.getByRole("button", { name: "Refuse: Please send the report" })).toBeVisible();
});

test("a question answered elsewhere is said once and focus goes to the next heading", async ({ page, context }) => {
  await enter(page);
  await second(page);
  await approvals(page);
  const mine = page.getByRole("button", { name: "Refuse: Send the order notice" });
  await mine.focus();

  const other = await context.newPage();
  await enter(other);
  const theirs = other.getByRole("button", { name: "Refuse: Send the order notice" });
  await expect(theirs).toHaveAttribute("aria-disabled", "false");
  await theirs.click();

  await expect(page.getByRole("heading", { name: "Approval needed: Please send the report" })).toBeFocused();
  await expect(polite(page).filter({ hasText: "The question in Send the order notice is no longer open." })).toHaveCount(1);
  await expect(urgent(page)).not.toContainText("Send the order notice");
  await expect(urgent(page)).toContainText("Please send the report");

  // The last one, ended by stopping its session: focus goes to the heading of the pane.
  await page.getByRole("button", { name: "Refuse: Please send the report" }).focus();
  await row(other, "Please send the report").click();
  await other.locator(".meta").getByRole("button", { name: "Stop", exact: true }).click();
  await other.getByRole("button", { name: "Stop the session" }).click();
  await expect(page.locator(".pane-head [data-heading]")).toBeFocused();
  await expect(polite(page).filter({ hasText: "The question in Please send the report is no longer open." })).toHaveCount(1);
  await expect(urgent(page)).not.toContainText("Approval needed");
  await other.close();
});

test("an own answer takes the announcement away and says nothing about a closed question", async ({ page }) => {
  await enter(page);
  await approvals(page);
  await expect(urgent(page)).toContainText("Approval needed in Send the order notice");
  const refuse = page.getByRole("button", { name: "Refuse: Send the order notice" });
  await expect(refuse).toHaveAttribute("aria-disabled", "false");
  await refuse.click();
  await expect(page.getByText("Nothing is waiting for you.")).toBeVisible();
  await expect(urgent(page)).not.toContainText("Approval needed");
  await expect(polite(page).filter({ hasText: "no longer open" })).toHaveCount(0);
});

test("the note buttons of the changes are at least 24 px high", async ({ page }) => {
  await enter(page);
  await row(page, "Fix the price total").click();
  await page.getByRole("button", { name: "Changes", exact: true }).click();
  const buttons = page.getByRole("button", { name: /^Note on line/ });
  await expect(buttons.first()).toBeVisible();
  const low = await buttons.evaluateAll((all) => all.map((b) => b.getBoundingClientRect()).filter((r) => r.height < 24 || r.width < 24).length);
  expect(low).toBe(0);
});

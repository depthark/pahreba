import { enter, expect, row, test } from "./helpers.ts";

test("list, session, approval on a phone", async ({ page }) => {
  await enter(page);
  await row(page, "Send the order notice").tap();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Send the order notice");
  await expect(page.getByRole("heading", { level: 1 })).toBeFocused();
  await expect(page.getByRole("separator")).toHaveCount(0);
  const send = page.getByRole("button", { name: "Send", exact: true });
  await expect(send).toHaveAttribute("aria-disabled", "false");
  expect((await send.boundingBox())?.height).toBeGreaterThanOrEqual(44);
  await send.tap();
  await expect(page.getByText("You allowed:")).toBeVisible();
  await page.getByRole("button", { name: "Back to the list" }).tap();
  await expect(page.getByRole("heading", { level: 1 })).toHaveText("Sessions");
  const wide = await page.evaluate(() => document.documentElement.scrollWidth > innerWidth);
  expect(wide).toBe(false);
});

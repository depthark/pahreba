// Pictures for a person to look at. Only with STAYPUT_SHOTS set to a folder.
import { enter, expect, row, test } from "./helpers.ts";

const folder = process.env.STAYPUT_SHOTS;
test.skip(!folder, "set STAYPUT_SHOTS to take pictures");

test("main screens", async ({ page, isMobile }, info) => {
  const shot = (name: string) => page.screenshot({ path: `${folder}/${info.project.name}-${name}.png` });
  await enter(page);
  await shot("1-list");
  await row(page, "Send the order notice").click();
  await expect(page.locator(".approval button").last()).toHaveAttribute("aria-disabled", "false");
  await shot("2-approval");
  const back = () => page.getByRole("button", { name: "Back to the list" }).click();
  if (isMobile) await back();
  else await page.keyboard.press("Alt+Shift+KeyR");
  await row(page, "Fix the price total").click();
  await expect(page.locator(".history").last()).toContainText("adding a test");
  if (isMobile) await shot("3-session");
  await page.getByRole("button", { name: "Changes", exact: true }).last().click();
  await expect(page.getByRole("table").first()).toBeVisible();
  await shot("3-diff");
  if (isMobile) {
    await back();
    await back();
  } else await page.keyboard.press("Alt+Shift+KeyD");
  await row(page, "Shell in shop").click();
  await expect(page.locator(".xterm-rows")).toContainText("README.md");
  await shot("4-terminal");
  if (isMobile) await back();
  await page.getByRole("button", { name: "New session" }).click();
  await shot("5-new");
  await page.getByRole("button", { name: "Commands" }).click();
  await shot("6-palette");
});

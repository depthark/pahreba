import { enter, expect, row, test } from "./helpers.ts";

test("approval buttons do nothing for the first half second", async ({ page }) => {
  await enter(page);
  // The first view already shows approvals; go elsewhere, so that the buttons appear anew.
  await row(page, "Look for slow queries").click();
  // Measured in the page: when the button appears, a click on it then, and when it wakes up.
  const measured = page.evaluate(
    () =>
      new Promise<{ first: string | null; ms: number }>((resolve) => {
        let seen: { at: number; first: string | null } | null = null;
        const look = () => {
          const button = [...document.querySelectorAll(".approval button")].find((b) => b.textContent === "Refuse");
          if (!button) return;
          if (!seen) {
            seen = { at: performance.now(), first: button.getAttribute("aria-disabled") };
            (button as HTMLButtonElement).click();
          } else if (button.getAttribute("aria-disabled") === "false") resolve({ first: seen.first, ms: performance.now() - seen.at });
        };
        new MutationObserver(look).observe(document.body, { subtree: true, childList: true, attributes: true });
      }),
  );
  await page.getByRole("button", { name: /^Approvals/ }).click();
  const { first, ms } = await measured;
  expect(first).toBe("true");
  expect(ms).toBeGreaterThanOrEqual(480);
  const refuse = page.getByRole("button", { name: "Refuse" });
  await expect(page.getByText("Answer sent")).toHaveCount(0);
  await expect(refuse).not.toBeFocused();
  await refuse.click();
  await expect(page.getByText("Nothing is waiting for you.")).toBeVisible();
});

test("search, stop, tabs, zoom, float and focus history", async ({ page }) => {
  await enter(page);
  await page.getByRole("searchbox", { name: "Search sessions" }).fill("price");
  await expect(page.locator("button.row")).toHaveCount(1);
  await row(page, "Fix the price total").click();

  await page.keyboard.press("Alt+Shift+KeyD");
  await page.getByRole("searchbox", { name: "Search sessions" }).fill("");
  await row(page, "Look for slow queries").click();
  await expect(page.locator("[data-pane]")).toHaveCount(2);
  await page.keyboard.press("Alt+Shift+KeyZ");
  await expect(page.locator("[data-pane]:visible")).toHaveCount(1);
  await page.keyboard.press("Alt+Shift+KeyZ");
  await page.keyboard.press("Alt+Shift+KeyF");
  await expect(page.locator(".pane-floating")).toContainText("Look for slow queries");
  await page.keyboard.press("Alt+Shift+KeyF");
  await expect(page.locator(".pane-floating")).toHaveCount(0);
  await page.keyboard.press("Alt+Shift+KeyB");
  await expect(page.locator(".pane-focused h2")).toHaveText("Fix the price total");

  await page.keyboard.press("Alt+Shift+KeyT");
  await expect(page.getByRole("tab")).toHaveCount(2);
  await page.getByRole("tab").first().click();

  const pane = page.locator("[data-pane=p1]");
  await pane.getByRole("button", { name: "Stop", exact: true }).click();
  await page.getByRole("button", { name: "Stop the session" }).click();
  await expect(pane.getByText("The session ended: stopped")).toBeVisible();
});

test("a lost connection is said, comes back, and doubles nothing", async ({ page, request }) => {
  await enter(page);
  await row(page, "Look for slow queries").click();
  await expect(page.getByText("no index on the date column")).toBeVisible();
  await request.post("/__test/reset");
  await expect(page.getByText("Connected to demo-computer")).toBeVisible();
  await expect(page.getByText("no index on the date column")).toHaveCount(1);
});

test("a note on a line goes to the agent without the line", async ({ page }) => {
  await enter(page);
  await row(page, "Fix the price total").click();
  await page.getByRole("button", { name: "Changes", exact: true }).click();
  const first = page.getByRole("table").first();
  await first.getByRole("button").first().focus();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter");
  await page.getByRole("textbox", { name: /Note for the agent/ }).fill("please keep reduce");
  await page.keyboard.press("Enter");
  await expect(first.getByRole("button", { name: "Note on line 2" }).first()).toBeFocused();
  await page.getByRole("button", { name: /^Approvals/ }).click();
  await row(page, "Fix the price total").click();
  await expect(page.getByText("Note on removed line 2 of src/price.ts: please keep reduce")).toBeVisible();
});

test("the terminal takes keys, is left by a shortcut and has a text view", async ({ page }) => {
  await enter(page);
  await row(page, "Shell in shop").click();
  await expect(page.locator(".xterm-rows")).toContainText("README.md");
  await page.locator(".xterm").click();
  await page.keyboard.type("pwd");
  await expect(page.locator(".xterm-rows")).toContainText("$ pwd");
  await page.keyboard.press("Alt+Shift+KeyX");
  await expect(page.locator("[data-pane] [data-heading]")).toBeFocused();
  await page.getByRole("button", { name: "Text view" }).click();
  await expect(page.getByRole("region", { name: "Terminal content as text" })).toContainText("$ pwd");
});

test("theme and own shortcuts are remembered", async ({ page }) => {
  await enter(page);
  const command = async (text: string) => {
    await page.keyboard.press("Control+KeyK");
    if (!(await page.getByRole("dialog").isVisible())) await page.keyboard.press("Meta+KeyK");
    await page.getByRole("combobox", { name: "Search commands" }).fill(text);
    await page.keyboard.press("Enter");
  };
  await command("shortcuts");
  await page.getByRole("button", { name: "Change shortcut: New session" }).click();
  await page.keyboard.press("Alt+Shift+KeyA");
  await expect(page.getByRole("dialog")).toContainText("Already used for: Approvals");
  await page.keyboard.press("Alt+Shift+KeyY");
  await page.getByRole("button", { name: "Close", exact: true }).click();
  await page.keyboard.press("Alt+Shift+KeyY");
  await expect(page.getByRole("button", { name: "Start" })).toBeVisible();
  await command("Theme");
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await page.reload();
  await expect(page.locator("html")).toHaveAttribute("data-theme", "light");
  await expect(page.locator("html")).toHaveAttribute("lang", "en");
});

test("a new task says which model gets it and where the data goes", async ({ page }) => {
  await enter(page);
  await page.getByRole("button", { name: "New session" }).first().click();
  await expect(page.getByLabel("Exact model (optional)")).toHaveCount(0);
  await page.getByLabel("Model", { exact: true }).selectOption("opencode-go");
  await expect(page.getByText("is sent to OpenCode Go (subscription)")).toBeVisible();
  await page.getByLabel("Exact model (optional)").fill("glm-5.3");
  await page.getByLabel("What should be done").fill("Count the files");
  await page.getByLabel("Folder", { exact: true }).fill("/home/demo/shop");
  await page.getByRole("button", { name: "Start", exact: true }).click();
  await expect(page.getByText("opencode-go:glm-5.3").first()).toBeVisible();
  // Another agent has its own model.
  await page.getByRole("button", { name: "New session" }).first().click();
  await page.getByLabel("What to start").selectOption("pi");
  await expect(page.getByLabel("Model", { exact: true })).toHaveCount(0);
});

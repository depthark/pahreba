import { expect, type Page, test as base } from "@playwright/test";

/** Every test starts with the same sessions and fails on any error or blocked resource in the page. */
export const test = base.extend<{ problems: string[] }>({
  problems: [
    async ({ page, request }, use) => {
      const problems: string[] = [];
      page.on("pageerror", (error) => problems.push(String(error)));
      page.on("console", (message) => message.type() === "error" && problems.push(message.text()));
      page.on("request", (sent) => new URL(sent.url()).hostname !== "127.0.0.1" && !sent.url().startsWith("data:") && problems.push(sent.url()));
      await request.post("/__test/reset");
      await use(problems);
      expect(problems).toEqual([]);
    },
    { auto: true },
  ],
});

export async function enter(page: Page) {
  await page.goto("/");
  await page.getByLabel("Token").fill("demo");
  await page.getByRole("button", { name: "Connect" }).click();
  await expect(page.getByText("Connected to demo-computer")).toBeVisible();
}

export const row = (page: Page, name: string) => page.locator("button.row", { hasText: name });

export { expect };

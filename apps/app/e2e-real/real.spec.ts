import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";

const program = join(import.meta.dirname, "../../../target/debug/vatra");

type Turn = { say: string } | { tool: string; args: object };

/** A model that says what the test wrote down, one turn for each request. */
function model(turns: Turn[]): Promise<Server> {
  let at = 0;
  const server = createServer((request, response) => {
    let body = "";
    request.on("data", (piece) => (body += piece));
    request.on("end", () => {
      if (request.url === "/v1/models") return response.end(JSON.stringify({ data: [{ id: "scripted", meta: { n_ctx: 8192 } }] }));
      if (request.url?.endsWith("/input_tokens")) return response.end(JSON.stringify({ input_tokens: body.length / 4 }));
      const turn = turns[at++] ?? { say: "Done." };
      const delta =
        "say" in turn
          ? { content: turn.say }
          : { tool_calls: [{ index: 0, id: `call${at}`, type: "function", function: { name: turn.tool, arguments: JSON.stringify(turn.args) } }] };
      const events = [
        { choices: [{ index: 0, delta }] },
        { choices: [{ index: 0, delta: {}, finish_reason: "say" in turn ? "stop" : "tool_calls" }] },
        { choices: [], usage: { prompt_tokens: 10, completion_tokens: 5 } },
      ];
      response.setHeader("content-type", "text/event-stream");
      response.end(`${events.map((event) => `data: ${JSON.stringify(event)}\n\n`).join("")}data: [DONE]\n\n`);
    });
  });
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

test("a task from the browser: start, approve, change, go on after the app is closed", async ({ page }) => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), "vatra-real-")));
  const [home, work] = [join(root, "home"), join(root, "work")];
  mkdirSync(home);
  mkdirSync(work);
  writeFileSync(join(work, "notes.txt"), "one\n");
  writeFileSync(join(root, "outside.txt"), "from outside\n");
  const server = await model([
    { tool: "read", args: { path: join(root, "outside.txt") } },
    { tool: "edit", args: { path: "notes.txt", old: "one", new: "two" } },
    { say: "All changed." },
    { say: "Second answer." },
  ]);
  const port = String((server.address() as AddressInfo).port);
  const vatra = (...args: string[]) =>
    execFileSync(program, args, { cwd: work, env: { HOME: home, PATH: process.env.PATH ?? "", VATRA_LANG: "en" }, encoding: "utf8" });
  const link = (text: string) => /http:\/\/\S+/.exec(text)?.[0] ?? "";
  const problems: string[] = [];
  page.on("console", (message) => message.type() === "error" && problems.push(message.text()));
  try {
    const first = link(vatra("app", "--no-browser", "--port", port));
    await page.goto(first);
    await expect(page.getByText(/Connected to /)).toBeVisible();
    expect(page.url()).not.toContain("pair=");

    await page.getByRole("button", { name: "New session" }).click();
    await page.locator("[data-message]").fill("change the notes");
    await page.getByLabel(/^Folder/).fill(work);
    await page.getByLabel(/^Name/).fill("notes");
    await page.getByRole("button", { name: /^Start/ }).click();

    await expect(page.getByText("Approval needed", { exact: false }).first()).toBeVisible();
    expect(readFileSync(join(work, "notes.txt"), "utf8")).toBe("one\n");
    const allow = page.getByRole("button", { name: "Allow", exact: true });
    await expect(allow).toBeEnabled();
    await page.waitForTimeout(700); // The button does not take a click at once, on purpose.
    await allow.click();
    await expect(page.getByText("All changed.")).toBeVisible();
    expect(readFileSync(join(work, "notes.txt"), "utf8")).toBe("two\n");
    await page.screenshot({ path: join(import.meta.dirname, "../test-results/real.png") });

    // The app ends; the session does not, and the terminal can write to it.
    vatra("app", "--close");
    expect(vatra("sessions")).toContain("notes: waits for a message");
    vatra("say", "notes", "and again");

    // The link worked once.
    const second = link(vatra("app", "--no-browser", "--port", port));
    expect(second).not.toBe(first);
    await page.goto("about:blank");
    await page.goto(second);
    await page.getByRole("button", { name: /notes/ }).first().click();
    await expect(page.getByText("Second answer.")).toBeVisible();
    expect(problems.filter((text) => !/WebSocket|ERR_CONNECTION/.test(text))).toEqual([]);
  } finally {
    vatra("app", "--close");
    vatra("stop");
    server.close();
    rmSync(root, { recursive: true, force: true });
  }
});

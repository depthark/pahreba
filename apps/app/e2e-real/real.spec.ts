import { execFileSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { expect, test } from "@playwright/test";

const program = join(import.meta.dirname, "../../../target/debug/stayput");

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

function place(path = process.env.PATH ?? "") {
  const root = realpathSync(mkdtempSync(join(tmpdir(), "stayput-real-")));
  const [home, work] = [join(root, "home"), join(root, "work")];
  mkdirSync(home);
  mkdirSync(work);
  const stayput = (...args: string[]) =>
    execFileSync(program, args, { cwd: work, env: { HOME: home, PATH: path.replace("ROOT", root), SHELL: "/bin/sh", STAYPUT_LANG: "en" }, encoding: "utf8" });
  const over = () => {
    stayput("app", "--close");
    stayput("stop");
    rmSync(root, { recursive: true, force: true });
  };
  return { root, work, stayput, over };
}

const link = (text: string) => /http:\/\/\S+/.exec(text)?.[0] ?? "";

test("a task from the browser: start, approve, change, go on after the app is closed", async ({ page }) => {
  const { root, work, stayput, over } = place();
  writeFileSync(join(work, "notes.txt"), "one\n");
  writeFileSync(join(root, "outside.txt"), "from outside\n");
  const server = await model([
    { tool: "read", args: { path: join(root, "outside.txt") } },
    { tool: "edit", args: { path: "notes.txt", old: "one", new: "two" } },
    { say: "All changed." },
    { say: "Second answer." },
  ]);
  const port = String((server.address() as AddressInfo).port);
  const problems: string[] = [];
  page.on("console", (message) => message.type() === "error" && problems.push(message.text()));
  try {
    const first = link(stayput("app", "--no-browser", "--port", port));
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
    stayput("app", "--close");
    expect(stayput("sessions")).toContain("notes: waits for a message");
    stayput("say", "notes", "and again");

    // The link worked once.
    const second = link(stayput("app", "--no-browser", "--port", port));
    expect(second).not.toBe(first);
    // A phone behind a proxy finds it again.
    expect(new URL(second).port).toBe(new URL(first).port);
    await page.goto("about:blank");
    await page.goto(second);
    await page.getByRole("button", { name: /notes/ }).first().click();
    await expect(page.getByText("Second answer.")).toBeVisible();
    expect(problems.filter((text) => !/WebSocket|ERR_CONNECTION/.test(text))).toEqual([]);
  } finally {
    over();
    server.close();
  }
});

test("a shell and another agent from the browser", async ({ page }) => {
  const { root, work, stayput, over } = place("ROOT/bin:/usr/bin:/bin");
  mkdirSync(join(root, "bin"));
  // Installed, but it ends at once: this test is about the question before it starts.
  for (const name of ["pi", "pi-acp"]) writeFileSync(join(root, "bin", name), "#!/bin/sh\ntouch started\n", { mode: 0o755 });
  try {
    await page.goto(link(stayput("app", "--no-browser")));
    await page.getByRole("button", { name: "New session" }).click();
    await page.getByLabel("What to start").selectOption("terminal");
    await page.getByLabel(/^Folder/).fill(work);
    await page.getByLabel(/^Name/).fill("shell");
    await page.getByRole("button", { name: /^Start/ }).click();
    await page.getByRole("group", { name: /shell/ }).click();
    await page.keyboard.type("echo sum-$((40+2)) > made; cat made\n");
    await expect.poll(() => existsSync(join(work, "made")) && readFileSync(join(work, "made"), "utf8")).toBe("sum-42\n");
    await page.screenshot({ path: join(import.meta.dirname, "../test-results/shell.png") });

    await page.getByRole("button", { name: "New session" }).click();
    await page.getByLabel("What to start").selectOption("pi");
    await page.getByLabel(/^Folder/).fill(work);
    await page.getByRole("button", { name: /^Start/ }).click();
    await expect(page.getByText(/It decides by itself in this folder/).first()).toBeVisible();
    await expect(page.getByText("It has no network.").first()).toBeVisible();
    await page.screenshot({ path: join(import.meta.dirname, "../test-results/guest.png") });
    await page.waitForTimeout(700);
    await page.getByRole("button", { name: "Refuse" }).first().click();
    await expect.poll(() => stayput("sessions")).toContain("pi: finished");
    expect(existsSync(join(work, "started"))).toBe(false);
    expect(stayput("sessions")).toContain("shell: ");
  } catch (error) {
    // Which session is there, and what does it say? Shown only when something went wrong.
    console.log(stayput("sessions"), await page.locator("body").innerText(), await page.getByLabel(/^Folder/).inputValue({ timeout: 100 }).catch(() => ""));
    throw error;
  } finally {
    over();
  }
});

test("a suggested folder never joins what the person puts into the field", async ({ page }) => {
  const { work, stayput, over } = place();
  let release = () => {};
  const held = new Promise<void>((resolve) => {
    release = resolve;
  });
  let answers = 0;
  await page.routeWebSocket(/.*/, (socket) => {
    const server = socket.connectToServer();
    socket.onMessage((message) => server.send(message));
    server.onMessage((message) => {
      if (!String(message).includes('"folders"')) return socket.send(message);
      void held.then(() => {
        socket.send(message);
        answers += 1;
      });
    });
  });
  try {
    await page.goto(link(stayput("app", "--no-browser")));
    // One session, so that there is a folder to suggest.
    await page.getByRole("button", { name: "New session" }).click();
    await page.getByLabel("What to start").selectOption("terminal");
    await page.getByLabel(/^Folder/).fill(work);
    await page.getByRole("button", { name: /^Start/ }).click();
    await expect(page.getByRole("group", { name: /work|terminal|shell/i }).first()).toBeVisible();

    await page.getByRole("button", { name: "New session" }).click();
    const folder = page.getByLabel(/^Folder/);
    await folder.focus();
    release();
    await expect.poll(() => answers).toBeGreaterThan(1);
    await page.waitForTimeout(200);
    await page.keyboard.insertText(work);
    await expect(folder).toHaveValue(work);
  } finally {
    over();
  }
});

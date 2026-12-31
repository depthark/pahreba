// The window program with the real `pahreba`, a temporary home and a scripted model, on this computer.
//
//   cargo build -p pahreba-cli                      (after `bun run build`, so that it holds the app)
//   cargo build --manifest-path apps/window/Cargo.toml
//   bun apps/window/check/real.ts [full|keep-ipc|no-app|missing|bundle] [folder of pahreba]
//
// It shows a window for a short while and, on a session that waits, may post a notification.
// `no-app` needs a `pahreba` built without the app. `bundle` needs the bundle of README.md and shows
// that the `pahreba` inside it is found.
import { execFile, spawn, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { createServer, type Server } from "node:http";
import type { AddressInfo } from "node:net";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { promisify } from "node:util";

const mode = process.argv[2] ?? "full";
const root = join(import.meta.dirname, "../../..");
const pahrebaFolder = resolve(process.argv[3] ?? join(root, "target/debug"));
const built = join(root, "apps/window/target/debug");
const program = join(built, mode === "bundle" ? "bundle/macos/Pahreba.app/Contents/MacOS/pahreba-window" : "pahreba-window");

const temp = realpathSync(mkdtempSync(join(tmpdir(), "pahreba-window-")));
const [home, work, report] = [join(temp, "home"), join(temp, "work"), join(temp, "report.jsonl")];
mkdirSync(home);
mkdirSync(work);
writeFileSync(join(temp, "outside.txt"), "from outside\n");

/** A model that asks to read a file outside the folder, which needs an approval. */
function model(): Promise<Server> {
  const server = createServer((request, response) => {
    let body = "";
    request.on("data", (piece) => (body += piece));
    request.on("end", () => {
      if (request.url === "/v1/models") return response.end(JSON.stringify({ data: [{ id: "scripted", meta: { n_ctx: 8192 } }] }));
      if (request.url?.endsWith("/input_tokens")) return response.end(JSON.stringify({ input_tokens: body.length / 4 }));
      const call = { index: 0, id: "call1", type: "function", function: { name: "read", arguments: JSON.stringify({ path: join(temp, "outside.txt") }) } };
      const events = [
        { choices: [{ index: 0, delta: { tool_calls: [call] } }] },
        { choices: [{ index: 0, delta: {}, finish_reason: "tool_calls" }] },
        { choices: [], usage: { prompt_tokens: 10, completion_tokens: 5 } },
      ];
      response.setHeader("content-type", "text/event-stream");
      response.end(`${events.map((event) => `data: ${JSON.stringify(event)}\n\n`).join("")}data: [DONE]\n\n`);
    });
  });
  return new Promise((done) => server.listen(0, "127.0.0.1", () => done(server)));
}

const path = mode === "missing" || mode === "bundle" ? "/usr/bin:/bin" : `${pahrebaFolder}:/usr/bin:/bin`;
// CFFIXED_USER_HOME moves the folders of macOS itself (window state, WebKit) into the temporary home.
const env: Record<string, string> = { HOME: home, CFFIXED_USER_HOME: home, PATH: path, PAHREBA_LANG: "en", TMPDIR: tmpdir() };
const run = promisify(execFile);
const pahreba = async (...args: string[]) => (await run(join(pahrebaFolder, "pahreba"), args, { cwd: work, env, timeout: 30_000 })).stdout;

type Line = { step: string; value: any };
// The last line may still be written.
const lines = (): Line[] => (existsSync(report) ? readFileSync(report, "utf8").split("\n").slice(0, -1).filter(Boolean).map((l) => JSON.parse(l)) : []);

async function step(name: string, limit = 90_000): Promise<any> {
  const start = Date.now();
  while (Date.now() - start < limit) {
    const found = lines().find((line) => line.step === name);
    if (found) return found.value;
    await Bun.sleep(100);
  }
  throw new Error(`no step "${name}"; so far: ${readFileSync(report, "utf8")}\n${log}`);
}

function check(ok: boolean, what: string) {
  if (!ok) throw new Error(`failed: ${what}\n${existsSync(report) ? readFileSync(report, "utf8") : ""}\n${log}`);
  console.log(`ok: ${what}`);
}

/** A picture of our own window only, and only when screen recording is allowed already. */
function picture(pid: number, to: string) {
  const script = `import CoreGraphics
if !CGPreflightScreenCaptureAccess() { print("denied"); exit(0) }
let all = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
for w in all where (w["kCGWindowOwnerPID"] as? Int) == ${pid} && (w["kCGWindowLayer"] as? Int) == 0 { print(w["kCGWindowNumber"]!); break }`;
  const id = spawnSync("swift", ["-e", script], { encoding: "utf8", timeout: 60_000 }).stdout?.trim() ?? "";
  if (/^\d+$/.test(id)) spawnSync("screencapture", ["-x", "-o", `-l${id}`, to]);
  console.log(existsSync(to) ? `picture: ${to}` : `no picture (${id || "no window found"})`);
}

let log = "";
const server = await model();
const extra: Record<string, string> = { PAHREBA_WINDOW_CHECK: report };
if (mode === "keep-ipc") extra.PAHREBA_WINDOW_CHECK_KEEP_IPC = "1";
const first = spawn(program, [], { env: { ...env, ...extra }, stdio: ["ignore", "ignore", "pipe"] });
first.stderr.on("data", (piece) => (log += piece));
let exited: number | null | undefined;
first.on("exit", (code) => (exited = code));
const ended = async (limit: number) => {
  for (let i = 0; i < limit / 100 && exited === undefined; i++) await Bun.sleep(100);
  return exited;
};

try {
  if (mode === "no-app" || mode === "missing") {
    const shown = await step("problem");
    console.log(JSON.stringify(shown));
    check(shown.url === "pahreba-page://localhost/problem", "our own page is shown");
    check(shown.text.includes(mode === "missing" ? "was not found" : "built without the app"), "it says what to do");
    check((await ended(20_000)) === 0, "the window program ended");
  } else if (mode === "bundle") {
    const loaded = await step("loaded");
    check(loaded.connected === true, "the program inside the bundle is found and the page is connected");
  } else {
    const loaded = await step("loaded");
    check(loaded.connected === true, `the page is connected: ${loaded.url}`);
    check(!loaded.url.includes("pair="), "the code left the address");
    const devices = await pahreba("devices", "--json");
    check(devices.includes("browser on this computer"), "the gateway knows the device");
    const commands = await step("commands");
    console.log(JSON.stringify(commands));
    check(commands.handler === (mode === "keep-ipc"), "the message handler is there only when kept on purpose");
    check(!Object.values<string>(commands.answers).includes("ALLOWED"), "no command was allowed");
    check(commands.title === "Pahreba" && commands.visible === true, "no command had an effect");
    const navigation = await step("navigation");
    console.log(JSON.stringify(navigation.reached));
    // WebKit opens an idle connection ahead of a click on a link, before anything can refuse it. It
    // must carry nothing; a request would show as more than 0 bytes.
    const silent = (r: unknown) => r === false || r === "0 bytes: ";
    check(navigation.reached.length === 5 && navigation.reached.every(silent), "no request reached another address");
    check(navigation.text.includes("Connected to"), "the app is still in the window");
    const after = await step("after");
    check(after.url === loaded.url, "the address did not change");
    console.log(`would have asked the person about: ${JSON.stringify(after.asked)}`);
    const menus = await step("menus");
    check(!menus.formBefore && menus.formAfterNew, "New session in the menu opens the form");
    check(/approv|waiting/i.test(menus.textAfterWaiting), "a waiting entry opens the approvals");

    await step("ready");
    await pahreba("start", "read the file", "--name", "notes", "--port", String((server.address() as AddressInfo).port));
    const waiting = await step("waiting");
    check(waiting.seen && waiting.names.includes("notes"), "the program itself saw the session wait");
    check(log.includes("notifying"), "a notification was sent to the system");
    console.log(`painted: ${JSON.stringify(await step("painted"))}`);
    const approvals = await step("approvals");
    check(approvals.includes("notes"), "the approvals show the session");
    await Bun.sleep(1500);
    picture(first.pid ?? 0, process.env.PICTURE ?? join(temp, "../pahreba-window.png"));
    writeFileSync(join(temp, "report.go"), "");
    const closed = await step("closed");
    check(closed.visible === false, "closing hid the window");
    check(exited === undefined, "the program still runs");
    const listed = await pahreba("sessions");
    console.log(listed.trim());
    const waits = /notes: needs your decision/;
    check(waits.test(listed), "the session still waits");

    const second = spawn(program, [], { env, stdio: "ignore" });
    const code = await new Promise((done) => {
      const limit = setTimeout(() => second.kill(), 20_000);
      second.on("exit", (code) => (clearTimeout(limit), done(code)));
    });
    check(code === 0, "a second start ends by itself");
    check((await step("second")).visible === true, "and the window that exists is shown");
    check((await ended(20_000)) === 0, "Quit ended the window program");
    check(waits.test(await pahreba("sessions")), "the session outlived the window program");
    check((await pahreba("devices")).includes("browser"), "the gateway files are still there");
    const window = JSON.parse(readFileSync(join(home, ".pahreba/gateway/window.json"), "utf8"));
    check((await fetch(`http://${window.address}/health`)).ok, "the gateway still answers");
    check(!log.includes("pair="), "the log holds no link");
    console.log(`size at start: ${JSON.stringify(await step("size"))}`);
    const saved = spawnSync("find", [home, "-name", ".window-state.json"], { encoding: "utf8" }).stdout.trim();
    check(saved !== "", `size and place were saved: ${saved ? readFileSync(saved, "utf8") : ""}`);

    rmSync(report);
    const third = spawn(program, [], { env: { ...env, ...extra }, stdio: "ignore" });
    const size = await step("size").finally(() => third.kill("SIGKILL"));
    const { width, height } = JSON.parse(readFileSync(saved, "utf8")).main;
    check(size[0] === width && size[1] >= height && size[1] < height + 80, `the size came back: ${size}`);
  }
  console.log(`--- log of the window program\n${log}`);
} finally {
  first.kill("SIGKILL");
  if (mode !== "missing") {
    await pahreba("end", "notes").catch(() => {});
    await pahreba("stop").catch(() => {});
    await pahreba("app", "--close").catch(() => {});
  }
  server.close();
  rmSync(temp, { recursive: true, force: true });
}

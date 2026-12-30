import { afterEach, describe, expect, test } from "bun:test";
import { startFake } from "../fake/gateway.ts";
import { Client, type ClientOptions, type Snapshot } from "../src/index.ts";

const open: { client: Client; stop: () => Promise<void> }[] = [];

afterEach(async () => {
  for (const { client, stop } of open.splice(0)) {
    client.close();
    await stop();
  }
});

/** Waits for a condition, told by the store, with a time limit. */
function until(client: Client, done: (s: Snapshot) => boolean): Promise<Snapshot> {
  return new Promise((resolve, reject) => {
    let off = () => {};
    const timer = setTimeout(() => {
      off();
      reject(new Error(`not reached: ${JSON.stringify(client.getSnapshot().status)}`));
    }, 3000);
    const look = () => {
      if (!done(client.getSnapshot())) return;
      clearTimeout(timer);
      off();
      resolve(client.getSnapshot());
    };
    off = client.subscribe(look);
    look();
  });
}

function setup(fake = startFake({ stepMs: 1 }), options: Partial<ClientOptions> = {}) {
  const client = new Client({ url: fake.url, firstDelayMs: 5, maxDelayMs: 40, ...options });
  open.push({ client, stop: fake.stop });
  return { client, fake };
}

const seqs = (s: Snapshot, id: string) => s.data.get(id)?.events.map((e) => e.seq) ?? [];
const isOpen = (s: Snapshot) => s.status.kind === "open" && s.sessions.length > 0;

describe("entering", () => {
  test("a good token brings the list and follows waiting sessions", async () => {
    const { client } = setup();
    client.enter("demo");
    const s = await until(client, (s) => (s.data.get("s1")?.asks.size ?? 0) === 1);
    expect(s.sessions.map((x) => x.id)).toContain("s4");
    expect(s.status).toEqual({ kind: "open", right: "approve", computer: "demo-computer" });
  });

  test("a wrong token is a final state", async () => {
    const { client, fake } = setup();
    client.enter("wrong");
    await until(client, (s) => s.status.kind === "not_paired");
    await Bun.sleep(30); // longer than the first delay: nothing may try again
    expect(fake.received.length).toBe(1);
  });

  test("another version is a clear final state", async () => {
    const { client } = setup(startFake({ version: 99 }));
    client.enter("demo");
    await until(client, (s) => s.status.kind === "other_version");
    expect(client.send("s1", { type: "stop" })).toBe(false);
  });
});

describe("dropped connections", () => {
  test("after reconnect nothing is lost and nothing is doubled", async () => {
    const { client, fake } = setup();
    client.enter("demo");
    await until(client, isOpen);
    client.attach("s2");
    await until(client, (s) => seqs(s, "s2").length === 6);

    fake.drop();
    fake.emit("s2", { type: "said", text: "while away" });
    await until(client, (s) => s.status.kind === "waiting");
    await until(client, (s) => seqs(s, "s2").length === 7);
    expect(seqs(client.getSnapshot(), "s2")).toEqual([1, 2, 3, 4, 5, 6, 7]);
    expect(fake.received).toContainEqual({ type: "attach", session: "s2", after: 6 });
  });

  test("an answer given elsewhere while away closes the question", async () => {
    const { client, fake } = setup();
    client.enter("demo");
    await until(client, (s) => s.data.get("s1")?.asks.size === 1);
    fake.drop();
    fake.emit("s1", { type: "answered", ask: 1, answer: "refused" });
    await until(client, (s) => s.status.kind === "waiting");
    await until(client, (s) => s.status.kind === "open" && s.data.get("s1")?.asks.size === 0);
  });

  test("waits grow up to the limit and nothing is queued meanwhile", async () => {
    const fake = startFake();
    const { client } = setup(fake);
    await fake.stop();
    const delays: number[] = [];
    client.subscribe(() => {
      const { status } = client.getSnapshot();
      if (status.kind === "waiting") delays.push(status.delayMs);
    });
    client.enter("demo");
    await until(client, () => delays.length >= 5);
    expect(delays.slice(0, 5)).toEqual([5, 10, 20, 40, 40]);
    expect(client.send("s1", { type: "answer", ask: 1, answer: "approved" })).toBe(false);
    await expect(client.ask({ query: "folders" })).rejects.toThrow("not connected");
  });
});

describe("requests and messages", () => {
  test("a start gets its reply", async () => {
    const { client } = setup();
    client.enter("demo");
    await until(client, isOpen);
    const reply = await client.start({ what: { kind: "task", text: "tidy", model: null }, folder: "/w", name: null, worktree: true });
    expect(reply.result).toBe("started");
    await until(client, (s) => s.sessions.some((x) => x.name === "tidy"));
  });

  test("replayed history is not news, live events are", async () => {
    const { client, fake } = setup();
    const news: string[] = [];
    client.onLive((_, event) => news.push(event.type));
    client.enter("demo");
    await until(client, isOpen);
    client.attach("s2");
    await until(client, (s) => seqs(s, "s2").length === 6);
    expect(news).toEqual([]);
    fake.emit("s2", { type: "said", text: "new" });
    await until(client, (s) => seqs(s, "s2").length === 7);
    expect(news).toEqual(["said"]);
  });

  test("terminal output reaches a view that opens later, once", async () => {
    const { client, fake } = setup();
    client.enter("demo");
    await until(client, isOpen);
    client.attach("s4");
    fake.emit("s4", { type: "output", data: btoa("hello") });
    await client.ask({ query: "folders" });
    let text = "";
    client.terminal("s4").subscribe((chunk) => (text += new TextDecoder().decode(chunk.bytes)));
    expect(text.match(/README\.md/g)?.length).toBe(1);
  });

  test("a message that is not the protocol drops the connection", async () => {
    let tries = 0;
    const server = Bun.serve({
      hostname: "127.0.0.1",
      port: 0,
      fetch: (request, server) => (server.upgrade(request, { data: undefined }) ? undefined : new Response()),
      websocket: { message: (socket) => {
        tries++;
        socket.send('{"type":"welcome"}');
      } },
    });
    const client = new Client({ url: `ws://127.0.0.1:${server.port}`, firstDelayMs: 5 });
    open.push({ client, stop: () => server.stop(true) });
    client.enter("demo");
    await until(client, (s) => s.status.kind === "waiting" && tries > 0);
  });
});

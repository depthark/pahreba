// A fake gateway for development and tests. It holds no real work and runs nothing.

import { existsSync, statSync } from "node:fs";
import { join, normalize } from "node:path";
import type { Answer, FromGateway, Query, Reply, Right, SessionEvent, SessionInfo, SessionState, ToGateway, ToSession } from "@stayput/protocol";
import { GATEWAY, PROTOCOL } from "@stayput/protocol";
import type { ServerWebSocket } from "bun";
import { diff, info, runQuestion, type Seed, seeds, sendQuestion, target } from "./seed.ts";

export type FakeOptions = {
  port?: number;
  token?: string;
  right?: Right;
  version?: number;
  /** Pause between scripted steps. */
  stepMs?: number;
  /** Folder of the built app, served next to the socket. */
  web?: string;
  /** Adds `/__test/reset` for browser tests. */
  testControls?: boolean;
};

type Socket = ServerWebSocket<{ entered: boolean; attached: Set<string> }>;
type Saved = { seq: number; at_ms: number; event: SessionEvent };
type Fake = { info: SessionInfo; log: Saved[]; screen: string };

const PROMPT = "demo@shop:~$ ";

export function startFake(options: FakeOptions = {}) {
  const token = options.token ?? "demo";
  const sessions = new Map<string, Fake>();
  const sockets = new Set<Socket>();
  const timers = new Set<ReturnType<typeof setTimeout>>();
  /** Everything clients have sent, for tests. */
  const received: ToGateway[] = [];
  let clock = Date.now();
  let count = 100;

  const now = () => (clock = Math.max(clock + 1, Date.now()));
  const send = (socket: Socket, message: FromGateway) => socket.send(JSON.stringify(message));
  const encode = (text: string) => Buffer.from(text).toString("base64");

  function add(seed: Seed): Fake {
    const fake: Fake = { info: seed.info, log: [], screen: seed.info.kind === "terminal" ? `${PROMPT}ls\r\nREADME.md  src  test\r\n${PROMPT}` : "" };
    for (const event of seed.events) fake.log.push({ seq: fake.log.length + 1, at_ms: now(), event });
    fake.info.changed_ms = now();
    sessions.set(fake.info.id, fake);
    return fake;
  }

  function reset() {
    for (const timer of timers) clearTimeout(timer);
    timers.clear();
    sessions.clear();
    received.length = 0;
    for (const seed of seeds()) add(seed);
  }

  function list() {
    const message: FromGateway = { type: "sessions", sessions: [...sessions.values()].map((s) => s.info) };
    for (const socket of sockets) if (socket.data.entered) send(socket, message);
  }

  function toAttached(id: string, seq: number | null, at_ms: number, event: SessionEvent) {
    const message: FromGateway = { type: "from", session: id, message: { type: "event", seq, at_ms, event } };
    for (const socket of sockets) if (socket.data.attached.has(id)) send(socket, message);
  }

  function emit(id: string, event: SessionEvent) {
    const fake = sessions.get(id);
    if (!fake) return;
    const at = now();
    if (event.type === "output") {
      fake.screen += Buffer.from(event.data, "base64").toString();
      return toAttached(id, null, at, event);
    }
    const seq = fake.log.length + 1;
    fake.log.push({ seq, at_ms: at, event });
    fake.info.changed_ms = at;
    if (event.type === "state") fake.info.state = event.state;
    toAttached(id, seq, at, event);
    if (event.type === "state" || event.type === "renamed" || event.type === "ended") list();
  }

  const state = (id: string, value: SessionState) => emit(id, { type: "state", state: value });

  function script(id: string, steps: (() => void)[]) {
    const [first, ...rest] = steps;
    if (!first) return;
    const timer = setTimeout(() => {
      timers.delete(timer);
      first();
      script(id, rest);
    }, options.stepMs ?? 20);
    timers.add(timer);
  }

  /** "send" in the text asks to send, "run" asks to run; anything else just answers. */
  function work(id: string, text: string) {
    const read = { effect: "read", target: target("src/price.ts") } as const;
    const question = /send/i.test(text) ? sendQuestion : /run/i.test(text) ? runQuestion : null;
    const ask = ++count;
    script(id, [
      () => state(id, "working"),
      () => emit(id, { type: "task", event: { type: "text", text: "I will look at the files. " } }),
      () => emit(id, { type: "task", event: { type: "tool_started", effect: read } }),
      () => emit(id, { type: "task", event: { type: "tool_finished", effect: read, ok: true } }),
      ...(question
        ? [() => emit(id, { type: "ask", ask, question }), () => state(id, "blocked")]
        : [() => emit(id, { type: "task", event: { type: "text", text: "Done. Nothing else needs your decision." } }), () => state(id, "idle")]),
    ]);
  }

  function answered(id: string, ask: number, answer: Answer) {
    const fake = sessions.get(id);
    const open = fake?.log.some((s) => s.event.type === "ask" && s.event.ask === ask) && !fake.log.some((s) => s.event.type === "answered" && s.event.ask === ask);
    if (!open) return false;
    emit(id, { type: "answered", ask, answer });
    state(id, "working");
    const text = answer === "approved" ? "Thank you, I did it." : "I did not do it.";
    script(id, [() => emit(id, { type: "task", event: { type: "text", text } }), () => state(id, "idle")]);
    return true;
  }

  function toSession(socket: Socket, id: string, message: ToSession) {
    const fake = sessions.get(id);
    if (!fake) return send(socket, { type: "closed", why: "no_session" });
    const refuse = () => send(socket, { type: "from", session: id, message: { type: "refused", why: "not_open" } });
    switch (message.type) {
      case "say":
        emit(id, { type: "said", text: message.text });
        if (message.when === "now") work(id, message.text);
        return;
      case "answer":
        if (!answered(id, message.ask, message.answer)) refuse();
        return;
      case "type": {
        const keys = Buffer.from(message.data, "base64").toString();
        const shown = keys === "\r" ? `\r\n${PROMPT}` : keys;
        return emit(id, { type: "output", data: encode(shown) });
      }
      case "rename":
        fake.info.name = message.name;
        return emit(id, { type: "renamed", name: message.name });
      case "stop":
        emit(id, { type: "ended", exit: "interrupted" });
        fake.info.exit = "interrupted";
        return state(id, "done");
    }
  }

  function start(message: Extract<ToGateway, { type: "start" }>): Reply {
    if (!message.folder.startsWith("/")) return { result: "failed", code: "bad_folder", detail: message.folder };
    const id = `s${++count}`;
    const { what } = message;
    const kind =
      what.kind === "guest"
        ? ({ kind: "guest", agent: what.agent, sandboxed: true } as const)
        : ({ kind: what.kind } as const);
    const text = what.kind === "terminal" ? null : what.text;
    const name = message.name ?? text?.slice(0, 40) ?? "Shell";
    add({ info: info(id, name, kind, { folder: message.folder, branch: message.worktree ? `stayput/${id}` : null, model: what.kind === "task" ? what.model : null }), events: [] });
    list();
    if (text) {
      emit(id, { type: "said", text });
      work(id, text);
    }
    return { result: "started", session: id };
  }

  function answer(query: Query): Reply {
    switch (query.query) {
      case "changes":
        return { result: "changes", diff, cut: false };
      case "folders":
        return { result: "folders", folders: ["/home/demo/shop", "/home/demo/notes"] };
      case "tree":
        return { result: "tree", entries: [{ name: "src", folder: true }, { name: "README.md", folder: false }] };
      case "file":
        return { result: "file", text: "# Shop\n", bytes: 7, cut: false };
    }
  }

  function attach(socket: Socket, id: string, after: number | null) {
    const fake = sessions.get(id);
    if (!fake) return;
    socket.data.attached.add(id);
    send(socket, { type: "from", session: id, message: { type: "welcome", v: PROTOCOL, info: fake.info } });
    for (const saved of fake.log) {
      if (saved.seq > (after ?? 0)) send(socket, { type: "from", session: id, message: { type: "event", ...saved } });
    }
    if (fake.info.kind === "terminal") {
      const event: SessionEvent = { type: "screen", cols: 80, rows: 24, data: encode(fake.screen) };
      send(socket, { type: "from", session: id, message: { type: "event", seq: null, at_ms: now(), event } });
    }
    send(socket, { type: "from", session: id, message: { type: "current" } });
  }

  function receive(socket: Socket, message: ToGateway) {
    received.push(message);
    if (!socket.data.entered) {
      const why = message.type !== "enter" || message.token !== token ? "not_paired" : message.v !== GATEWAY ? "other_version" : null;
      if (why) {
        send(socket, { type: "closed", why });
        return socket.close();
      }
      socket.data.entered = true;
      send(socket, { type: "welcome", v: options.version ?? GATEWAY, right: options.right ?? "approve", computer: "demo-computer" });
      return send(socket, { type: "sessions", sessions: [...sessions.values()].map((s) => s.info) });
    }
    switch (message.type) {
      case "attach":
        return attach(socket, message.session, message.after);
      case "detach":
        socket.data.attached.delete(message.session);
        return;
      case "send":
        return toSession(socket, message.session, message.message);
      case "start":
        return send(socket, { type: "reply", request: message.request, reply: start(message) });
      case "ask":
        return send(socket, { type: "reply", request: message.request, reply: answer(message.query) });
    }
  }

  function file(path: string): Response {
    const name = normalize(path).replace(/^\/+/, "") || "index.html";
    const full = join(options.web ?? "", name);
    const found = options.web && !name.startsWith("..") && existsSync(full) && statSync(full).isFile();
    return found ? new Response(Bun.file(full)) : new Response("not found", { status: 404 });
  }

  reset();
  const server = Bun.serve<Socket["data"]>({
    hostname: "127.0.0.1",
    port: options.port ?? 0,
    fetch(request, server) {
      const path = new URL(request.url).pathname;
      if (path === "/v1") {
        return server.upgrade(request, { data: { entered: false, attached: new Set<string>() } }) ? undefined : new Response(null, { status: 400 });
      }
      if (path === "/pair" && request.method === "POST") {
        // The code of the fake is its token.
        return request.json().then((body) => (body.code === token ? Response.json({ token, right: options.right ?? "approve" }) : new Response(null, { status: 403 })));
      }
      if (options.testControls && path === "/__test/reset" && request.method === "POST") {
        reset();
        for (const socket of sockets) socket.close();
        return new Response("ok");
      }
      return file(path);
    },
    websocket: {
      open: (socket) => void sockets.add(socket),
      close: (socket) => void sockets.delete(socket),
      message: (socket, data) => {
        receive(socket, JSON.parse(String(data)) as ToGateway);
      },
    },
  });

  return {
    url: `ws://127.0.0.1:${server.port}/v1`,
    port: server.port,
    received,
    emit,
    sessions,
    /** Cuts every connection, as a network would. */
    drop() {
      for (const socket of sockets) socket.terminate();
      sockets.clear();
    },
    async stop() {
      for (const timer of timers) clearTimeout(timer);
      await server.stop(true);
    },
  };
}

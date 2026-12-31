import type { FromGateway, FromSession, Query, Reply, Right, SessionEvent, SessionInfo, Start, ToGateway, ToSession } from "@pahreba/protocol";
import { GATEWAY } from "@pahreba/protocol";
import { parse } from "./parse.ts";
import { apply, dropStaleAsks, emptySession, type SessionData, welcomed } from "./store.ts";
import { fromBase64, TerminalFeed } from "./terminal.ts";

export type Status =
  | { kind: "off" }
  | { kind: "connecting" }
  | { kind: "open"; right: Right; computer: string }
  /** The connection was lost; the next try is after `delayMs`. */
  | { kind: "waiting"; delayMs: number }
  /** These two do not try again: a new token or a new program is needed. */
  | { kind: "not_paired" }
  | { kind: "other_version" };

export type Snapshot = {
  status: Status;
  sessions: readonly SessionInfo[];
  data: ReadonlyMap<string, SessionData>;
};

export type StartRequest = { what: Start; folder: string; name: string | null; worktree: boolean };

type Pending = { resolve: (reply: Reply) => void; reject: (error: Error) => void; timer: ReturnType<typeof setTimeout> };

export type ClientOptions = {
  url: string;
  firstDelayMs?: number;
  maxDelayMs?: number;
  replyTimeoutMs?: number;
};

export class Client {
  private snapshot: Snapshot = { status: { kind: "off" }, sessions: [], data: new Map() };
  private socket: WebSocket | null = null;
  private token = "";
  private delay: number;
  private retry: ReturnType<typeof setTimeout> | null = null;
  private notifying = false;
  private nextRequest = 1;
  private readonly pending = new Map<number, Pending>();
  private readonly attached = new Set<string>();
  private readonly listeners = new Set<() => void>();
  private readonly liveListeners = new Set<(session: string, event: SessionEvent) => void>();
  private readonly feeds = new Map<string, TerminalFeed>();
  // Sessions whose history has been received; what they send from then on is news.
  private readonly current = new Set<string>();

  constructor(private readonly options: ClientOptions) {
    this.delay = options.firstDelayMs ?? 500;
  }

  readonly getSnapshot = (): Snapshot => this.snapshot;

  readonly subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  /** Events that happen now, not replayed history. For announcements. */
  onLive(listener: (session: string, event: SessionEvent) => void): () => void {
    this.liveListeners.add(listener);
    return () => this.liveListeners.delete(listener);
  }

  terminal(session: string): TerminalFeed {
    let feed = this.feeds.get(session);
    if (!feed) {
      feed = new TerminalFeed();
      this.feeds.set(session, feed);
    }
    return feed;
  }

  enter(token: string): void {
    this.close();
    this.token = token;
    this.open();
  }

  close(): void {
    if (this.retry) clearTimeout(this.retry);
    this.retry = null;
    this.drop();
    this.attached.clear();
    this.feeds.clear();
    this.current.clear();
    this.set({ status: { kind: "off" }, sessions: [], data: new Map() });
  }

  /** Try again without waiting, for example when the device is back online. */
  retryNow(): void {
    if (this.snapshot.status.kind !== "waiting") return;
    if (this.retry) clearTimeout(this.retry);
    this.open();
  }

  attach(session: string): void {
    if (this.attached.has(session)) return;
    this.attached.add(session);
    this.sendAttach(session);
  }

  /** `false` when it could not be sent. Nothing is kept for later: an old answer must not arrive by surprise. */
  send(session: string, message: ToSession): boolean {
    return this.write({ type: "send", session, message });
  }

  start(request: StartRequest): Promise<Reply> {
    return this.call((id) => ({ type: "start", request: id, ...request }));
  }

  ask(query: Query): Promise<Reply> {
    return this.call((id) => ({ type: "ask", request: id, query }));
  }

  private call(message: (request: number) => ToGateway): Promise<Reply> {
    const id = this.nextRequest++;
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        this.pending.delete(id);
        reject(new Error("timeout"));
      }, this.options.replyTimeoutMs ?? 30_000);
      this.pending.set(id, { resolve, reject, timer });
      if (!this.write(message(id))) this.settle(id)?.reject(new Error("not connected"));
    });
  }

  private settle(id: number): Pending | undefined {
    const pending = this.pending.get(id);
    if (!pending) return undefined;
    clearTimeout(pending.timer);
    this.pending.delete(id);
    return pending;
  }

  private write(message: ToGateway): boolean {
    if (this.snapshot.status.kind !== "open" || this.socket?.readyState !== WebSocket.OPEN) return false;
    this.socket.send(JSON.stringify(message));
    return true;
  }

  private sendAttach(session: string): void {
    this.write({ type: "attach", session, after: this.snapshot.data.get(session)?.lastSeq ?? null });
  }

  private open(): void {
    this.retry = null;
    this.set({ status: { kind: "connecting" } });
    const socket = new WebSocket(this.options.url);
    this.socket = socket;
    socket.onopen = () => socket.send(JSON.stringify({ type: "enter", v: GATEWAY, token: this.token } satisfies ToGateway));
    socket.onmessage = (event) => {
      if (socket !== this.socket) return;
      const message = parse(event.data);
      if (message) this.receive(message);
      else this.lost();
    };
    socket.onclose = () => {
      if (socket === this.socket) this.lost();
    };
  }

  private drop(): void {
    const socket = this.socket;
    this.socket = null;
    socket?.close();
    for (const id of [...this.pending.keys()]) this.settle(id)?.reject(new Error("connection lost"));
  }

  private lost(): void {
    this.drop();
    const delayMs = this.delay;
    this.delay = Math.min(delayMs * 2, this.options.maxDelayMs ?? 15_000);
    this.set({ status: { kind: "waiting", delayMs } });
    this.retry = setTimeout(() => this.open(), delayMs);
  }

  private end(kind: "not_paired" | "other_version"): void {
    this.drop();
    this.set({ status: { kind } });
  }

  private receive(message: FromGateway): void {
    switch (message.type) {
      case "welcome":
        this.welcome(message);
        break;
      case "closed":
        if (message.why === "not_paired" || message.why === "other_version") this.end(message.why);
        else this.lost();
        break;
      case "sessions":
        this.receiveSessions(message.sessions);
        break;
      case "from":
        this.receiveFrom(message.session, message.message);
        break;
      case "reply":
        this.settle(message.request)?.resolve(message.reply);
    }
  }

  private welcome(message: Extract<FromGateway, { type: "welcome" }>): void {
    if (message.v !== GATEWAY) {
      this.end("other_version");
      return;
    }
    this.delay = this.options.firstDelayMs ?? 500;
    this.set({ status: { kind: "open", right: message.right, computer: message.computer } });
    for (const session of this.attached) this.sendAttach(session);
  }

  private receiveSessions(sessions: SessionInfo[]): void {
    const data = new Map<string, SessionData>();
    for (const info of sessions) {
      const known = this.snapshot.data.get(info.id);
      if (known) data.set(info.id, dropStaleAsks(known, info));
    }
    for (const id of this.attached) {
      if (!sessions.some((info) => info.id === id)) this.attached.delete(id);
    }
    this.set({ sessions, data });
    // The list of approvals covers all sessions, so every waiting one is followed.
    for (const info of sessions) if (info.state === "blocked") this.attach(info.id);
  }

  private receiveFrom(session: string, message: FromSession): void {
    const data = this.snapshot.data.get(session) ?? emptySession(session);
    if (message.type === "welcome") {
      this.current.delete(session);
      this.put(welcomed(data, message.v));
      return;
    }
    if (message.type === "current") {
      this.current.add(session);
      return;
    }
    if (message.type === "refused") {
      this.put({ ...data, refused: message.why, otherVersion: data.otherVersion || message.why === "other_version" });
      if (message.why === "too_slow") this.sendAttach(session);
      return;
    }
    if (data.otherVersion) return;
    const { event } = message;
    if (event.type === "output" || event.type === "screen") {
      const screen = event.type === "screen" ? { cols: event.cols, rows: event.rows } : null;
      this.terminal(session).push({ screen, bytes: fromBase64(event.data) });
      return;
    }
    const next = apply(data, message);
    if (!next) return;
    this.put(next);
    if (this.current.has(session)) {
      for (const listener of this.liveListeners) listener(session, event);
    }
  }

  private put(session: SessionData): void {
    const data = new Map(this.snapshot.data).set(session.id, session);
    this.set({ data });
  }

  private set(change: Partial<Snapshot>): void {
    this.snapshot = { ...this.snapshot, ...change };
    // A replay brings hundreds of events at once; views are told once per turn.
    if (this.notifying) return;
    this.notifying = true;
    queueMicrotask(() => {
      this.notifying = false;
      for (const listener of this.listeners) listener();
    });
  }
}

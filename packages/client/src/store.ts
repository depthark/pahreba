import type { FromSession, Question, Refusal, SessionEvent, SessionInfo } from "@pahreba/protocol";
import { PROTOCOL } from "@pahreba/protocol";

export type Stored = { seq: number; at_ms: number; event: SessionEvent };

export type SessionData = {
  id: string;
  /** Saved events in order. The array only grows; a new `SessionData` object says it changed. */
  events: readonly Stored[];
  /** Highest saved number seen, sent as `after` so that nothing is lost or doubled. */
  lastSeq: number | null;
  /** Questions nobody has answered yet, by their number. */
  asks: ReadonlyMap<number, Question>;
  otherVersion: boolean;
  refused: Refusal | null;
};

export const emptySession = (id: string): SessionData => ({
  id,
  events: [],
  lastSeq: null,
  asks: new Map(),
  otherVersion: false,
  refused: null,
});

type EventMessage = Extract<FromSession, { type: "event" }>;

function withAsks(data: SessionData, event: SessionEvent): ReadonlyMap<number, Question> {
  if (event.type === "ask") return new Map(data.asks).set(event.ask, event.question);
  if (event.type === "answered") {
    const asks = new Map(data.asks);
    asks.delete(event.ask);
    return asks;
  }
  // A question of work that has ended can never be answered.
  return event.type === "ended" ? new Map() : data.asks;
}

/** The new data, or `null` when this saved event was already seen. */
export function apply(data: SessionData, message: EventMessage): SessionData | null {
  const { seq, at_ms, event } = message;
  if (seq === null) return data;
  if (data.lastSeq !== null && seq <= data.lastSeq) return null;
  (data.events as Stored[]).push({ seq, at_ms, event });
  return { ...data, lastSeq: seq, asks: withAsks(data, event), refused: null };
}

export function welcomed(data: SessionData, version: number): SessionData {
  return { ...data, otherVersion: version !== PROTOCOL };
}

/** Sessions without a process cannot wait for an answer. */
export function dropStaleAsks(data: SessionData, info: SessionInfo): SessionData {
  const live = info.state === "idle" || info.state === "working" || info.state === "blocked";
  return live || data.asks.size === 0 ? data : { ...data, asks: new Map() };
}

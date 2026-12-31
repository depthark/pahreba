import type { FromGateway } from "@pahreba/protocol";

type Loose = Record<string, unknown>;

const isObject = (value: unknown): value is Loose => typeof value === "object" && value !== null;

const shapes: Record<FromGateway["type"], (message: Loose) => boolean> = {
  welcome: (m) => typeof m.v === "number" && ["read", "work", "approve"].includes(m.right as string),
  sessions: (m) =>
    Array.isArray(m.sessions) && m.sessions.every((s) => isObject(s) && typeof s.id === "string" && typeof s.name === "string"),
  from: (m) => typeof m.session === "string" && isObject(m.message) && typeof m.message.type === "string",
  reply: (m) => typeof m.request === "number" && isObject(m.reply) && typeof m.reply.result === "string",
  closed: (m) => typeof m.why === "string",
};

/** `null` for anything that is not a message of this protocol; the caller then drops the connection. */
export function parse(data: unknown): FromGateway | null {
  if (typeof data !== "string") return null;
  try {
    const message: unknown = JSON.parse(data);
    if (!isObject(message) || typeof message.type !== "string" || !Object.hasOwn(shapes, message.type)) return null;
    return shapes[message.type as FromGateway["type"]](message) ? (message as FromGateway) : null;
  } catch {
    return null;
  }
}

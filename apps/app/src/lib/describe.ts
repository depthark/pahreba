import type { Effect, Failure, Notice, Question } from "@stayput/protocol";
import { oneLine } from "@stayput/ui";
import type { Key, Translate } from "../texts/index.ts";

/** What the effect touches, as written by the Guard. Foreign bytes are made visible. */
export function where(effect: Effect): string {
  switch (effect.effect) {
    case "read":
    case "search":
    case "edit":
      // The name that was asked for, and the real one when a link makes them differ.
      return effect.target.asked ? `${oneLine(effect.target.asked)} \u2192 ${oneLine(effect.target.shown)}` : oneLine(effect.target.shown);
    case "run":
      return oneLine(effect.command);
    case "fetch":
      return oneLine(effect.url);
    case "send":
      return oneLine(effect.to);
    case "start_guest":
      return oneLine(effect.program);
    case "unknown":
      return oneLine(effect.tool);
    default:
      // A newer gateway: show what it sent instead of nothing.
      return oneLine(JSON.stringify(effect));
  }
}

/** The name of an MCP server, when that is what a start is about. */
export function mcpServer(effect: Effect): string | null {
  return effect.effect === "start_guest" && effect.agent.startsWith("mcp:") ? oneLine(effect.agent.slice(4)) : null;
}

export function sentence(effect: Effect, t: Translate): string {
  const server = mcpServer(effect);
  if (server !== null) return t("effect.start_mcp", { what: server });
  const counts: Record<string, number> = effect.effect === "edit" ? { added: effect.added, removed: effect.removed } : effect.effect === "send" ? { bytes: effect.bytes } : {};
  return t(`effect.${effect.effect}`, { ...counts, what: effect.effect === "start_guest" ? oneLine(effect.agent) : where(effect) });
}

export function asked(question: Question, t: Translate): string {
  return question.from === "guest" ? oneLine(question.title) : sentence(question.request.effect, t);
}

/** The word on the button. What cannot be undone is named. */
export function allowKey(question: Question): Key {
  if (question.from === "guest") return "ask.do.guest";
  const { effect, reversible } = question.request;
  if (reversible) return "ask.allow";
  if (mcpServer(effect) !== null) return "ask.do.start_mcp";
  return effect.effect === "read" || effect.effect === "search" ? "ask.allow" : `ask.do.${effect.effect}`;
}

export function notice(value: Notice, t: Translate): string {
  const files = "files" in value ? value.files.map(oneLine).join(", ") : "";
  const params: Record<string, string | number> = { files };
  if ("provider" in value) params.provider = oneLine(value.provider);
  if ("file" in value) params.file = oneLine(value.file);
  if (value.code === "reverted" && value.kept_in) return `${t("notice.reverted", params)}. ${t("notice.kept", { folder: oneLine(value.kept_in) })}`;
  // `count` picks the plural form.
  if ("total" in value) params.total = params.count = value.total;
  return t(`notice.${value.code}`, params);
}

export function failure(value: Failure, t: Translate): string {
  return t("failure.text", { code: value.code === "other" ? oneLine(value.detail) : value.code.replaceAll("_", " ") });
}

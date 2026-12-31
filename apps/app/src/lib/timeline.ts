import type { Stored } from "@pahreba/client";
import type { Answer, DenyReason, Effect, Exit, Failure, Notice, Question } from "@pahreba/protocol";

export type StepState = "running" | "done" | "failed" | "denied";
export type Step = { id: string; state: StepState; effect?: Effect; title?: string; output?: string | null; why?: DenyReason };

export type Item = { key: number } & (
  | { kind: "said"; text: string }
  | { kind: "answer"; text: string; thought: boolean }
  | { kind: "steps"; steps: Step[] }
  | { kind: "pahreba"; text: string; error: boolean }
  | { kind: "notice"; notice: Notice }
  | { kind: "failure"; failure: Failure }
  | { kind: "decided"; question: Question; answer: Answer }
  | { kind: "ended"; exit: Exit }
);

/** Events folded for reading: text pieces become one message, steps in a row become one group. */
export function timeline(events: readonly Stored[]): Item[] {
  const items: Item[] = [];
  const questions = new Map<number, Question>();
  const open = new Map<string, Step>();

  const step = (key: number, value: Step) => {
    const last = items[items.length - 1];
    if (last?.kind === "steps") last.steps.push(value);
    else items.push({ key, kind: "steps", steps: [value] });
    if (value.state === "running") open.set(value.id, value);
  };
  const finish = (key: number, id: string, value: Step) => {
    const running = open.get(id);
    if (!running) return step(key, value);
    Object.assign(running, value);
    open.delete(id);
  };
  const text = (key: number, piece: string, thought: boolean) => {
    const last = items[items.length - 1];
    if (last?.kind === "answer" && last.thought === thought) last.text += piece;
    else items.push({ key, kind: "answer", text: piece, thought });
  };

  for (const { seq: key, event } of events) {
    switch (event.type) {
      case "said":
        items.push({ key, kind: "said", text: event.text });
        break;
      case "pahreba":
        items.push({ key, kind: "pahreba", text: event.text, error: event.error });
        break;
      case "guest_text":
        text(key, event.text, event.thought);
        break;
      case "guest_tool": {
        const value: Step = { id: event.id, title: event.title, output: event.output, state: event.step === "started" ? "running" : event.step };
        if (event.step === "started") step(key, value);
        else finish(key, event.id, value);
        break;
      }
      case "task": {
        const inner = event.event;
        if (inner.type === "text") text(key, inner.text, false);
        else if (inner.type === "tool_started") step(key, { id: JSON.stringify(inner.effect), effect: inner.effect, state: "running" });
        else if (inner.type === "tool_finished") {
          const id = JSON.stringify(inner.effect);
          finish(key, id, { id, effect: inner.effect, state: inner.ok ? "done" : "failed" });
        } else if (inner.type === "denied") {
          const id = JSON.stringify(inner.effect);
          finish(key, id, { id, effect: inner.effect, state: "denied", why: inner.reason });
        } else if (inner.type === "notice") items.push({ key, kind: "notice", notice: inner.notice });
        else if (inner.type === "error") items.push({ key, kind: "failure", failure: inner.failure });
        break;
      }
      case "ask":
        questions.set(event.ask, event.question);
        break;
      case "answered": {
        const question = questions.get(event.ask);
        if (question) items.push({ key, kind: "decided", question, answer: event.answer });
        break;
      }
      case "ended":
        items.push({ key, kind: "ended", exit: event.exit });
        break;
    }
  }
  return items;
}

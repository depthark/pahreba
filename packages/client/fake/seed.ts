// Invented data only.
import type { Effect, Question, SessionEvent, SessionInfo, Target } from "@pahreba/protocol";

export const target = (shown: string): Target => ({ root: "workspace", path: `/home/demo/shop/${shown}`, shown, links: 1 });

export const hash = (fill: number) => Array<number>(32).fill(fill) as Extract<Effect, { effect: "send" }>["content"];

export const sendQuestion: Question = {
  from: "guard",
  request: {
    effect: { effect: "send", to: "orders@example.test", bytes: 214, content: hash(7) },
    reason: "sends_data",
    reversible: false,
    tainted: true,
  },
  // The override character is there on purpose: the interface has to make it visible.
  preview: { removed: "", added: "Order 4411 is ready.\nAttachment: invoice‮fdp.exe" },
};

export const runQuestion: Question = {
  from: "guard",
  request: {
    effect: { effect: "run", command: "bun test", cwd: target("."), net: "closed", undoable: true },
    reason: "starts_by_itself",
    reversible: true,
    tainted: false,
  },
  preview: { removed: "", added: "" },
};

export const diff = `diff --git a/src/price.ts b/src/price.ts
index 1111111..2222222 100644
--- a/src/price.ts
+++ b/src/price.ts
@@ -1,5 +1,6 @@
 export function total(items: Item[]): number {
-  return items.reduce((sum, item) => sum + item.price, 0);
+  const sum = items.reduce((all, item) => all + item.price * item.count, 0);
+  return Math.round(sum * 100) / 100;
 }
 
 export const currency = "EUR";
diff --git a/test/price.test.ts b/test/price.test.ts
new file mode 100644
index 0000000..3333333
--- /dev/null
+++ b/test/price.test.ts
@@ -0,0 +1,3 @@
+test("counts every piece", () => {
+  expect(total([{ price: 2, count: 3 }])).toBe(6);
+});
`;

export type Seed = { info: SessionInfo; events: SessionEvent[] };

type Extra = Partial<Omit<SessionInfo, "kind">>;
type Kind = { kind: "task" } | { kind: "terminal" } | { kind: "guest"; agent: string; sandboxed: boolean };

export function info(id: string, name: string, kind: Kind, extra: Extra = {}): SessionInfo {
  return {
    ...kind,
    id,
    name,
    state: "idle",
    folder: "/home/demo/shop",
    branch: null,
    model: null,
    title: null,
    task: null,
    resume: null,
    started_ms: Date.now(),
    changed_ms: Date.now(),
    exit: null,
    ...extra,
  };
}

const read: Effect = { effect: "read", target: target("src/price.ts") };
const edit: Effect = { effect: "edit", target: target("src/price.ts"), before: hash(1), after: hash(2), added: 2, removed: 1 };

export function seeds(): Seed[] {
  return [
    {
      info: info("s1", "Send the order notice", { kind: "task" }, { state: "blocked", model: "local-7b", branch: "pahreba/order" }),
      events: [
        { type: "said", text: "Tell the customer that order 4411 is ready." },
        { type: "task", event: { type: "text", text: "I will read the order first, " } },
        { type: "task", event: { type: "text", text: "then write the message." } },
        { type: "task", event: { type: "tool_started", effect: read } },
        { type: "task", event: { type: "tool_finished", effect: read, ok: true } },
        { type: "ask", ask: 1, question: sendQuestion },
      ],
    },
    {
      info: info("s2", "Fix the price total", { kind: "task" }, { state: "working", model: "local-7b" }),
      events: [
        { type: "said", text: "The total ignores the number of pieces. Fix it." },
        { type: "task", event: { type: "tool_started", effect: read } },
        { type: "task", event: { type: "tool_finished", effect: read, ok: true } },
        { type: "task", event: { type: "tool_started", effect: edit } },
        { type: "task", event: { type: "tool_finished", effect: edit, ok: true } },
        { type: "task", event: { type: "text", text: "The total now multiplies by the count. I am adding a test." } },
      ],
    },
    {
      info: info("s3", "Look for slow queries", { kind: "guest", agent: "pi", sandboxed: true }),
      events: [
        { type: "said", text: "Which query is slow?" },
        { type: "guest_tool", id: "t1", title: "read db/queries.sql", step: "started", output: null },
        { type: "guest_tool", id: "t1", title: "read db/queries.sql", step: "done", output: null },
        { type: "guest_text", text: "The list of orders has no index on the date column.", thought: false },
      ],
    },
    { info: info("s4", "Shell in shop", { kind: "terminal" }), events: [] },
    {
      info: info("s5", "Update the README", { kind: "task" }, { state: "done", exit: "done", model: "local-7b" }),
      events: [
        { type: "said", text: "Describe how to start the shop." },
        { type: "task", event: { type: "text", text: "The README now has a section about starting." } },
        { type: "task", event: { type: "finished", exit: "done" } },
      ],
    },
  ];
}

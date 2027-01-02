import { describe, expect, test } from "bun:test";
import type { ApprovalRequest, Effect } from "@stayput/protocol";
import { diff, runQuestion, seeds, sendQuestion } from "../../../packages/client/fake/seed.ts";
import { allowKey, mcpServer, notice, where } from "../src/lib/describe.ts";
import { parseDiff } from "../src/lib/diff.ts";
import { timeline } from "../src/lib/timeline.ts";
import { type Action, initial, type Layout, leaves, place, reduce, restore } from "../src/state/layout.ts";
import { chord, defaults, reachesTerminal } from "../src/state/shortcuts.ts";
import { t } from "../src/texts/index.ts";
import { messages } from "../src/texts/messages.ts";

const run = (...actions: Action[]) => actions.reduce(reduce, initial());
const tab = (layout: Layout) => layout.tabs.find((t) => t.id === layout.active) as Layout["tabs"][number];
const session = (id: string) => ({ kind: "session", session: id }) as const;

describe("texts", () => {
  test("none is empty, and a plural has the same placeholders in both forms", () => {
    const names = (text: string) => [...new Set(text.match(/\{\w+\}/g) ?? [])].sort();
    for (const message of Object.values(messages)) {
      const forms = typeof message === "string" ? [message] : [message.one, message.other];
      for (const form of forms) {
        expect(form.trim()).not.toBe("");
        expect(names(form)).toEqual(names(forms[0] as string));
      }
    }
  });

  test("a number chooses the plural, and values are not expanded again", () => {
    expect([1, 3].map((count) => t("steps.count", { count }))).toEqual(["1 step", "3 steps"]);
    expect(t("effect.read", { what: "{added}" })).toBe("Read {added}");
  });

  test("changes that cannot be undone are counted", () => {
    const said = (total: number) => notice({ code: "cannot_undo", files: ["a"], total }, t);
    expect(said(1)).toBe("1 change cannot be undone, for example: a");
    expect(said(2)).toBe("2 changes cannot be undone, for example: a");
  });
});

describe("views", () => {
  test("splitting keeps the first pane and closing never touches a session", () => {
    const layout = run({ type: "show", content: session("a") }, { type: "split", dir: "row", content: session("b") });
    expect(leaves(tab(layout).root)).toEqual(["p1", "p2"]);
    expect(layout.focus).toBe("p2");
    expect(place(tab(layout).root).panes.map(([, rect]) => rect.left)).toEqual([0, 0.5]);
    const closed = reduce(layout, { type: "close" });
    expect(leaves(tab(closed).root)).toEqual(["p1"]);
    expect(closed.focus).toBe("p1");
  });

  test("undo close puts the view back on the same side", () => {
    const layout = run({ type: "show", content: session("a") }, { type: "split", dir: "column", content: session("b") }, { type: "close", pane: "p1" }, { type: "undo" });
    const order = leaves(tab(layout).root).map((pane) => layout.panes[pane]);
    expect(order).toEqual([session("a"), session("b")]);
  });

  test("closing the only view leaves an empty one", () => {
    const layout = run({ type: "close" });
    expect(layout.panes[layout.focus]).toEqual({ kind: "start" });
  });

  test("float, dock and zoom keep the pane", () => {
    const split = run({ type: "split", dir: "row", content: session("b") });
    const floating = reduce(split, { type: "float" });
    expect(floating.floating).toBe("p2");
    expect(leaves(tab(floating).root)).toEqual(["p1"]);
    const docked = reduce(floating, { type: "float" });
    expect(docked.floating).toBeNull();
    expect(leaves(tab(docked).root)).toEqual(["p1", "p2"]);
    expect(tab(reduce(docked, { type: "zoom" })).zoom).toBe("p2");
  });

  test("focus history goes back and forward", () => {
    const layout = run({ type: "split", dir: "row" }, { type: "newTab" });
    const back = reduce(layout, { type: "history", by: -1 });
    expect(back.focus).toBe("p2");
    expect(back.active).toBe("t1");
    expect(reduce(back, { type: "history", by: 1 }).focus).toBe(layout.focus);
  });

  test("closing a tab and a broken saved layout", () => {
    const layout = run({ type: "newTab" }, { type: "split", dir: "row" }, { type: "closeTab" });
    expect(layout.tabs.length).toBe(1);
    expect(restore(JSON.stringify(layout))).toEqual({ ...layout, tick: 0 });
    expect(restore('{"tabs":[{"id":"x","root":{"pane":"nope"}}],"panes":{}}')).toEqual(initial());
    expect(restore(null)).toEqual(initial());
  });
});

describe("shortcuts", () => {
  const keys = { code: "KeyR", ctrlKey: false, altKey: true, shiftKey: true, metaKey: false };
  test("names keys by position and ignores plain typing", () => {
    expect(chord(keys, false)).toBe("Alt+Shift+KeyR");
    expect(chord({ ...keys, altKey: false }, false)).toBeNull();
    expect(chord({ ...keys, altKey: false, shiftKey: false, metaKey: true, code: "KeyK" }, true)).toBe("Mod+KeyK");
  });
  test("control alone belongs to the shell", () => {
    expect(reachesTerminal("Mod+KeyK", false)).toBe(true);
    expect(reachesTerminal("Mod+KeyK", true)).toBe(false);
    const used = Object.values(defaults()).filter(Boolean);
    expect(new Set(used).size).toBe(used.length);
  });
});

describe("reading", () => {
  test("a diff with a removed line that looks like a header", () => {
    const files = parseDiff("diff --git a/a.sql b/a.sql\n--- a/a.sql\n+++ b/a.sql\n@@ -1,2 +1 @@\n--- drop table\n keep\n");
    expect(files[0]?.path).toBe("a.sql");
    expect(files[0]?.blocks[0]?.lines.map((l) => [l.kind, l.old, l.new, l.text])).toEqual([["removed", 1, null, "-- drop table"], ["same", 2, 1, "keep"]]);
    expect(parseDiff(diff).map((f) => [f.path, f.blocks[0]?.lines.length])).toEqual([["src/price.ts", 7], ["test/price.test.ts", 3]]);
  });

  test("steps are folded and text pieces joined", () => {
    const events = (seeds()[0]?.events ?? []).map((event, i) => ({ seq: i + 1, at_ms: i, event }));
    expect(timeline(events).map((item) => item.kind)).toEqual(["said", "answer", "steps"]);
    expect(timeline(events)[1]).toMatchObject({ text: "I will read the order first, then write the message." });
  });

  test("what cannot be undone names the action", () => {
    expect(allowKey(sendQuestion)).toBe("ask.do.send");
    expect(allowKey(runQuestion)).toBe("ask.allow");
    expect(allowKey({ from: "guest", title: "x", detail: "y" })).toBe("ask.do.guest");
    const program = "/bin/pi\u001b[2J";
    const effect: Effect = { effect: "start_guest", agent: "pi", program, folder: { root: "workspace", path: "/w", shown: "", links: 1 }, settings: [".pi"], hosts: [] };
    const request: ApprovalRequest = { effect, reason: "starts_guest", tainted: false, reversible: false };
    expect(allowKey({ from: "guard", request, preview: { removed: "", added: "" } })).toBe("ask.do.start_guest");
    expect(where(effect)).not.toContain("\u001b");
    const server: Effect = { ...effect, agent: "mcp:notes" };
    expect(allowKey({ from: "guard", request: { ...request, effect: server }, preview: { removed: "", added: "" } })).toBe("ask.do.start_mcp");
    expect(mcpServer(server)).toBe("notes");
    expect(mcpServer(effect)).toBeNull();
  });
});

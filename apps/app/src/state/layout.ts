// How the window arranges sessions. Nothing here talks to a session: closing a view never stops one.

export type Content =
  | { kind: "session"; session: string }
  | { kind: "changes"; session: string }
  | { kind: "approvals" }
  | { kind: "start" };

/** "row": side by side. "column": one above the other. */
export type Direction = "row" | "column";
export type Node = { pane: string } | { split: string; dir: Direction; ratio: number; a: Node; b: Node };
export type Tab = { id: string; root: Node; focus: string; zoom: string | null };

type Closed = { content: Content; beside: string | null; dir: Direction; first: boolean; ratio: number };

export type Layout = {
  tabs: Tab[];
  active: string;
  panes: Record<string, Content>;
  floating: string | null;
  /** The pane that has the focus. */
  focus: string;
  history: string[];
  at: number;
  closed: Closed[];
  next: number;
  /** Changes when focus has to be moved in the page. */
  tick: number;
};

export type Action =
  | { type: "show"; content: Content }
  | { type: "split"; dir: Direction; content?: Content }
  | { type: "close"; pane?: string }
  | { type: "undo" }
  | { type: "focus"; pane: string }
  | { type: "move"; by: 1 | -1 }
  | { type: "history"; by: 1 | -1 }
  | { type: "zoom"; pane?: string }
  | { type: "float"; pane?: string }
  | { type: "ratio"; split: string; ratio: number }
  | { type: "tab"; id: string }
  | { type: "tabStep"; by: 1 | -1 }
  | { type: "newTab" }
  | { type: "closeTab"; id?: string };

export const initial = (): Layout => ({
  tabs: [{ id: "t1", root: { pane: "p1" }, focus: "p1", zoom: null }],
  active: "t1",
  panes: { p1: { kind: "approvals" } },
  floating: null,
  focus: "p1",
  history: ["p1"],
  at: 0,
  closed: [],
  next: 2,
  tick: 0,
});

export const leaves = (node: Node): string[] => ("pane" in node ? [node.pane] : [...leaves(node.a), ...leaves(node.b)]);

export type Rect = { left: number; top: number; width: number; height: number };
export type Divider = { split: string; dir: Direction; ratio: number; rect: Rect };

/** Where panes and dividers are, in fractions of the whole. Panes stay flat in the page, so that
 * splitting never remounts one. */
export function place(node: Node, rect: Rect = { left: 0, top: 0, width: 1, height: 1 }): { panes: [string, Rect][]; dividers: Divider[] } {
  if ("pane" in node) return { panes: [[node.pane, rect]], dividers: [] };
  const { dir, ratio, split } = node;
  const a = dir === "row" ? { ...rect, width: rect.width * ratio } : { ...rect, height: rect.height * ratio };
  const b =
    dir === "row"
      ? { ...rect, left: rect.left + a.width, width: rect.width - a.width }
      : { ...rect, top: rect.top + a.height, height: rect.height - a.height };
  const first = place(node.a, a);
  const second = place(node.b, b);
  return {
    panes: [...first.panes, ...second.panes],
    dividers: [{ split, dir, ratio, rect }, ...first.dividers, ...second.dividers],
  };
}

const same = (a: Content, b: Content) => a.kind === b.kind && ("session" in a ? a.session === (b as typeof a).session : true);
const current = (layout: Layout) => layout.tabs.find((tab) => tab.id === layout.active) as Tab;

function replace(node: Node, pane: string, by: Node): Node {
  if ("pane" in node) return node.pane === pane ? by : node;
  return { ...node, a: replace(node.a, pane, by), b: replace(node.b, pane, by) };
}

function remove(node: Node, pane: string): Node | null {
  if ("pane" in node) return node.pane === pane ? null : node;
  const a = remove(node.a, pane);
  const b = remove(node.b, pane);
  return a && b ? { ...node, a, b } : (a ?? b);
}

/** The split that holds the pane directly, for putting it back where it was. */
function parent(node: Node, pane: string): Omit<Closed, "content"> | null {
  if ("pane" in node) return null;
  for (const [side, other, first] of [[node.a, node.b, true], [node.b, node.a, false]] as const) {
    if ("pane" in side && side.pane === pane) return { beside: leaves(other)[0] ?? null, dir: node.dir, first, ratio: node.ratio };
  }
  return parent(node.a, pane) ?? parent(node.b, pane);
}

const setTab = (layout: Layout, id: string, change: Partial<Tab>): Layout => ({
  ...layout,
  tabs: layout.tabs.map((tab) => (tab.id === id ? { ...tab, ...change } : tab)),
});

/** Gives a pane the focus: its tab comes forward and the history remembers it. */
function focused(layout: Layout, pane: string, record = true): Layout {
  if (!layout.panes[pane]) return layout;
  const tab = layout.tabs.find((t) => leaves(t.root).includes(pane));
  let next: Layout = { ...layout, focus: pane, tick: layout.tick + 1 };
  if (tab) next = setTab({ ...next, active: tab.id }, tab.id, { focus: pane, zoom: tab.zoom && pane });
  if (!record || layout.history[layout.at] === pane) return next;
  const history = [...layout.history.slice(0, layout.at + 1), pane].slice(-50);
  return { ...next, history, at: history.length - 1 };
}

function insert(layout: Layout, content: Content, place: Omit<Closed, "content">): Layout {
  const tab = current(layout);
  const inTab = leaves(tab.root);
  const beside = place.beside && inTab.includes(place.beside) ? place.beside : inTab.includes(layout.focus) ? layout.focus : tab.focus;
  const pane = `p${layout.next}`;
  const old: Node = { pane: beside };
  const fresh: Node = { pane };
  const split: Node = { split: `s${layout.next}`, dir: place.dir, ratio: place.ratio, a: place.first ? fresh : old, b: place.first ? old : fresh };
  const next = { ...layout, next: layout.next + 1, panes: { ...layout.panes, [pane]: content } };
  return focused(setTab(next, tab.id, { root: replace(tab.root, beside, split), zoom: null }), pane);
}

/** Takes a pane out of its place. A tab without panes goes away; the last one keeps an empty view. */
function detach(layout: Layout, pane: string): Layout {
  if (layout.floating === pane) return focused({ ...layout, floating: null }, current(layout).focus);
  const tab = layout.tabs.find((t) => leaves(t.root).includes(pane));
  if (!tab) return layout;
  const root = remove(tab.root, pane);
  if (root) {
    const focus = tab.focus === pane ? (leaves(root)[0] as string) : tab.focus;
    return focused(setTab(layout, tab.id, { root, focus, zoom: null }), focus);
  }
  if (layout.tabs.length > 1) {
    const tabs = layout.tabs.filter((t) => t.id !== tab.id);
    const last = tabs[tabs.length - 1] as Tab;
    return focused({ ...layout, tabs, active: last.id }, last.focus);
  }
  const empty = `p${layout.next}`;
  const next = { ...layout, next: layout.next + 1, panes: { ...layout.panes, [empty]: { kind: "start" } as Content } };
  return focused(setTab(next, tab.id, { root: { pane: empty }, focus: empty, zoom: null }), empty);
}

function close(layout: Layout, pane: string): Layout {
  const content = layout.panes[pane];
  if (!content) return layout;
  const tab = layout.tabs.find((t) => leaves(t.root).includes(pane));
  const at = (tab && parent(tab.root, pane)) ?? { beside: null, dir: "row" as const, first: false, ratio: 0.5 };
  const { [pane]: _gone, ...panes } = layout.panes;
  const next = detach(layout, pane);
  const { [pane]: _also, ...rest } = next.panes;
  return { ...next, panes: Object.keys(rest).length ? rest : panes, closed: [...next.closed, { content, ...at }].slice(-20) };
}

export function reduce(layout: Layout, action: Action): Layout {
  const tab = current(layout);
  switch (action.type) {
    case "show": {
      const here = [...leaves(tab.root), ...(layout.floating ? [layout.floating] : [])];
      const open = here.find((pane) => same(layout.panes[pane] as Content, action.content));
      if (open) return focused(layout, open);
      const pane = here.includes(layout.focus) ? layout.focus : tab.focus;
      return focused({ ...layout, panes: { ...layout.panes, [pane]: action.content } }, pane);
    }
    case "split":
      return insert(layout, action.content ?? { kind: "start" }, { beside: layout.focus, dir: action.dir, first: false, ratio: 0.5 });
    case "close":
      return close(layout, action.pane ?? layout.focus);
    case "undo": {
      const last = layout.closed[layout.closed.length - 1];
      if (!last) return layout;
      const { content, ...at } = last;
      return insert({ ...layout, closed: layout.closed.slice(0, -1) }, content, at);
    }
    case "focus":
      return action.pane === layout.focus ? layout : focused(layout, action.pane);
    case "move": {
      const order = [...leaves(tab.root), ...(layout.floating ? [layout.floating] : [])];
      const index = order.indexOf(layout.focus);
      return focused(layout, order[(index + action.by + order.length) % order.length] as string);
    }
    case "history": {
      for (let at = layout.at + action.by; at >= 0 && at < layout.history.length; at += action.by) {
        const pane = layout.history[at] as string;
        if (layout.panes[pane] && pane !== layout.focus) return { ...focused(layout, pane, false), at };
      }
      return layout;
    }
    case "zoom": {
      const pane = action.pane ?? layout.focus;
      if (!leaves(tab.root).includes(pane)) return layout;
      return focused(setTab(layout, tab.id, { zoom: tab.zoom ? null : pane, focus: pane }), pane);
    }
    case "float": {
      const pane = action.pane ?? layout.focus;
      if (layout.floating === pane) {
        const docked = insert({ ...layout, floating: null }, layout.panes[pane] as Content, { beside: tab.focus, dir: "row", first: false, ratio: 0.5 });
        const made = docked.focus;
        // The pane keeps its number, so that what is typed in it survives docking.
        const { [made]: content, ...panes } = docked.panes;
        const dockedTab = current(docked);
        const root = replace(dockedTab.root, made, { pane });
        return focused(setTab({ ...docked, panes: { ...panes, [pane]: content as Content }, history: docked.history.filter((p) => p !== made), at: 0 }, dockedTab.id, { root, focus: pane }), pane);
      }
      const root = remove(tab.root, pane);
      if (layout.floating || !root || !leaves(tab.root).includes(pane)) return layout;
      const next = setTab(layout, tab.id, { root, focus: leaves(root)[0] as string, zoom: null });
      return focused({ ...next, floating: pane }, pane);
    }
    case "ratio": {
      const ratio = Math.min(0.85, Math.max(0.15, action.ratio));
      const set = (node: Node): Node =>
        "pane" in node ? node : { ...node, ratio: node.split === action.split ? ratio : node.ratio, a: set(node.a), b: set(node.b) };
      return setTab(layout, tab.id, { root: set(tab.root) });
    }
    case "tab": {
      const target = layout.tabs.find((t) => t.id === action.id);
      return target ? focused({ ...layout, active: target.id }, target.focus) : layout;
    }
    case "tabStep": {
      const index = layout.tabs.indexOf(tab);
      const target = layout.tabs[(index + action.by + layout.tabs.length) % layout.tabs.length] as Tab;
      return focused({ ...layout, active: target.id }, target.focus);
    }
    case "newTab": {
      const pane = `p${layout.next}`;
      const id = `t${layout.next}`;
      const tabs = [...layout.tabs, { id, root: { pane }, focus: pane, zoom: null }];
      const panes = { ...layout.panes, [pane]: { kind: "start" } as Content };
      return focused({ ...layout, tabs, panes, active: id, next: layout.next + 1 }, pane);
    }
    case "closeTab": {
      const target = layout.tabs.find((t) => t.id === (action.id ?? layout.active));
      return target ? leaves(target.root).reduce(close, layout) : layout;
    }
  }
}

/** A saved layout, or a fresh one when what is saved does not hold together. */
export function restore(text: string | null): Layout {
  try {
    const saved = JSON.parse(text ?? "") as Layout;
    const complete = saved.tabs.length > 0 && saved.tabs.every((tab) => leaves(tab.root).every((pane) => saved.panes[pane]));
    if (!complete || !saved.tabs.some((tab) => tab.id === saved.active) || !saved.panes[saved.focus]) return initial();
    return { ...initial(), ...saved, tick: 0 };
  } catch {
    return initial();
  }
}

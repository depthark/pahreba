import type { Key } from "../texts/index.ts";

export const commands = {
  palette: ["cmd.palette", "Mod+KeyK"],
  new: ["nav.new", "Alt+Shift+KeyN"],
  approvals: ["nav.approvals", "Alt+Shift+KeyA"],
  splitRight: ["pane.splitRight", "Alt+Shift+KeyR"],
  splitDown: ["pane.splitDown", "Alt+Shift+KeyD"],
  close: ["pane.close", "Alt+Shift+KeyW"],
  undo: ["pane.undo", "Alt+Shift+KeyU"],
  zoom: ["pane.zoom", "Alt+Shift+KeyZ"],
  float: ["pane.float", "Alt+Shift+KeyF"],
  newTab: ["tabs.new", "Alt+Shift+KeyT"],
  closeTab: ["tabs.close", "Alt+Shift+KeyQ"],
  tabNext: ["cmd.tabNext", "Alt+Shift+BracketRight"],
  tabPrev: ["cmd.tabPrev", "Alt+Shift+BracketLeft"],
  paneNext: ["cmd.paneNext", "Alt+Shift+KeyP"],
  focusBack: ["cmd.focusBack", "Alt+Shift+KeyB"],
  focusForward: ["cmd.focusForward", "Alt+Shift+KeyG"],
  changes: ["session.changes", "Alt+Shift+KeyC"],
  message: ["cmd.message", "Alt+Shift+KeyM"],
  search: ["cmd.search", "Alt+Shift+KeyS"],
  leaveTerminal: ["cmd.leaveTerminal", "Alt+Shift+KeyX"],
  stop: ["cmd.stop", ""],
  shortcuts: ["cmd.shortcuts", ""],
} as const satisfies Record<string, readonly [Key, string]>;

export type Command = keyof typeof commands;
export type Shortcuts = Record<Command, string>;

export type Pressed = Pick<KeyboardEvent, "code" | "ctrlKey" | "altKey" | "shiftKey" | "metaKey">;

export const defaults = (): Shortcuts =>
  Object.fromEntries(Object.entries(commands).map(([id, [, keys]]) => [id, keys])) as Shortcuts;

/** "Mod" is Command on a Mac and Control elsewhere. Keys are named by position, so Alt on a Mac works. */
export function chord(event: Pressed, mac: boolean): string | null {
  if (/^(Control|Alt|Shift|Meta|OS)/.test(event.code)) return null;
  const mod = mac ? event.metaKey : event.ctrlKey;
  const other = mac ? event.ctrlKey : event.metaKey;
  if (!mod && !other && !event.altKey) return null;
  return [mod && "Mod", other && (mac ? "Ctrl" : "Meta"), event.altKey && "Alt", event.shiftKey && "Shift", event.code]
    .filter(Boolean)
    .join("+");
}

export function show(keys: string, mac: boolean): string {
  return keys
    .replace("Mod", mac ? "Command" : "Ctrl")
    .replace("Alt", mac ? "Option" : "Alt")
    .replace(/Key|Digit/, "")
    .replace("BracketRight", "]")
    .replace("BracketLeft", "[");
}

export function commandFor(keys: string, shortcuts: Shortcuts): Command | undefined {
  return (Object.keys(commands) as Command[]).find((id) => shortcuts[id] === keys);
}

/** In a terminal, Control alone belongs to the shell. */
export function reachesTerminal(keys: string, mac: boolean): boolean {
  return !mac && /^Mod\+(?!Alt|Shift)/.test(keys);
}

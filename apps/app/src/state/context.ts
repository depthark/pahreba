import type { Client, Snapshot } from "@pahreba/client";
import { createContext, type Dispatch, useContext, useEffect, useLayoutEffect, useState, useSyncExternalStore } from "react";
import type { Language, Translate } from "../i18n/index.ts";
import type { Action, Content } from "./layout.ts";
import type { Shortcuts } from "./shortcuts.ts";

export type App = {
  client: Client;
  t: Translate;
  language: Language;
  mac: boolean;
  phone: boolean;
  shortcuts: Shortcuts;
  /** Shows something: in the focused pane, or as the current screen on a phone. */
  show: (content: Content) => void;
  dispatch: Dispatch<Action>;
  announce: (text: string) => void;
  screenReaderTerminal: boolean;
  setScreenReaderTerminal: (on: boolean) => void;
};

export const AppContext = createContext<App | null>(null);

export function useApp(): App {
  const app = useContext(AppContext);
  if (!app) throw new Error("outside the app");
  return app;
}

export function useSnapshot(client: Client): Snapshot {
  return useSyncExternalStore(client.subscribe, client.getSnapshot);
}

export function useMedia(query: string): boolean {
  const [matches, setMatches] = useState(() => matchMedia(query).matches);
  useEffect(() => {
    const list = matchMedia(query);
    const change = () => setMatches(list.matches);
    list.addEventListener("change", change);
    return () => list.removeEventListener("change", change);
  }, [query]);
  return matches;
}

/** State that stays on this device. Never used for anything secret. */
export function useStored<T>(key: string, read: (text: string | null) => T) {
  const [value, setValue] = useState(() => read(localStorage.getItem(key)));
  // Kept before the screen shows it: whoever sees the change and reloads at once must not lose it.
  useLayoutEffect(() => localStorage.setItem(key, JSON.stringify(value)), [key, value]);
  return [value, setValue] as const;
}

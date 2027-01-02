import { defaults, type Shortcuts } from "./shortcuts.ts";

export type Theme = "system" | "light" | "dark";
export const themes: Theme[] = ["system", "light", "dark"];
export type Settings = { theme: Theme; screenReaderTerminal: boolean; shortcuts: Shortcuts };

export function readSettings(text: string | null): Settings {
  const fresh: Settings = { theme: "system", screenReaderTerminal: false, shortcuts: defaults() };
  try {
    const saved = JSON.parse(text ?? "{}") as Partial<Settings>;
    return {
      theme: themes.find((theme) => theme === saved.theme) ?? fresh.theme,
      screenReaderTerminal: saved.screenReaderTerminal === true,
      shortcuts: { ...fresh.shortcuts, ...saved.shortcuts },
    };
  } catch {
    return fresh;
  }
}

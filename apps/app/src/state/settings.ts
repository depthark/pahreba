import { type Language, languages, preferred } from "../i18n/index.ts";
import { defaults, type Shortcuts } from "./shortcuts.ts";

export type Theme = "system" | "light" | "dark";
export const themes: Theme[] = ["system", "light", "dark"];
export type Settings = { language: Language; theme: Theme; screenReaderTerminal: boolean; shortcuts: Shortcuts };

export function readSettings(text: string | null): Settings {
  const fresh: Settings = { language: preferred(navigator.languages), theme: "system", screenReaderTerminal: false, shortcuts: defaults() };
  try {
    const saved = JSON.parse(text ?? "{}") as Partial<Settings>;
    return {
      language: saved.language && saved.language in languages ? saved.language : fresh.language,
      theme: themes.find((theme) => theme === saved.theme) ?? fresh.theme,
      screenReaderTerminal: saved.screenReaderTerminal === true,
      shortcuts: { ...fresh.shortcuts, ...saved.shortcuts },
    };
  } catch {
    return fresh;
  }
}

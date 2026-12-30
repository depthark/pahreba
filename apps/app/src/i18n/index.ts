import { cs } from "./cs.ts";
import { en } from "./en.ts";
import { sk } from "./sk.ts";
import type { Key, Messages } from "./types.ts";

export type { Key };
export const languages = { sk, cs, en } satisfies Record<string, Messages>;
export type Language = keyof typeof languages;
export const languageNames: Record<Language, string> = { sk: "slovenčina", cs: "čeština", en: "English" };

export type Params = Record<string, string | number>;
export type Translate = (key: Key, params?: Params) => string;

export function preferred(available: readonly string[]): Language {
  const found = available.map((tag) => tag.slice(0, 2)).find((tag) => tag in languages);
  return (found as Language | undefined) ?? "en";
}

export function translator(language: Language): Translate {
  const messages: Messages = languages[language];
  const rules = new Intl.PluralRules(language);
  return (key, params = {}) => {
    const message = messages[key];
    // A key built from a value of a newer version must not break the page.
    if (message === undefined) return key;
    let text: string;
    if (typeof message === "string") text = message;
    else {
      const form = rules.select(Number(params.count));
      text = form === "one" || form === "few" ? message[form] : message.other;
    }
    // One pass, so that a value that looks like a placeholder stays as it is.
    return text.replace(/\{(\w+)\}/g, (whole, name) => String(params[name] ?? whole));
  };
}

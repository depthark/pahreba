import { messages } from "./messages.ts";

export type Key = keyof typeof messages;
export type Params = Record<string, string | number>;
export type Translate = (key: Key, params?: Params) => string;

const rules = new Intl.PluralRules("en");

/** The words of the app. English only: see docs/decisions/0021-english-only.md. */
export const t: Translate = (key, params = {}) => {
  const message: string | { one: string; other: string } = messages[key];
  // A key built from a value of a newer version must not break the page.
  if (message === undefined) return key;
  const text = typeof message === "string" ? message : rules.select(Number(params.count)) === "one" ? message.one : message.other;
  // One pass, so that a value that looks like a placeholder stays as it is.
  return text.replace(/\{(\w+)\}/g, (whole, name) => String(params[name] ?? whole));
};

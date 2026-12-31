// A translation names the English text it was made from. When that text changes, the site shows the
// English one and says why, instead of an old translation that may no longer be true.
import { existsSync } from "node:fs";
import { resolve } from "node:path";
import { type Lang, read, section, warning } from "./sources.ts";

export const pieces = {
  warning: () => warning(read("README.md")),
  measured: () => section(read("README.md"), "## What has been measured"),
  install: () => section(read("README.md"), "## Try it").split("\n### ")[0]?.trim() ?? "",
  background: () => section(read("README.md"), "### Work in the background"),
  app: () => section(read("README.md"), "### The app"),
  security: () => read("SECURITY.md").trim(),
  roadmap: () => read("docs/roadmap.md").trim(),
};
export type Piece = keyof typeof pieces;

export const hash = (text: string) => new Bun.CryptoHasher("sha256").update(text).digest("hex").slice(0, 16);
export const translationFile = (lang: Lang, piece: Piece) => resolve(import.meta.dirname, `../content/${lang}/${piece}.md`);
export const header = /^<!-- source-sha256: ([0-9a-f]+) -->\n/;

const fence = /^```[\s\S]*?^```$/gm;

/** Puts the code blocks of the English text where the translation says `{{code}}`. */
export function withCode(translation: string, source: string): string {
  const blocks = [...source.matchAll(fence)].map(([block]) => block);
  return translation.replace(/\{\{code\}\}/g, () => blocks.shift() ?? "");
}

/** `translation` is what the file holds, header included. */
export function choose(source: string, translation: string | undefined): { markdown: string; current: boolean } {
  const stamp = header.exec(translation ?? "")?.[1];
  if (translation === undefined || stamp !== hash(source)) return { markdown: source, current: false };
  return { markdown: withCode(translation.replace(header, "").trim(), source), current: true };
}

export function translated(lang: Lang, piece: Piece): { markdown: string; current: boolean } {
  const source = pieces[piece]();
  if (lang === "en") return { markdown: source, current: true };
  const file = translationFile(lang, piece);
  return choose(source, existsSync(file) ? read(file) : undefined);
}

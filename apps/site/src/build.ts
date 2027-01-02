// Writes the whole site into dist/. A small script and not a framework: a dozen pages made of strings
// and the repository's Markdown, which Bun can already render, need no dependency of their own.
import { copyFileSync, mkdirSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { folder, pageNames, policy } from "./page.ts";
import { render } from "./pages.ts";
import { langs, read } from "./sources.ts";

export const headers = `/*
  Content-Security-Policy: ${policy}; frame-ancestors 'none'
  X-Content-Type-Options: nosniff
  Referrer-Policy: no-referrer
`;

export function build(out = resolve(import.meta.dirname, "../dist")): string {
  rmSync(out, { recursive: true, force: true });
  const write = (path: string, text: string) => {
    mkdirSync(dirname(join(out, path)), { recursive: true });
    writeFileSync(join(out, path), text);
  };
  for (const lang of langs) for (const name of pageNames) write(`${folder(lang, name)}index.html`, render[name](lang));
  write("style.css", read("packages/ui/src/tokens.css") + read("apps/site/src/site.css"));
  write("_headers", headers);
  const copy = (from: string, to: string) => {
    mkdirSync(dirname(join(out, to)), { recursive: true });
    copyFileSync(from, join(out, to));
  };
  copy(resolve(import.meta.dirname, "mark.svg"), "mark.svg");
  const images = resolve(import.meta.dirname, "../images");
  for (const image of readdirSync(images)) copy(join(images, image), `images/${image}`);
  for (const font of ["gabarito", "figtree"]) {
    const from = dirname(Bun.resolveSync(`@fontsource-variable/${font}/package.json`, import.meta.dirname));
    for (const part of ["latin", "latin-ext"]) copy(join(from, `files/${font}-${part}-wght-normal.woff2`), `fonts/${font}-${part}.woff2`);
    copy(join(from, "LICENSE"), `fonts/${font}-LICENSE.txt`);
  }
  return out;
}

if (import.meta.main) console.log(`built ${build()}`);

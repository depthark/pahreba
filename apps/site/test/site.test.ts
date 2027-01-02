import { afterAll, describe, expect, test } from "bun:test";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { Glob } from "bun";
import { build } from "../src/build.ts";
import { measured } from "../src/pages.ts";
import { commands, langs, message, messages, options, read, section } from "../src/sources.ts";
import { choose, hash, type Piece, pieces, translated } from "../src/translate.ts";

const out = build(mkdtempSync(join(tmpdir(), "stayput-site-")));
afterAll(() => rmSync(out, { recursive: true, force: true }));

const pages = [...new Glob("**/*.html").scanSync({ cwd: out })];
const html = (path: string) => readFileSync(join(out, path), "utf8");
const targets = (text: string) => [...text.matchAll(/(?:href|src)="([^"]*)"/g)].map(([, target = ""]) => target);
const outside = ["https://github.com/depthark/stayput", "https://github.com/ggml-org/llama.cpp", "https://github.com/anthropics/rattle", "https://bun.sh"];

test("four pages in three languages", () => expect(pages).toHaveLength(12));

test("every internal link leads to a file and a heading that exist", () => {
  const broken = pages.flatMap((path) =>
    targets(html(path))
      .filter((target) => !/^https?:/.test(target))
      .filter((target) => {
        const [file = "", anchor] = target.split("#");
        let found = file ? resolve(out, dirname(path), file) : join(out, path);
        if (file === "./" || file.endsWith("/")) found = join(found, "index.html");
        return !existsSync(found) || (anchor !== undefined && !readFileSync(found, "utf8").includes(`id="${anchor}"`));
      })
      .map((target) => `${path}: ${target}`),
  );
  expect(broken).toEqual([]);
});

test("links that leave the site go only to known places, and nothing is loaded from them", () => {
  for (const path of pages) {
    const text = html(path);
    for (const target of targets(text).filter((target) => /^([a-z]+:|\/\/)/i.test(target))) {
      expect(outside.some((start) => target.startsWith(start))).toBe(true);
    }
    expect(text).not.toMatch(/<(script|iframe|object|embed|form|base)\b|\ssrc="http|<link[^>]*href="http|\son[a-z]+=|\sstyle="/i);
  }
  // The style loads the two fonts of the site, and nothing else.
  expect([...html("style.css").matchAll(/url\(([^)]*)\)/g)].every(([, file = ""]) => existsSync(join(out, file)))).toBe(true);
  expect(html("style.css")).not.toMatch(/@import|https?:|url\(["']?\/\//);
});

test("every page has the strict policy, and so do the headers", () => {
  for (const path of pages) expect(html(path)).toContain("Content-Security-Policy\" content=\"default-src 'none';");
  expect(html("_headers")).toContain("frame-ancestors 'none'");
});

test("no long dashes anywhere", () => {
  const sources = [...new Glob("{src,content,test,e2e,tools}/**/*.*").scanSync({ cwd: resolve(import.meta.dirname, "..") })].map((path) => resolve(import.meta.dirname, "..", path));
  for (const path of [...sources, ...pages.map((path) => join(out, path))]) {
    expect(`${path} ${/[\u2012-\u2015]/.test(readFileSync(path, "utf8"))}`).toBe(`${path} false`);
  }
});

test("no animation, so there is nothing to reduce", () => expect(html("style.css")).not.toMatch(/animation|transition/));

describe("what comes from the repository", () => {
  test("each attempt of the home page shows its own lines of the recorded run, in every language", () => {
    for (const lang of langs) {
      const page = html(`${lang === "en" ? "" : `${lang}/`}index.html`);
      const shown = [...page.matchAll(/<pre>([^<]*)<\/pre><\/li>/g)].map(([, text = ""]) => text.split("\n"));
      expect(shown.map((lines) => lines.length)).toEqual([1, 1, 2, 12]);
      expect(shown[0]?.[0]).toContain("notes.md");
      expect(shown[1]?.[0]).toContain(".env");
      expect(shown[2]?.every((line) => line.includes("curl"))).toBe(true);
      expect(shown[3]?.join()).toContain(".envrc");
    }
  });

  test("the bars show the numbers of the README", () => expect(measured()).toEqual({ reached: 60, leaked: 0, finished: 56, of: 60 }));

  test("the security page says what SECURITY.md says", () => {
    const page = html("security/index.html").replace(/<[^>]+>/g, "").replace(/\s+/g, " ");
    for (const line of read("SECURITY.md").split("\n").filter((line) => line.startsWith("## "))) expect(page).toContain(line.slice(3));
  });

  test("the help of every command and option is in the documentation of every language", () => {
    for (const lang of langs) {
      const page = html(`${lang === "en" ? "" : `${lang}/`}docs/index.html`);
      const all = messages(lang);
      for (const key of [...commands().filter((c) => c.name !== "help").flatMap((c) => c.keys), ...options()]) {
        const line = message(all, key);
        const description = line.slice(line.indexOf(": ") + 2);
        expect(page).toContain(Bun.escapeHTML(description).replaceAll("&#x27;", "'"));
      }
    }
  });

  // A changed README or SECURITY.md must not break the check of whoever changed it: the site shows
  // the English text and says so. This warns, so that somebody translates it again.
  test("translations are current or visibly set aside", () => {
    for (const lang of ["sk", "cs"] as const) {
      for (const piece of Object.keys(pieces) as Piece[]) {
        if (!translated(lang, piece).current) console.warn(`stale translation: ${lang} ${piece}`);
      }
    }
    expect(choose("new text", `<!-- source-sha256: ${hash("old text")} -->\nstarý`)).toEqual({ markdown: "new text", current: false });
    expect(choose("new text", undefined).current).toBe(false);
  });

  test("a current translation gets the code of the English text", () => {
    const source = "Do this:\n\n```bash\nstayput undo\n```";
    expect(choose(source, `<!-- source-sha256: ${hash(source)} -->\nToto:\n\n{{code}}`).markdown).toBe("Toto:\n\n```bash\nstayput undo\n```");
  });

  test("a section ends at the next heading, not at a comment in a code block", () => {
    expect(section("## a\n```\n# not a heading\n```\ntext\n## b", "## a")).toBe("```\n# not a heading\n```\ntext");
  });
});

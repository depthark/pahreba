// What the site takes from the repository, so that the two cannot drift apart.
import { readFileSync } from "node:fs";
import { resolve } from "node:path";

export const root = resolve(import.meta.dirname, "../../..");
export const read = (path: string) => readFileSync(resolve(root, path), "utf8");

/** The text under a heading, up to the next heading of the same or a higher level. */
export function section(markdown: string, heading: string): string {
  const lines = markdown.split("\n");
  const start = lines.indexOf(heading);
  if (start < 0) throw new Error(`no heading "${heading}"`);
  const level = heading.indexOf(" ");
  let fenced = false;
  const end = lines.findIndex((line, at) => {
    if (line.startsWith("```")) fenced = !fenced;
    const marks = /^(#+) /.exec(line)?.[1];
    return at > start && !fenced && marks !== undefined && marks.length <= level;
  });
  return lines.slice(start + 1, end < 0 ? undefined : end).join("\n").trim();
}

/** The quoted block at the top of the README: what is not ready. */
export function warning(readme: string): string {
  const quoted = readme.split("\n").filter((line) => line.startsWith(">"));
  if (quoted.length === 0) throw new Error("the README has no warning");
  return quoted.map((line) => line.replace(/^> ?/, "")).join("\n");
}

/** The parts of the repository that the site shows. */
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

/** The rows of the first table, without its head. */
export function tableRows(markdown: string): string[][] {
  const rows = markdown.split("\n").filter((line) => line.startsWith("|"));
  return rows.slice(2).map((line) => line.split("|").slice(1, -1).map((cell) => cell.trim()));
}

/** Single line messages of the program. */
export function messages(): Map<string, string> {
  const source = read(`crates/stayput-cli/locales/en.ftl`);
  return new Map([...source.matchAll(/^([a-z][a-z0-9-]*) = (.+)$/gm)].map(([, key = "", value = ""]) => [key, value]));
}

export function message(all: Map<string, string>, key: string): string {
  const value = all.get(key);
  if (value === undefined) throw new Error(`the program has no message "${key}"`);
  return value;
}

/** The commands and the lines that describe them, as `stayput --help` has them. */
export function commands(): { name: string; keys: string[] }[] {
  const table = /const COMMANDS[^=]*= \[([\s\S]*?)\n\];/.exec(read("crates/stayput-cli/src/help.rs"))?.[1] ?? "";
  const found = [...table.matchAll(/\("([a-z]+)", &\[([^\]]*)\]\)/g)].map(([, name = "", list = ""]) => ({
    name,
    keys: [...list.matchAll(/"([a-z-]+)"/g)].map(([, key = ""]) => key),
  }));
  if (found.length === 0) throw new Error("no commands found in help.rs");
  return found;
}

/** The options every command takes. */
export function options(): string[] {
  const table = /const OPTIONS[^=]*= \[([\s\S]*?)\n\];/.exec(read("crates/stayput-cli/src/help.rs"))?.[1] ?? "";
  const found = [...table.matchAll(/"([a-z-]+)"/g)].map(([, key = ""]) => key);
  if (found.length === 0) throw new Error("no options found in help.rs");
  return found;
}

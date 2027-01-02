// The licences of everything that ends up in the program: `bun scripts/licences.ts > file`.
// Crates of the computer it runs on, and the packages of the app inside the program.

import { existsSync, readdirSync, readFileSync, realpathSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { $ } from "bun";

const root = resolve(import.meta.dir, "..");
type Part = { name: string; version: string; licence: string; folder: string; home: string };

/** Bundled into the page. React brings `scheduler`; the styles begin with those of Tailwind. */
const PACKAGES = ["react", "react-dom", "scheduler", "@xterm/xterm", "@xterm/addon-fit", "@xterm/addon-search", "tailwindcss"];

async function crates(): Promise<Part[]> {
  const tree = await $`cargo tree --locked -p stayput-cli -e normal --prefix none -f ${"{p}"}`.cwd(root).quiet().text();
  const used = new Set(tree.split("\n").map((line) => line.split(" ").slice(0, 2).join(" ")));
  const all = JSON.parse(await $`cargo metadata --locked --format-version 1`.cwd(root).quiet().text());
  return all.packages
    .filter((one: { source: string | null; name: string; version: string }) => one.source && used.has(`${one.name} v${one.version}`))
    .map((one: { name: string; version: string; license: string; manifest_path: string; repository: string }) => ({
      name: one.name, version: one.version, licence: one.license, folder: dirname(one.manifest_path), home: one.repository ?? "",
    }));
}

function packages(): Part[] {
  const places = [join(root, "node_modules"), join(root, "apps/app/node_modules"), join(root, "packages/ui/node_modules")];
  const react = places.map((place) => join(place, "react-dom")).find(existsSync);
  if (react) places.push(dirname(realpathSync(react)));
  const store = join(root, "node_modules/.bun/node_modules");
  return PACKAGES.map((name) => {
    const folder = [...places, store].map((place) => join(place, name)).find(existsSync);
    if (!folder) throw new Error(`${name} is not installed; run bun install`);
    const one = JSON.parse(readFileSync(join(folder, "package.json"), "utf8"));
    return { name, version: one.version, licence: one.license, folder, home: one.repository?.url ?? one.repository ?? "" };
  });
}

const parts = [...(await crates()), ...packages()].sort((a, b) => (a.name < b.name ? -1 : 1));
// Many parts share one text, so each text is written once, under all who use it.
const texts = new Map<string, string[]>();
const without: string[] = [];
for (const part of parts) {
  const files = readdirSync(part.folder).filter((file) => /^(licen[cs]e|copying|notice|unlicense|copyright)/i.test(file)).sort();
  const title = `${part.name} ${part.version} (${part.licence})`;
  let found = false;
  for (const file of files) {
    const path = join(part.folder, file);
    const text = await Bun.file(path).text().catch(() => "");
    if (!text.trim()) continue;
    found = true;
    const key = text.replaceAll("\r\n", "\n").trim();
    texts.set(key, [...(texts.get(key) ?? []), title]);
  }
  if (!found) without.push(`${title} ${part.home}`);
}
if (parts.length < 50) throw new Error("too few parts: the list cannot be complete");

const line = "=".repeat(80);
const out = [`Stayput contains ${parts.length} parts made by others. These are their licences.`];
if (without.length) out.push(`These bring no text of their own; the licence they name is meant:\n${without.map((one) => `  ${one}`).join("\n")}`);
for (const [text, who] of texts) out.push(`${line}\n${[...new Set(who)].join("\n")}\n${line}\n\n${text}`);
console.log(out.join("\n\n"));

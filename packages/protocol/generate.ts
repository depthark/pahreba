// Writes src/generated from the Rust contracts. `--check` writes elsewhere and compares.

import { existsSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { $ } from "bun";

const root = resolve(import.meta.dir, "../..");
const committed = join(import.meta.dir, "src/generated");
const check = process.argv.includes("--check");
const out = check ? mkdtempSync(join(tmpdir(), "stayput-protocol-")) : committed;

function version(file: string, name: string): string {
  const source = readFileSync(join(root, "crates/stayput-contracts/src", file), "utf8");
  const found = new RegExp(`pub const ${name}: u32 = (\\d+);`).exec(source)?.[1];
  if (!found) throw new Error(`${name} not found in ${file}`);
  return found;
}

function read(folder: string): Map<string, string> {
  if (!existsSync(folder)) return new Map();
  return new Map(readdirSync(folder).sort().map((name) => [name, readFileSync(join(folder, name), "utf8")]));
}

rmSync(out, { recursive: true, force: true });
await $`cargo test --quiet -p stayput-contracts --features ts --test typescript`
  .cwd(root)
  .env({ ...process.env, TS_RS_EXPORT_DIR: out, TS_RS_LARGE_INT: "number" })
  .quiet();

const names = readdirSync(out).map((file) => file.replace(/\.ts$/, "")).sort();
writeFileSync(
  join(out, "index.ts"),
  [
    "// Written by packages/protocol/generate.ts. Do not edit.",
    ...names.map((name) => `export type { ${name} } from "./${name}";`),
    `export const GATEWAY = ${version("gateway.rs", "GATEWAY")};`,
    `export const PROTOCOL = ${version("session.rs", "PROTOCOL")};`,
    "",
  ].join("\n"),
);

if (check) {
  const fresh = read(out);
  const old = read(committed);
  rmSync(out, { recursive: true, force: true });
  const differs = [...new Set([...fresh.keys(), ...old.keys()])].filter((name) => fresh.get(name) !== old.get(name));
  if (differs.length > 0) {
    console.error(`protocol types are out of date: ${differs.join(", ")}\nrun: bun run protocol:generate`);
    process.exit(1);
  }
}
console.log(check ? "protocol types are up to date" : `wrote ${names.length} types`);

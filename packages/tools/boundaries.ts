// Dependencies go one way (decision 0014): app -> ui, client -> protocol.

import { readFileSync } from "node:fs";
import { join, relative, resolve } from "node:path";
import { Glob } from "bun";

const allowed: Record<string, string[]> = {
  "packages/protocol": [],
  "packages/client": ["@stayput/protocol"],
  "packages/ui": [],
  "apps/app": ["@stayput/protocol", "@stayput/client", "@stayput/ui"],
  "apps/site": ["@stayput/ui"],
};
const root = resolve(import.meta.dir, "../..");
const problems: string[] = [];

for (const [folder, may] of Object.entries(allowed)) {
  const manifest = JSON.parse(readFileSync(join(root, folder, "package.json"), "utf8"));
  const declared = Object.keys({ ...manifest.dependencies, ...manifest.devDependencies });
  for (const name of declared.filter((name) => name.startsWith("@stayput/") && !may.includes(name))) {
    problems.push(`${folder}/package.json may not depend on ${name}`);
  }
  for (const file of new Glob("{src,fake}/**/*.{ts,tsx,css}").scanSync({ cwd: join(root, folder) })) {
    const path = join(root, folder, file);
    for (const [, target = ""] of readFileSync(path, "utf8").matchAll(/(?:from|import)\s*\(?\s*["']([^"']+)["']/g)) {
      const name = target.split("/").slice(0, 2).join("/");
      const escapes = target.startsWith(".") && relative(join(root, folder), resolve(path, "..", target)).startsWith("..");
      if (escapes || (target.startsWith("@stayput/") && !may.includes(name) && name !== manifest.name)) {
        problems.push(`${folder}/${file} may not import ${target}`);
      }
    }
  }
}

if (problems.length > 0) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log("dependencies go one way");

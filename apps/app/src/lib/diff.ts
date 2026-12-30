export type Line = { kind: "added" | "removed" | "same"; old: number | null; new: number | null; text: string };
export type Block = { old: number; new: number; heading: string; lines: Line[] };
export type FileDiff = { path: string; blocks: Block[] };

const HUNK = /^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@(.*)$/;

const strip = (name: string) => name.replace(/^[ab]\//, "");

/** A unified diff as `git diff` writes it. Line counts of the block header decide where it ends, so
 * a removed line that starts with "--" is not taken for a new file. */
export function parseDiff(diff: string): FileDiff[] {
  const files: FileDiff[] = [];
  let file: FileDiff | undefined;
  let block: Block | undefined;
  let left = 0;
  let right = 0;
  let oldLine = 0;
  let newLine = 0;
  for (const line of diff.split("\n")) {
    if (block && (left > 0 || right > 0)) {
      const sign = line[0];
      if (sign === "\\") continue;
      const kind = sign === "+" ? "added" : sign === "-" ? "removed" : "same";
      block.lines.push({ kind, old: kind === "added" ? null : oldLine, new: kind === "removed" ? null : newLine, text: line.slice(1) });
      if (kind !== "added") {
        oldLine++;
        left--;
      }
      if (kind !== "removed") {
        newLine++;
        right--;
      }
      continue;
    }
    const hunk = HUNK.exec(line);
    if (hunk && file) {
      oldLine = Number(hunk[1]);
      newLine = Number(hunk[3]);
      left = Number(hunk[2] ?? 1);
      right = Number(hunk[4] ?? 1);
      block = { old: oldLine, new: newLine, heading: (hunk[5] ?? "").trim(), lines: [] };
      file.blocks.push(block);
    } else if (line.startsWith("diff --git ")) {
      // Binary files and mode changes have no "+++" line, so the name is taken from here first.
      file = { path: line.slice(line.lastIndexOf(" b/") + 3), blocks: [] };
      files.push(file);
      block = undefined;
    } else if (file && (line.startsWith("+++ ") || line.startsWith("--- ")) && !line.endsWith("/dev/null")) {
      file.path = strip(line.slice(4));
    }
  }
  return files;
}

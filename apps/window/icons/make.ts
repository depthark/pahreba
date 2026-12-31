// Makes the PNG, ICO and ICNS files from the two SVG files. Needs `bun install` at the root of the
// repository, an installed Google Chrome and, for the ICNS, macOS.
import { execFileSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { chromium } from "@playwright/test";

const here = import.meta.dirname;
const browser = await chromium.launch({ channel: "chrome" });
const page = await browser.newPage({ deviceScaleFactor: 1 });

async function png(svg: string, size: number): Promise<Buffer> {
  await page.setViewportSize({ width: size, height: size });
  const source = readFileSync(join(here, svg), "utf8").replace("<svg ", `<svg width="${size}" height="${size}" `);
  await page.setContent(`<style>html,body{margin:0;background:transparent}svg{display:block}</style>${source}`);
  return page.screenshot({ omitBackground: true });
}

for (const [name, size] of [["32x32.png", 32], ["128x128.png", 128], ["128x128@2x.png", 256], ["icon.png", 512]] as const) {
  writeFileSync(join(here, name), await png("icon.svg", size));
}
writeFileSync(join(here, "tray.png"), await png("tray.svg", 44));

// ICO: a directory of PNG images.
const sizes = [16, 32, 48, 256];
const images = [];
for (const size of sizes) images.push(await png("icon.svg", size));
const head = Buffer.alloc(6 + 16 * sizes.length);
head.writeUInt16LE(1, 2);
head.writeUInt16LE(sizes.length, 4);
let offset = head.length;
images.forEach((image, i) => {
  const at = 6 + 16 * i;
  head.writeUInt8((sizes[i] ?? 0) % 256, at);
  head.writeUInt8((sizes[i] ?? 0) % 256, at + 1);
  head.writeUInt16LE(1, at + 4);
  head.writeUInt16LE(32, at + 6);
  head.writeUInt32LE(image.length, at + 8);
  head.writeUInt32LE(offset, at + 12);
  offset += image.length;
});
writeFileSync(join(here, "icon.ico"), Buffer.concat([head, ...images]));

if (process.platform === "darwin") {
  const temp = mkdtempSync(join(tmpdir(), "pahreba-icon-"));
  const set = join(temp, "icon.iconset");
  mkdirSync(set);
  for (const size of [16, 32, 128, 256, 512]) {
    writeFileSync(join(set, `icon_${size}x${size}.png`), await png("icon.svg", size));
    writeFileSync(join(set, `icon_${size}x${size}@2x.png`), await png("icon.svg", size * 2));
  }
  execFileSync("iconutil", ["-c", "icns", set, "-o", join(here, "icon.icns")]);
  rmSync(temp, { recursive: true });
}
await browser.close();

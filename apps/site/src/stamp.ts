// After a translation was updated: `bun apps/site/src/stamp.ts sk security` records its source.
import { readFileSync, writeFileSync } from "node:fs";
import { type Lang, langs } from "./sources.ts";
import { hash, header, type Piece, pieces, translationFile } from "./translate.ts";

const [lang, piece] = process.argv.slice(2);
if (!lang || !piece || !langs.includes(lang as Lang) || !(piece in pieces)) {
  console.error(`use: bun apps/site/src/stamp.ts <sk|cs> <${Object.keys(pieces).join("|")}>`);
  process.exit(64);
}
const file = translationFile(lang as Lang, piece as Piece);
const text = readFileSync(file, "utf8").replace(header, "");
writeFileSync(file, `<!-- source-sha256: ${hash(pieces[piece as Piece]())} -->\n${text}`);

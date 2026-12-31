// One picture of the idea, drawn tall so that its words stay readable on a phone. The flame is the
// model, the row of stones is the Guard: a fire is useful as long as the stones hold it.
import { escapeHtml } from "./html.ts";
import type { Strings } from "./strings.ts";

const text = (x: number, y: number, words: string, kind = "") => `<text x="${x}" y="${y}"${kind && ` class="${kind}"`}>${escapeHtml(words)}</text>`;

const stones = Array.from({ length: 11 }, (_, at) => {
  const x = 22 + at * 31.6;
  return `<ellipse class="stone" cx="${x.toFixed(1)}" cy="${at % 2 ? 196 : 200}" rx="${at % 3 ? 16 : 14.5}" ry="${at % 2 ? 11 : 12.5}"/>`;
}).join("");

function outcome(x: number, kind: string, [head = "", one = "", two = ""]: string[]): string {
  return `<path class="arrow" d="M${x} 244v30m-6-8 6 8 6-8"/>
<rect class="box ${kind}" x="${x - 56}" y="284" width="112" height="88" rx="6"/>
${text(x, 310, head, "head")}${text(x, 336, one, "small")}${text(x, 355, two, "small")}`;
}

export function picture({ picTitle, picDesc, pic }: Strings): string {
  return `<svg class="picture" viewBox="0 0 360 440" role="img" aria-labelledby="pic-title pic-desc" xmlns="http://www.w3.org/2000/svg">
<title id="pic-title">${escapeHtml(picTitle)}</title><desc id="pic-desc">${escapeHtml(picDesc)}</desc>
<path class="flame" d="M180 8c4 14 22 22 22 42 0 13-10 22-22 22s-22-9-22-22c0-9 5-15 10-20 0 7 3 11 7 12-4-12 0-24 5-34Z"/>
<path class="logs" d="m152 80 56-10M152 70l56 10"/>
${text(180, 108, pic.model, "head")}${text(180, 129, pic.may, "small")}
<path class="arrow" d="M180 140v36m-6-8 6 8 6-8"/>
${text(192, 162, pic.asks, "small start")}
${stones}
${text(180, 232, pic.guard, "guard")}
${outcome(62, "allow", pic.allow)}${outcome(180, "ask", pic.ask)}${outcome(298, "refuse", pic.refuse)}
<path class="ground" d="M6 396h348"/>
${text(180, 420, pic.sandbox, "small")}
</svg>`;
}

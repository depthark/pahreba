// The picture of the home page: a house cut open. Each room is what the agent does by itself, the door
// is the Guard, and the one who wants the data sits outside. Light comes from the left. Every colour is
// a variable of site.css, so at night the same house has its lamps on. The land is drawn wider than the
// picture, so that it runs under the words to both edges of the window.
import { escapeHtml } from "./html.ts";
import type { Strings } from "./strings.ts";

/** The one who lives here: the mark with feet. `look` moves the eyes. */
function dweller(x: number, y: number, dx: number, dy: number): string {
  const eye = (cx: number) => `<circle class="p-white" cx="${cx}" cy="38" r="7"/><circle class="p-ink" cx="${cx + dx}" cy="${38 + dy}" r="3.4"/>`;
  return `<g transform="translate(${x} ${y}) scale(.95)">
<path class="p-ink" d="M17 58h9v6q-9 2-11-1ZM38 58h9l2 5q-5 3-11 1Z"/>
<path class="p-one" d="M7 27 29.2 6.6Q32 4 34.8 6.6L57 27Q59 29 59 32V53Q59 59 53 59H11Q5 59 5 53V32Q5 29 7 27Z"/>
<path class="p-one-shade" d="M48 32h11v21q0 6-6 6h-9q4-2 4-8Z"/>
<path class="p-roof" d="M29.2 6.6Q32 4 34.8 6.6L57 27Q59 29 59 32H5Q5 29 7 27Z"/>
<path class="p-roof-shade" d="M34.8 6.6 57 27Q59 29 59 32H48L32 5Q33.6 5.4 34.8 6.6Z"/>
${eye(23)}${eye(41)}</g>`;
}

/** A word on the wall of its room. */
const label = (x: number, y: number, words: string, kind = "") => `<text class="p-label${kind}" x="${x}" y="${y}">${escapeHtml(words)}</text>`;

const cloud = (x: number, y: number, size: number) =>
  `<path class="p-cloud" transform="translate(${x} ${y}) scale(${size})" d="M12 40a14 14 0 0 1 2-28 22 22 0 0 1 41-4 17 17 0 0 1 27 12 10 10 0 0 1-2 20Z"/>`;

const stars = [[-60, 30], [40, 60], [92, 158], [150, 40], [212, 92], [470, 36], [548, 112], [612, 54], [652, 150], [760, 70], [880, 130]]
  .map(([x, y], at) => `<circle class="p-star" cx="${x}" cy="${y}" r="${at % 3 ? 1.8 : 2.8}"/>`)
  .join("");

export function picture({ picTitle, picDesc, pic }: Strings): string {
  return `<svg class="picture" viewBox="0 0 680 600" preserveAspectRatio="xMidYMax slice" role="img" aria-labelledby="pic-title pic-desc" xmlns="http://www.w3.org/2000/svg">
<title id="pic-title">${escapeHtml(picTitle)}</title><desc id="pic-desc">${escapeHtml(picDesc)}</desc>
${stars}
<circle class="p-sun" cx="86" cy="96" r="42"/>
${cloud(486, 70, 1.3)}${cloud(150, 20, 0.8)}
<path class="p-hill-far" d="M-2400 440Q-1500 350-900 430T-200 420Q-60 360 90 410T430 372T760 400T1400 380T2800 400V600H-2400Z"/>
<path class="p-hill" d="M-2400 500Q-1400 450-700 496T130 470T560 440T1100 470T2800 460V600H-2400Z"/>
<path class="p-trunk" d="M58 430h12v100H58Z"/><path class="p-tree" d="M64 300c34 0 52 26 46 54 18 12 20 44-4 58-20 14-64 14-84 0-24-14-22-46-4-58-6-28 12-54 46-54Z"/><path class="p-tree-shade" d="M72 301c28 4 43 28 38 53 18 12 20 44-4 58-14 9-34 12-52 10 40-10 52-32 42-54 8-28-4-54-24-67Z"/>

<path class="p-brick" d="M430 120h38v78h-38Z"/><path class="p-brick-shade" d="M455 120h13v78h-13Z"/><path class="p-ink" d="M424 112h50v12h-50Z"/>
<path class="p-wall" d="M140 246h380v286H140Z"/>
<path class="p-attic" d="M330 90 522 252H138Z"/>
<path class="p-roof" d="M330 62 558 254q6 8-4 10h-20L330 92 126 264h-20q-10-2-4-10Z"/>
<path class="p-roof-shade" d="M330 62 558 254q6 8-4 10h-20L330 92Z"/>

<path class="p-room1" d="M154 262h170v124H154Z"/><path class="p-room2" d="M336 262h170v124H336Z"/>
<path class="p-room3" d="M154 398h170v122H154Z"/><path class="p-room4" d="M336 398h170v122H336Z"/>
<path class="p-floor" d="M154 378h170v8H154ZM336 378h170v8H336ZM154 512h170v8H154ZM336 512h170v8H336Z"/>

<path class="p-wood" d="M262 236h116v8H262Z"/>
<path class="p-book1" d="M276 196h14v40h-14Z"/><path class="p-book2" d="M292 190h12v46h-12Z"/><path class="p-book3" d="M306 200h16v36h-16Z"/><path class="p-book1" d="M324 194h12v42h-12Z"/><path class="p-book2" d="m340 200 13-4 11 38-13 4Z"/>
${label(330, 178, pic.attic, " p-on-dark")}

${label(239, 285, pic.edits)}
<path class="p-wood" d="M232 350h82v7h-82ZM240 357h6v21h-6ZM302 357h6v21h-6Z"/>
<path class="p-ink" d="M258 312h46q3 0 3 3v32h-52v-32q0-3 3-3Z"/><path class="p-code1" d="M261 320h20v3h-20ZM266 334h17v3h-17Z"/><path class="p-code2" d="M261 327h32v3h-32Z"/><path class="p-line-thin" d="M250 349h62"/>
${dweller(172, 317, 3, 1.5)}

${label(421, 285, pic.runs)}
<path class="p-glass" d="M350 372v-34q0-36 38-36t38 36v34Z"/>
<path class="p-gear" d="m384 318 2-7h7l2 7 6 3 6-4 5 5-4 6 3 6 7 2v7l-7 2-3 6 4 6-5 5-6-4-6 3-2 7h-7l-2-7-6-3-6 4-5-5 4-6-3-6-7-2v-7l7-2 3-6-4-6 5-5 6 4Z"/><circle class="p-room2" cx="389.5" cy="339.5" r="9"/>
<path class="p-wood" d="M342 372h92v7h-92Z"/>
${dweller(440, 317, -3, 0.5)}

${label(239, 421, pic.keeps)}
<path class="p-safe-shade" d="M170 436h76q4 0 4 4v72h-84v-72q0-4 4-4Z"/><path class="p-safe" d="M175 444h60v60h-60Z"/>
<path class="p-line" d="M205 454v40M185 474h40"/><circle class="p-safe-shade" cx="205" cy="474" r="12"/><circle class="p-lamp" cx="205" cy="474" r="5"/>
${dweller(256, 451, -1, 1.5)}

${label(421, 421, pic.asks)}
<path class="p-ink" d="M450 432h46v80h-46Z"/><path class="p-door" d="M455 437h36v75h-36Z"/><path class="p-door-shade" d="M461 444h24v24h-24ZM461 476h24v28h-24Z"/><circle class="p-lamp" cx="460" cy="474" r="3"/>
${dweller(352, 451, 3.4, 0)}
<g transform="rotate(-8 424 490)"><path class="p-white" d="M406 478h36v24h-36Z"/><path class="p-line-thin" d="m406 478 18 14 18-14M406 478h36v24h-36Z"/></g>

<path class="p-ground" d="M-2400 520H2800v500H-2400Z"/>
<path class="p-path" d="M498 520h34q-2 44-46 80L330 1020H-60L390 600q84-40 108-80Z"/>
<g transform="translate(-26 0)"><g transform="translate(0 -14)"><path class="p-fox" d="M588 452q-6-22 0-34 12 4 20 16h16q8-12 20-16 6 12 0 34 4 30-28 42-32-12-28-42Z"/><path class="p-fox-light" d="M589 460q14 0 27 20 13-20 27-20 0 24-27 34-27-10-27-34Z"/><circle class="p-ink" cx="604" cy="456" r="3.6"/><circle class="p-ink" cx="628" cy="456" r="3.6"/><path class="p-ink" d="M610 482h12l-6 8Z"/></g>
<path class="p-hedge" d="M552 526q-2-26 18-28 6-16 24-10 12-10 24-2 16-10 28 2 18-6 24 10 20 0 20 28Z"/><path class="p-hedge-shade" d="M552 526q0-8 3-14 60 8 132 0 3 6 3 14Z"/></g>
<path class="p-hedge" d="M98 528q-4-26 18-28 8-14 24-6 18-2 18 18 8 4 6 16Z"/>
${label(586, 558, pic.outside, " p-outside")}
</svg>`;
}

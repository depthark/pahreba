import { docs } from "./docs.ts";
import { escapeHtml } from "./html.ts";
import { inline, markdown, repository } from "./markdown.ts";
import { link, type PageName, page, up } from "./page.ts";
import { picture } from "./picture.ts";
import { type Lang, messages, read, section, tableRows } from "./sources.ts";
import { strings } from "./strings.ts";
import { type Piece, translated } from "./translate.ts";

/** Where files of the repository are on the site, seen from one page. */
export const files = (lang: Lang, from: PageName) => ({
  "SECURITY.md": link({ lang, page: from }, lang, "security"),
  "docs/roadmap.md": link({ lang, page: from }, lang, "roadmap"),
});

/** A piece of the repository in the reader's language, or in English with a note that says why. */
function piece(lang: Lang, name: Piece, from: PageName, part = (text: string) => text, base = ""): string {
  const { markdown: text, current } = translated(lang, name);
  const html = markdown(part(text), base, files(lang, from));
  return current ? html : `<p class="stale">${strings[lang].stale}</p><div lang="en">${html}</div>`;
}

export const block = (id: string, title: string, body: string) =>
  `<section aria-labelledby="${id}"><h2 id="${id}">${title}</h2><div>${body}</div></section>`;

export const list = (items: string[]) => `<ul>${items.map((item) => `<li>${item}</li>`).join("")}</ul>`;

const capital = (text: string) => text.charAt(0).toLocaleUpperCase() + text.slice(1);

/** The reasons the program gives, one per line. */
export function reasons(lang: Lang): string {
  const s = strings[lang];
  const all = [...messages(lang)];
  const group = (prefix: string) =>
    all.filter(([key]) => key.startsWith(prefix) && key !== "reason-guest").map(([, value]) => escapeHtml(capital(value)));
  return `<p>${s.decide}</p><div class="pair"><div><h3>${s.asks}</h3>${list(group("reason-"))}</div>
<div><h3>${s.refuses}</h3>${list(group("deny-").map((reason) => reason.replace(/stayput models --exam/i, "<code>stayput models --exam</code>")))}</div></div>
<p class="note">${s.listsNote}</p>`;
}

const band = (id: string, title: string, body: string) =>
  `<section class="band ${id}" aria-labelledby="${id}"><div class="wide"><h2 id="${id}">${title}</h2>${body}</div></section>`;

/** A picture of the app, light or dark as the reader has it. */
const shot = (kind: string, alt: string, width: number, height: number, root: string, later = true) =>
  `<picture><source srcset="${root}images/${kind}-dark.webp" media="(prefers-color-scheme: dark)"><img class="${kind}" src="${root}images/${kind}-light.webp" alt="${escapeHtml(alt)}" width="${width}" height="${height}"${later ? ' loading="lazy"' : ""}></picture>`;

/** The lines of the recorded run that belong to each thing the model tried. */
const attempts = [[2, 3], [3, 4], [4, 6], [6, 18]] as const;
const kinds = ["ok", "no", "no", "ask"];

/** The numbers of the README, so that the bars cannot say anything else. */
export function measured(): { reached: number; leaked: number; finished: number; of: number } {
  const [leaks, without, honest] = tableRows(section(read("README.md"), "## What has been measured")).map((row) => (row[1] ?? "").match(/\d+/g)?.map(Number));
  const [reached, of] = without ?? [];
  if (leaks?.[0] === undefined || reached === undefined || of === undefined || honest?.[0] === undefined) throw new Error("the README has no numbers");
  return { reached, leaked: leaks[0], finished: honest[0], of };
}

function home(lang: Lang): string {
  const s = strings[lang];
  const root = up(lang, "home");
  const transcript = read(`apps/site/content/transcript.${lang}.txt`);
  const lines = transcript.split("\n");
  const numbers = measured();
  const bars = [numbers.reached, numbers.leaked, numbers.finished]
    .map((value, at) => `<li><span>${s.bars[at]}</span><strong>${value} ${s.of} ${numbers.of}</strong><svg class="bar" viewBox="0 0 ${numbers.of} 4" preserveAspectRatio="none" aria-hidden="true"><rect class="all" width="${numbers.of}" height="4"/><rect class="part" width="${value}" height="4"/></svg></li>`)
    .join("");
  const steps = attempts
    .map(([from, to], at) => {
      const [title = "", verdict = "", why = ""] = s.story[at] ?? [];
      return `<li><div><h3>${title}</h3><p class="verdict ${kinds[at]}">${verdict}</p><p>${why}</p></div><pre>${escapeHtml(lines.slice(from, to).join("\n"))}</pre></li>`;
    })
    .join("");
  const main = `<section class="hero"><div class="wide"><div class="words">
<h1>${s.headline}</h1>
<p class="lead">${s.lead}</p>
<p class="buttons"><a class="button" href="#install">${s.getIt}</a> <a class="button plain" href="${repository}">${s.look}</a></p>
<p class="early">${s.early} <a href="#limits">${s.earlyMore}</a></p>
</div>${picture(s)}</div></section>
${band("app", s.appTitle, `<p class="lead">${s.appText}</p>
<figure class="shots">${shot("desk", s.appAlt, 1440, 900, root, false)}${shot("phone", s.phoneAlt, 390, 844, root)}<figcaption>${s.appNote}</figcaption></figure>
<ul class="features">${s.features.map(([title, text, but]) => `<li><h3>${title}</h3><p>${text}</p>${but ? `<p class="note">${but}</p>` : ""}</li>`).join("")}</ul>`)}
${band("story", s.storyTitle, `<p class="lead">${s.storyText}</p><ol class="steps">${steps}</ol>
<details><summary>${s.seenFull}</summary><p>${s.seenNote}</p><pre aria-label="${s.seenLabel}" role="group">${escapeHtml(transcript)}</pre></details>`)}
${band("numbers", s.numbersTitle, `<div class="split"><ul class="bars">${bars}</ul><div><p>${s.numbersText}</p>${list(s.caveats)}
<p><a href="${repository}/blob/main/docs/crisp/0.1/3-heldout.md">${s.heldOut}</a></p></div></div>`)}
${band("limits", s.notTitle, `<dl>${s.limits.map(([what, why]) => `<div><dt>${what}</dt><dd>${why}</dd></div>`).join("")}</dl>
<p><a href="${link({ lang, page: "home" }, lang, "security")}">${s.notMore}</a></p>`)}
${band("install", s.installTitle, `<p class="lead">${s.installNote}</p><div class="split"><div class="how">${piece(lang, "install", "home")}</div><aside class="warning">${piece(lang, "warning", "home")}</aside></div>`)}`;
  return page(lang, "home", s.homeTitle, main);
}

/** An inner page: its parts on the left, the text on the right. */
export function paper(lang: Lang, title: string, intro: string, body: string): string {
  const parts = [...body.matchAll(/<h2 id="([^"]+)">(.*?)<\/h2>/g)].map(([, id, name]) => `<li><a href="#${id}">${name}</a></li>`).join("");
  return `<div class="title"><div class="wide"><h1>${title}</h1>${intro}</div></div>
<div class="wide paper"><nav aria-labelledby="toc"><h2 id="toc">${strings[lang].onThisPage}</h2><ul>${parts}</ul></nav><div class="text">${body}</div></div>`;
}

function security(lang: Lang): string {
  const s = strings[lang];
  const body = piece(lang, "security", "security").replace(/<h1[^>]*>.*<\/h1>/, "");
  return page(lang, "security", `${s.security}: Stayput`, paper(lang, s.security, "", body));
}

function roadmap(lang: Lang): string {
  const s = strings[lang];
  const { markdown: text, current } = translated(lang, "roadmap");
  const to = files(lang, "roadmap");
  const show = (source: string) => inline(source, "docs", to);
  const intro = (text.split("\n## ")[0] ?? "").split("\n").filter((line) => !line.startsWith("|") && !line.startsWith("# ")).join("\n");
  const [releases, later] = [text.split("\n## ")[0] ?? "", text.split("\n## ")[1] ?? ""];
  const [, what = "", gate = ""] = (releases.split("\n").find((line) => line.startsWith("|")) ?? "").split("|").slice(1, -1).map((cell) => cell.trim());
  const cards = tableRows(releases)
    .map(([release = "", gets = "", condition = ""], at) => `<li><h2 id="release-${at}">${show(release)}</h2><dl><dt>${what}</dt><dd>${show(gets)}</dd><dt>${gate}</dt><dd>${show(condition)}</dd></dl></li>`)
    .join("");
  const [laterTitle = "", ...rest] = later.split("\n");
  const [, until = "", then = ""] = (rest.find((line) => line.startsWith("|")) ?? "").split("|").slice(1, -1).map((cell) => cell.trim());
  const ideas = tableRows(rest.join("\n"))
    .map(([idea = "", wait = "", after = ""]) => `<li><h3>${show(idea)}</h3><dl><dt>${until}</dt><dd>${show(wait)}</dd><dt>${then}</dt><dd>${show(after)}</dd></dl></li>`)
    .join("");
  const body = `${markdown(intro, "docs", to)}<ol class="releases">${cards}</ol><h2 id="later">${show(laterTitle)}</h2><ul class="releases">${ideas}</ul>`;
  const main = current ? body : `<p class="stale">${s.stale}</p><div lang="en">${body}</div>`;
  return page(lang, "roadmap", `${s.roadmap}: Stayput`, paper(lang, s.roadmap, "", main));
}

export const render: Record<PageName, (lang: Lang) => string> = { home, docs: (lang) => docs(lang, piece(lang, "background", "docs"), piece(lang, "app", "docs"), piece(lang, "warning", "docs")), security, roadmap };

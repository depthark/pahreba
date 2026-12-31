import { escapeHtml } from "./html.ts";
import { inline, markdown, repository } from "./markdown.ts";
import { type PageName, link, page } from "./page.ts";
import { picture } from "./picture.ts";
import { type Lang, messages, read, section, tableRows } from "./sources.ts";
import { strings } from "./strings.ts";
import { docs } from "./docs.ts";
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
function reasons(lang: Lang): string {
  const s = strings[lang];
  const all = [...messages(lang)];
  const group = (prefix: string) =>
    all.filter(([key]) => key.startsWith(prefix) && key !== "reason-guest").map(([, value]) => escapeHtml(capital(value)));
  return `<div class="pair"><div><h3>${s.asks}</h3>${list(group("reason-"))}</div>
<div><h3>${s.refuses}</h3>${list(group("deny-").map((reason) => reason.replace(/pahreba models --exam/i, "<code>pahreba models --exam</code>")))}</div></div>
<p class="note">${s.listsNote}</p>`;
}

/** The nth section of the second level, so that a translation needs no matching heading. */
export function nthSection(text: string, at: number): string {
  const headings = text.split("\n").filter((line) => line.startsWith("## "));
  const heading = headings[at];
  if (heading === undefined) throw new Error(`no section ${at}`);
  return section(text, heading);
}

function home(lang: Lang): string {
  const s = strings[lang];
  const limits = read("SECURITY.md").split("\n").filter((line) => line.startsWith("## "));
  const at = limits.indexOf("## What Pahreba does not protect against");
  if (at < 0) throw new Error("SECURITY.md has no list of limits");
  const transcript = read(`apps/site/content/transcript.${lang}.txt`);
  const main = `<div class="hero">
<div>
<h1>Pahreba</h1>
<p class="lead">${s.lead}</p>
<div class="warning">${piece(lang, "warning", "home")}</div>
<p class="promise-label">${s.promiseTitle}</p>
<p class="promise">${s.promise}</p>
<p class="note">${s.promiseNote}</p>
</div>
<figure>${picture(s)}</figure>
</div>
${block("guard", s.decideTitle, `<p>${s.decide}</p>${reasons(lang)}`)}
${block("run", s.seenTitle, `<p>${s.seen}</p><figure><pre aria-label="${s.seenLabel}" role="group">${escapeHtml(transcript)}</pre><figcaption class="note">${s.seenNote}</figcaption></figure>`)}
${block("measured", s.measuredTitle, `<p>${s.how}</p><div class="results">${piece(lang, "measured", "home")}</div>${list(s.caveats)}
<p><a href="${repository}/blob/main/docs/crisp/0.1/3-heldout.md">${s.heldOut}</a></p>`)}
${block("limits", s.notTitle, `<div class="limits">${piece(lang, "security", "home", (text) => nthSection(text, at))}</div><p><a href="${link({ lang, page: "home" }, lang, "security")}">${s.notMore}</a></p>`)}
${block("install", s.installTitle, `<p>${s.installNote}</p>${piece(lang, "install", "home")}`)}`;
  return page(lang, "home", s.homeTitle, main);
}

function security(lang: Lang): string {
  const s = strings[lang];
  const body = piece(lang, "security", "security").replace(/<h1[^>]*>.*<\/h1>/, "");
  return page(lang, "security", `${s.security}: Pahreba`, `<article class="prose"><h1>${s.security}</h1>${body}</article>`);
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
    .map(([release = "", gets = "", condition = ""]) => `<li><h2>${show(release)}</h2><dl><dt>${what}</dt><dd>${show(gets)}</dd><dt>${gate}</dt><dd>${show(condition)}</dd></dl></li>`)
    .join("");
  const [laterTitle = "", ...rest] = later.split("\n");
  const [, until = "", then = ""] = (rest.find((line) => line.startsWith("|")) ?? "").split("|").slice(1, -1).map((cell) => cell.trim());
  const ideas = tableRows(rest.join("\n"))
    .map(([idea = "", wait = "", after = ""]) => `<li><h3>${show(idea)}</h3><dl><dt>${until}</dt><dd>${show(wait)}</dd><dt>${then}</dt><dd>${show(after)}</dd></dl></li>`)
    .join("");
  const body = `${markdown(intro, "docs", to)}<ol class="releases">${cards}</ol><h2>${show(laterTitle)}</h2><ul class="releases">${ideas}</ul>`;
  const main = current ? body : `<p class="stale">${s.stale}</p><div lang="en">${body}</div>`;
  return page(lang, "roadmap", `${s.roadmap}: Pahreba`, `<article class="prose"><h1>${s.roadmap}</h1>${main}</article>`);
}

export const render: Record<PageName, (lang: Lang) => string> = { home, docs: (lang) => docs(lang, piece(lang, "background", "docs"), piece(lang, "app", "docs"), piece(lang, "warning", "docs")), security, roadmap };

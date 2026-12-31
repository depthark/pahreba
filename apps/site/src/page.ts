import { escapeHtml } from "./html.ts";
import { repository } from "./markdown.ts";
import { type Lang, langs } from "./sources.ts";
import { strings } from "./strings.ts";

export const pageNames = ["home", "docs", "security", "roadmap"] as const;
export type PageName = (typeof pageNames)[number];

/** Folder of a page, from the root of the site. */
export const folder = (lang: Lang, page: PageName) => `${lang === "en" ? "" : `${lang}/`}${page === "home" ? "" : `${page}/`}`;

/** Relative, so that the site works under any address. */
export function link(from: { lang: Lang; page: PageName }, lang: Lang, page: PageName): string {
  const up = "../".repeat(folder(from.lang, from.page).split("/").length - 1);
  return `${up}${folder(lang, page)}` || "./";
}

export const up = (lang: Lang, page: PageName) => "../".repeat(folder(lang, page).split("/").length - 1);

export const policy = "default-src 'none'; style-src 'self'; img-src 'self'; base-uri 'none'; form-action 'none'";

export function page(lang: Lang, name: PageName, title: string, main: string): string {
  const s = strings[lang];
  const here = { lang, page: name };
  const nav = pageNames
    .map((to) => `<li><a href="${link(here, lang, to)}"${to === name ? ' aria-current="page"' : ""}>${s[to]}</a></li>`)
    .join("");
  const languages = langs
    .map((to) => `<li><a href="${link(here, to, name)}" hreflang="${to}" lang="${to}"${to === lang ? ' aria-current="true"' : ""}>${strings[to].name}</a></li>`)
    .join("");
  return `<!doctype html>
<html lang="${lang}">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${policy}">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="referrer" content="no-referrer">
<meta name="color-scheme" content="light dark">
<title>${escapeHtml(title)}</title>
<meta name="description" content="${escapeHtml(s.homeDescription)}">
<link rel="icon" href="${up(lang, name)}fire.svg" type="image/svg+xml">
<link rel="stylesheet" href="${up(lang, name)}style.css">
</head>
<body class="${name}">
<a class="skip" href="#content">${s.skip}</a>
<header class="top">
<a class="brand" href="${link(here, lang, "home")}">Pahreba</a>
<nav aria-label="${s.nav}"><ul>${nav}</ul></nav>
<nav aria-label="${s.languages}" class="languages"><ul>${languages}</ul></nav>
</header>
<main id="content" tabindex="-1">
${main}
</main>
<footer><p>${s.footer}</p><p><a href="${repository}">${s.source}</a></p></footer>
</body>
</html>
`;
}

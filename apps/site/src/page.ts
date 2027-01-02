import { escapeHtml } from "./html.ts";
import { repository, site } from "./markdown.ts";
import { s } from "./strings.ts";

export const pageNames = ["home", "docs", "security", "roadmap"] as const;
export type PageName = (typeof pageNames)[number];

/** Folder of a page, from the root of the site. */
export const folder = (page: PageName) => (page === "home" ? "" : `${page}/`);

/** From a page to the root of the site. Relative, so that the site works under any address. */
export const up = (page: PageName) => (page === "home" ? "" : "../");

export const link = (from: PageName, to: PageName) => `${up(from)}${folder(to)}` || "./";

export const policy = "default-src 'none'; style-src 'self'; img-src 'self'; font-src 'self'; base-uri 'none'; form-action 'none'";

export function page(name: PageName, title: string, main: string): string {
  const items = (names: readonly PageName[]) =>
    names.map((to) => `<li><a href="${link(name, to)}"${to === name ? ' aria-current="page"' : ""}>${s[to]}</a></li>`).join("");
  const root = up(name);
  return `<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="${policy}">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="referrer" content="no-referrer">
<meta name="color-scheme" content="light dark">
<title>${escapeHtml(title)}</title>
<meta name="description" content="${escapeHtml(s.homeDescription)}">
<meta property="og:title" content="${escapeHtml(title)}">
<meta property="og:description" content="${escapeHtml(s.homeDescription)}">
<meta property="og:image" content="${site}images/card.png">
<link rel="icon" href="${root}mark.svg" type="image/svg+xml">
<link rel="preload" href="${root}fonts/gabarito-latin.woff2" as="font" type="font/woff2" crossorigin>
<link rel="stylesheet" href="${root}style.css">
</head>
<body class="${name}">
<a class="skip" href="#content">${s.skip}</a>
<header class="top">
<a class="brand" href="${link(name, "home")}"><img src="${root}mark.svg" alt="" width="36" height="36">Stayput</a>
<nav aria-label="${s.nav}"><ul>${items(pageNames.slice(1))}<li><a href="${repository}">GitHub</a></li></ul></nav>
</header>
<main id="content" tabindex="-1">
${main}
</main>
<footer><div class="wide"><p class="brand"><img src="${root}mark.svg" alt="" width="36" height="36">Stayput</p>
<ul>${items(pageNames)}<li><a href="${repository}">${s.source}</a></li></ul>
<p>${s.licence}<br>${s.colophon}</p></div></footer>
</body>
</html>
`;
}

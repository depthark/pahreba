// Markdown of the repository as HTML of the site: links are turned to pages of the site or to the
// file on GitHub, raw HTML is not passed through.
import { posix } from "node:path";

export const repository = "https://github.com/depthark/stayput";
/** Where the site is published. Only the picture for links in other places needs the whole address. */
export const site = "https://depthark.github.io/stayput/";

/** `from` is the folder of the file the text is from; `to` maps repository files to pages. */
export function markdown(source: string, from = "", to: Record<string, string> = {}): string {
  const html = Bun.markdown.html(source, { headings: { ids: true }, noHtmlBlocks: true, noHtmlSpans: true });
  return html.replace(/href="([^"]*)"/g, (_, target: string) => {
    if (/^([a-z]+:|#)/i.test(target)) return `href="${target}"`;
    const file = posix.join(from, target);
    return `href="${to[file] ?? `${repository}/blob/main/${file}`}"`;
  });
}

export const inline = (source: string, from = "", to: Record<string, string> = {}) =>
  markdown(source, from, to).trim().replace(/^<p>([\s\S]*)<\/p>$/, "$1");

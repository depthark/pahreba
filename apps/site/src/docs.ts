// The documentation page. Command lines and the words to type come from the program's own texts.

import { type DocStrings, docStrings } from "./docs-strings.ts";
import { escapeHtml } from "./html.ts";
import { link, page } from "./page.ts";
import { block, list, paper, reasons } from "./pages.ts";
import { commands, type Lang, message, messages, options } from "./sources.ts";
import { strings } from "./strings.ts";

/** "stayput undo: take back the newest change" is a term and what it does. */
function entry(line: string): string {
  const at = line.indexOf(": ");
  return at < 0 ? `<dt><code>${escapeHtml(line)}</code></dt>` : `<dt><code>${escapeHtml(line.slice(0, at))}</code></dt><dd>${escapeHtml(line.slice(at + 2))}</dd>`;
}

function commandReference(lang: Lang, d: DocStrings): string {
  const all = messages(lang);
  const lines = (keys: string[]) => keys.map((key) => entry(message(all, key))).join("");
  const each = commands()
    .filter((command) => command.name !== "help")
    .map(({ keys: [first = "", ...own] }) => `<div class="command"><dl>${lines([first])}</dl>${own.length ? `<dl class="own">${lines(own)}</dl>` : ""}</div>`)
    .join("");
  const start = ["help-use-task", "help-use-prompt", "help-use-stdin"];
  return `<p>${d.commandsNote}</p><h3>${d.oneTask}</h3><dl class="lines">${lines(start)}</dl><h3>${d.allCommands}</h3>${each}<h3>${d.everywhere}</h3><dl class="lines">${lines(options())}</dl>`;
}

function approvalWords(lang: Lang, d: DocStrings): string {
  const all = messages(lang);
  const rows = (["word-yes", "word-run", "word-send", "word-open", "word-allow", "word-no", "word-more"] as const)
    .map((key, at) => `<tr><th scope="row"><kbd>${escapeHtml(message(all, key))}</kbd></th><td>${d.words[at]}</td></tr>`)
    .join("");
  return `<table><caption>${d.wordsCaption}</caption><thead><tr><th scope="col">${d.word}</th><th scope="col">${d.when}</th></tr></thead><tbody>${rows}</tbody></table>`;
}

export function docs(lang: Lang, background: string, app: string, warning: string): string {
  const s = strings[lang];
  const d = docStrings[lang];
  const states = ["session-idle", "session-working", "session-blocked", "session-done", "session-error", "session-lost"];
  const all = messages(lang);
  const sections = [
    ["commands", d.commands, commandReference(lang, d)],
    ["guard", s.decideTitle, reasons(lang)],
    ["background", d.background, `${background}<h3>${d.states}</h3><p>${d.statesNote}</p>${list(states.map((key) => escapeHtml(message(all, key))))}`],
    ["app", d.app, app],
    ["models", d.models, d.modelsBody],
    ["undo", d.undo, d.undoBody],
    ["journal", d.journal, d.journalBody],
    ["accessibility", d.accessibility, `${d.accessibilityBody}${approvalWords(lang, d)}${d.accessibilityLimits}`],
  ] as const;
  const body = sections.map(([id, title, part]) => block(id, title, part)).join("\n");
  const intro = `<p class="lead">${d.lead}</p><p><a class="button" href="${link({ lang, page: "docs" }, lang, "home")}#install">${s.installTitle}</a></p>`;
  const main = paper(lang, s.docs, intro, `<div class="warning">${warning}</div>${body}`);
  return page(lang, "docs", `${s.docs}: Stayput`, main);
}

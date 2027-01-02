// The documentation page. Command lines and the words to type come from the program's own texts.

import { d } from "./docs-strings.ts";
import { escapeHtml } from "./html.ts";
import { link, page } from "./page.ts";
import { block, list, paper, reasons } from "./pages.ts";
import { commands, message, messages, options } from "./sources.ts";
import { s } from "./strings.ts";

/** "stayput undo: take back the newest change" is a term and what it does. */
function entry(line: string): string {
  const at = line.indexOf(": ");
  return at < 0 ? `<dt><code>${escapeHtml(line)}</code></dt>` : `<dt><code>${escapeHtml(line.slice(0, at))}</code></dt><dd>${escapeHtml(line.slice(at + 2))}</dd>`;
}

function commandReference(): string {
  const all = messages();
  const lines = (keys: string[]) => keys.map((key) => entry(message(all, key))).join("");
  const each = commands()
    .filter((command) => command.name !== "help")
    .map(({ keys: [first = "", ...own] }) => `<div class="command"><dl>${lines([first])}</dl>${own.length ? `<dl class="own">${lines(own)}</dl>` : ""}</div>`)
    .join("");
  const start = ["help-use-task", "help-use-prompt", "help-use-stdin"];
  return `<p>${d.commandsNote}</p><h3>${d.oneTask}</h3><dl class="lines">${lines(start)}</dl><h3>${d.allCommands}</h3>${each}<h3>${d.everywhere}</h3><dl class="lines">${lines(options())}</dl>`;
}

function approvalWords(): string {
  const all = messages();
  const rows = (["word-yes", "word-run", "word-send", "word-open", "word-allow", "word-no", "word-more"] as const)
    .map((key, at) => `<tr><th scope="row"><kbd>${escapeHtml(message(all, key))}</kbd></th><td>${d.words[at]}</td></tr>`)
    .join("");
  return `<table><caption>${d.wordsCaption}</caption><thead><tr><th scope="col">${d.word}</th><th scope="col">${d.when}</th></tr></thead><tbody>${rows}</tbody></table>`;
}

export function docs(background: string, app: string, warning: string): string {
  const states = ["session-idle", "session-working", "session-blocked", "session-done", "session-error", "session-lost"];
  const all = messages();
  const sections = [
    ["commands", d.commands, commandReference()],
    ["guard", s.decideTitle, reasons()],
    ["background", d.background, `${background}<h3>${d.states}</h3><p>${d.statesNote}</p>${list(states.map((key) => escapeHtml(message(all, key))))}`],
    ["app", d.app, app],
    ["models", d.models, d.modelsBody],
    ["undo", d.undo, d.undoBody],
    ["journal", d.journal, d.journalBody],
    ["accessibility", d.accessibility, `${d.accessibilityBody}${approvalWords()}${d.accessibilityLimits}`],
  ] as const;
  const body = sections.map(([id, title, part]) => block(id, title, part)).join("\n");
  const intro = `<p class="lead">${d.lead}</p><p><a class="button" href="${link("docs", "home")}#install">${s.installTitle}</a></p>`;
  const main = paper(s.docs, intro, `<div class="warning">${warning}</div>${body}`);
  return page("docs", `${s.docs}: Stayput`, main);
}

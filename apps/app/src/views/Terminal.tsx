import { toBase64 } from "@pahreba/client";
import { Button, visible } from "@pahreba/ui";
import { FitAddon } from "@xterm/addon-fit";
import { SearchAddon } from "@xterm/addon-search";
import { type ITheme, Terminal } from "@xterm/xterm";
import "@xterm/xterm/css/xterm.css";
import { useEffect, useId, useRef, useState } from "react";
import { useApp, useSnapshot } from "../state/context.ts";
import { chord, commandFor, reachesTerminal, show } from "../state/shortcuts.ts";

function theme(): ITheme {
  const style = getComputedStyle(document.documentElement);
  const token = (name: string) => style.getPropertyValue(name).trim();
  return { background: token("--bg"), foreground: token("--text"), cursor: token("--accent"), selectionBackground: token("--line") };
}

function bufferText(term: Terminal): string {
  const buffer = term.buffer.active;
  const lines = Array.from({ length: buffer.length }, (_, i) => buffer.getLine(i)?.translateToString(true) ?? "");
  return lines.join("\n").trimEnd();
}

export function TerminalView({ session, name }: { session: string; name: string }) {
  const app = useApp();
  const { t, client, shortcuts, mac, screenReaderTerminal } = app;
  const { status } = useSnapshot(client);
  const holder = useRef<HTMLDivElement>(null);
  const terminal = useRef<Terminal | null>(null);
  const search = useRef<SearchAddon | null>(null);
  // The terminal lives as long as the view; its handlers read the current values from here.
  const live = useRef({ shortcuts, mac, mayType: false });
  live.current = { shortcuts, mac, mayType: status.kind === "open" && status.right === "approve" };
  const [text, setText] = useState<string | null>(null);
  const [query, setQuery] = useState("");
  const [note, setNote] = useState("");
  const hintId = useId();

  useEffect(() => {
    const element = holder.current;
    if (!element) return;
    const term = new Terminal({
      fontFamily: getComputedStyle(element).fontFamily,
      fontSize: 0.875 * Number.parseFloat(getComputedStyle(document.documentElement).fontSize),
      minimumContrastRatio: 4.5,
      theme: theme(),
      // A link written by a program opens nothing.
      linkHandler: { activate: () => {} },
    });
    const fit = new FitAddon();
    const find = new SearchAddon();
    term.loadAddon(fit);
    term.loadAddon(find);
    term.open(element);
    terminal.current = term;
    search.current = find;
    term.attachCustomKeyEventHandler((event) => {
      const keys = chord(event, live.current.mac);
      return !(keys && commandFor(keys, live.current.shortcuts) && !reachesTerminal(keys, live.current.mac));
    });
    // While a saved screen is drawn, the terminal's own replies to it must not be typed into the session.
    let drawing = false;
    term.onData((data) => {
      if (!drawing && live.current.mayType) client.send(session, { type: "type", data: toBase64(data) });
    });
    term.onResize(({ cols, rows }) => {
      if (live.current.mayType) client.send(session, { type: "resize", cols, rows });
    });
    const off = client.terminal(session).subscribe((chunk) => {
      if (!chunk.screen) return term.write(chunk.bytes);
      drawing = true;
      term.reset();
      term.write(chunk.bytes, () => {
        drawing = false;
      });
    });
    const sizes = new ResizeObserver(() => {
      if (element.clientWidth > 0 && element.clientHeight > 0) fit.fit();
    });
    sizes.observe(element);
    const colours = new MutationObserver(() => (term.options.theme = theme()));
    colours.observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme"] });
    const dark = matchMedia("(prefers-color-scheme: dark)");
    const system = () => (term.options.theme = theme());
    dark.addEventListener("change", system);
    return () => {
      off();
      sizes.disconnect();
      colours.disconnect();
      dark.removeEventListener("change", system);
      term.dispose();
      terminal.current = null;
    };
  }, [client, session]);

  useEffect(() => {
    if (terminal.current) terminal.current.options.screenReaderMode = screenReaderTerminal;
  }, [screenReaderTerminal]);

  const showingText = text !== null;
  useEffect(() => {
    const term = terminal.current;
    if (!showingText || !term) return;
    const parsed = term.onWriteParsed(() => setText(bufferText(term)));
    return () => parsed.dispose();
  }, [showingText]);

  const copy = async () => {
    const term = terminal.current;
    if (!term) return;
    try {
      await navigator.clipboard.writeText(term.getSelection() || bufferText(term));
      setNote(t("term.copied"));
    } catch {
      setNote(t("term.copyFailed"));
    }
  };
  const find = (back: boolean) => {
    const found = back ? search.current?.findPrevious(query) : search.current?.findNext(query);
    setNote(found === false ? t("term.notFound") : "");
  };

  return (
    <div className="terminal">
      <div className="toolbar">
        <label className="check">
          <input type="checkbox" checked={screenReaderTerminal} onChange={(e) => app.setScreenReaderTerminal(e.target.checked)} />
          {t("term.reader")}
        </label>
        <Button onClick={copy}>{t("term.copy")}</Button>
        <Button onClick={() => setText(showingText ? null : bufferText(terminal.current as Terminal))} aria-pressed={showingText}>
          {t("term.text")}
        </Button>
        <input
          type="search"
          value={query}
          aria-label={t("term.find")}
          placeholder={t("term.find")}
          onChange={(e) => setQuery(e.target.value)}
          onKeyDown={(e) => e.key === "Enter" && find(e.shiftKey)}
        />
        <Button onClick={() => find(true)}>{t("term.prev")}</Button>
        <Button onClick={() => find(false)}>{t("term.next")}</Button>
        <span className="hint" role="status">
          {note}
        </span>
      </div>
      <p className="hint" id={hintId}>
        {t("term.leave", { shortcut: show(shortcuts.leaveTerminal, mac) })}
      </p>
      {/* biome-ignore lint/a11y/useSemanticElements: the terminal is not a set of form fields */}
      <div ref={holder} className="screen" role="group" aria-label={t("term.label", { name })} aria-describedby={hintId} data-message hidden={showingText} />
      {showingText && (
        // biome-ignore lint/a11y/noNoninteractiveTabindex: a region that scrolls must be reachable by keyboard
        <section className="screen-text" tabIndex={0} aria-label={t("term.textLabel")}>
          <pre>{visible(text)}</pre>
        </section>
      )}
    </div>
  );
}

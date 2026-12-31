import { Button, Foreign, oneLine } from "@pahreba/ui";
import { useCallback, useEffect, useId, useRef, useState } from "react";
import { type Block, type FileDiff, type Line, parseDiff } from "../lib/diff.ts";
import { useApp, useSnapshot } from "../state/context.ts";

type Result = { files: FileDiff[]; cut: boolean } | { error: string } | null;

function NoteForm({ file, line, session, onDone }: { file: string; line: Line; session: string; onDone: (sent: boolean) => void }) {
  const { t, client } = useApp();
  const [text, setText] = useState("");
  const [failed, setFailed] = useState(false);
  const id = useId();
  const number = line.new ?? line.old ?? 0;
  return (
    <form
      className="note-form"
      onSubmit={(e) => {
        e.preventDefault();
        if (!text.trim()) return;
        // Only the place is named, never the line itself: text of a file must not arrive as the person's words.
        const key = line.new === null ? "changes.messageRemoved" : "changes.message";
        const message = t(key, { line: number, file: oneLine(file), note: text });
        if (client.send(session, { type: "say", text: message, when: "now" })) onDone(true);
        else setFailed(true);
      }}
    >
      <label htmlFor={id}>{t("changes.noteLabel", { line: number, file: oneLine(file) })}</label>
      {/* biome-ignore lint/a11y/noAutofocus: the person has just asked for this field */}
      <input id={id} autoFocus value={text} onChange={(e) => setText(e.target.value)} onKeyDown={(e) => e.key === "Escape" && onDone(false)} />
      <Button type="submit" look="primary">
        {t("changes.noteSend")}
      </Button>
      <Button onClick={() => onDone(false)}>{t("session.cancel")}</Button>
      <span role="status" className="warning">
        {failed ? t("msg.notSent") : ""}
      </span>
    </form>
  );
}

function BlockTable({ file, block, session, mayWork }: { file: string; block: Block; session: string; mayWork: boolean }) {
  const { t, announce } = useApp();
  // One tab stop for each block; arrows move between its lines.
  const [current, setCurrent] = useState(0);
  const [noting, setNoting] = useState<number | null>(null);
  const table = useRef<HTMLTableElement>(null);
  const button = (index: number) => table.current?.querySelectorAll<HTMLButtonElement>("button.line")[index];
  const move = (index: number) => {
    const next = Math.min(block.lines.length - 1, Math.max(0, index));
    setCurrent(next);
    button(next)?.focus();
  };
  return (
    <table ref={table} className="diff">
      <caption>
        {t("changes.block", { line: block.new || block.old })} <Foreign text={block.heading} />
      </caption>
      <thead className="sr-only">
        <tr>
          <th scope="col">{t("changes.old")}</th>
          <th scope="col">{t("changes.new")}</th>
          <th scope="col">{t("changes.kind")}</th>
          <th scope="col">{t("changes.content")}</th>
        </tr>
      </thead>
      <tbody>
        {block.lines.map((line, i) => {
          const number = line.new ?? line.old;
          const cell = (value: number | null, mine: boolean) =>
            mine && mayWork ? (
              <button
                type="button"
                className="line"
                tabIndex={i === current ? 0 : -1}
                aria-label={t("changes.note", { line: number ?? 0 })}
                aria-expanded={noting === i}
                onClick={() => setNoting(noting === i ? null : i)}
                onFocus={() => setCurrent(i)}
                onKeyDown={(e) => {
                  if (e.key !== "ArrowDown" && e.key !== "ArrowUp") return;
                  e.preventDefault();
                  move(i + (e.key === "ArrowDown" ? 1 : -1));
                }}
              >
                {value}
              </button>
            ) : (
              value
            );
          // A line of a diff has no identity but its place in the block.
          const key = `${line.kind} ${line.old} ${line.new}`;
          return [
            <tr key={key} className={`line-${line.kind}`}>
              <td className="number">{cell(line.old, line.new === null)}</td>
              <td className="number">{cell(line.new, line.new !== null)}</td>
              <td className="sign">
                <span aria-hidden="true">{line.kind === "added" ? "+" : line.kind === "removed" ? "−" : ""}</span>
                <span className="sr-only">{t(`changes.${line.kind}`)}</span>
              </td>
              <td>
                <Foreign block text={line.text} />
              </td>
            </tr>,
            noting === i && (
              <tr key={`${key} note`}>
                <td colSpan={4}>
                  <NoteForm
                    file={file}
                    line={line}
                    session={session}
                    onDone={(sent) => {
                      setNoting(null);
                      button(i)?.focus();
                      if (sent) announce(t("changes.noteSent"));
                    }}
                  />
                </td>
              </tr>
            ),
          ];
        })}
      </tbody>
    </table>
  );
}

export function Changes({ session }: { session: string }) {
  const { t, client, phone } = useApp();
  const Heading = phone ? "h2" : "h3";
  const { status } = useSnapshot(client);
  const [result, setResult] = useState<Result>(null);
  const open = status.kind === "open";
  const mayWork = status.kind === "open" && status.right !== "read";

  const read = useCallback(async () => {
    setResult(null);
    try {
      const reply = await client.ask({ query: "changes", session });
      if (reply.result === "changes") setResult({ files: parseDiff(reply.diff), cut: reply.cut });
      else setResult({ error: reply.result === "failed" ? t(`error.${reply.code}` as "error.failed") : t("error.failed") });
    } catch (error) {
      setResult({ error: String(error instanceof Error ? error.message : error) });
    }
  }, [client, session, t]);

  useEffect(() => {
    if (open) void read();
  }, [open, read]);

  return (
    <section
      className="changes"
      // biome-ignore lint/a11y/noNoninteractiveTabindex: a region that scrolls must be reachable by keyboard
      tabIndex={0}
      aria-label={t("session.changes")}
    >
      <Button onClick={() => void read()}>{t("changes.refresh")}</Button>
      {result === null && <p className="hint">{t("session.loading")}</p>}
      {result && "error" in result && <p className="warning">{t("changes.failed", { why: result.error })}</p>}
      {result && "files" in result && (
        <>
          {result.cut && <p className="warning">{t("changes.cut")}</p>}
          {result.files.length === 0 && <p>{t("changes.none")}</p>}
          {result.files.map((file) => (
            <article key={file.path}>
              <Heading className="file">
                <Foreign text={file.path} />
              </Heading>
              {file.blocks.map((block) => (
                <BlockTable key={`${block.old}-${block.new}`} file={file.path} block={block} session={session} mayWork={mayWork} />
              ))}
            </article>
          ))}
        </>
      )}
    </section>
  );
}

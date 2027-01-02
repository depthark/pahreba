import type { Start } from "@stayput/protocol";
import { Button, Field, oneLine, visible } from "@stayput/ui";
import { useEffect, useId, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { useApp, useSnapshot } from "../state/context.ts";

const AGENTS = { claude: "Claude Code", codex: "Codex", pi: "Pi", opencode: "opencode", gemini: "Gemini CLI" } as const;
/** As `stayput --model` takes them. */
const CLOUDS = { anthropic: "Claude (Anthropic)", openai: "GPT (OpenAI)", google: "Gemini (Google)", "opencode-go": "OpenCode Go (subscription)", opencode: "OpenCode (credit)" } as const;
type Model = "" | "local" | keyof typeof CLOUDS;
type What = "task" | "terminal" | keyof typeof AGENTS;

function what(choice: What, text: string, model: string | null): Start {
  if (choice === "task") return { kind: "task", text, model };
  if (choice === "terminal") return { kind: "terminal", cols: 80, rows: 24 };
  return { kind: "guest", agent: choice, text: text || null };
}

export function NewSession() {
  const { t, client, show } = useApp();
  const { status } = useSnapshot(client);
  const [choice, setChoice] = useState<What>("task");
  const [text, setText] = useState("");
  const [model, setModel] = useState<Model>("");
  const [modelId, setModelId] = useState("");
  const [folder, setFolder] = useState("");
  const [name, setName] = useState("");
  const [worktree, setWorktree] = useState(false);
  const [folders, setFolders] = useState<string[]>([]);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const folderField = useRef<HTMLInputElement>(null);
  const list = useId();
  const open = status.kind === "open";

  useEffect(() => {
    if (!open) return;
    client.ask({ query: "folders" }).then(
      (reply) => {
        if (reply.result !== "folders") return;
        setFolders(reply.folders);
        // Never into a field that the person is in: what they paste would be joined to it.
        // Written at once: a later write could come after they entered it.
        if (document.activeElement !== folderField.current) flushSync(() => setFolder((current) => current || (reply.folders[0] ?? "")));
      },
      // Without the suggestions the folder is typed.
      () => {},
    );
  }, [client, open]);

  const cloud = choice === "task" && model !== "" && model !== "local" ? model : null;
  const start = async () => {
    setBusy(true);
    setError("");
    try {
      const reply = await client.start({ what: what(choice, text.trim(), cloud && modelId.trim() ? `${cloud}:${modelId.trim()}` : model || null), folder, name: name.trim() || null, worktree });
      if (reply.result === "started") show({ kind: "session", session: reply.session });
      else setError(t("new.failed", { why: reply.result !== "failed" ? "" : reply.detail && reply.code === "failed" ? oneLine(reply.detail) : t(`error.${reply.code}` as "error.failed") }));
    } catch {
      setError(t("new.offline"));
    } finally {
      setBusy(false);
    }
  };

  if (status.kind === "open" && status.right === "read") return <p className="padded">{t("conn.readOnly")}</p>;
  return (
    <form
      className="new"
      onSubmit={(e) => {
        e.preventDefault();
        if (!busy) void start();
      }}
    >
      <Field label={t("new.what")}>
        {(id) => (
          <select id={id} value={choice} onChange={(e) => setChoice(e.target.value as What)}>
            <option value="task">{t("new.task")}</option>
            {Object.entries(AGENTS).map(([value, label]) => (
              <option key={value} value={value}>
                {label}
              </option>
            ))}
            {/* A shell can do everything the person can. */}
            {status.kind === "open" && status.right === "approve" && <option value="terminal">{t("new.terminal")}</option>}
          </select>
        )}
      </Field>
      {choice !== "task" && choice !== "terminal" && <p className="banner">{t("session.guest")}</p>}
      {choice !== "terminal" && (
        <Field label={t("new.text")}>
          {(id) => <textarea id={id} data-message rows={4} required={choice === "task"} value={text} onChange={(e) => setText(e.target.value)} />}
        </Field>
      )}
      {choice === "task" && (
        <Field label={t("new.model")} hint={cloud ? t("new.modelHint", { provider: CLOUDS[cloud], key: cloud }) : undefined}>
          {(id, hint) => (
            <select id={id} aria-describedby={hint} value={model} onChange={(e) => setModel(e.target.value as Model)}>
              <option value="">{t("new.model.default")}</option>
              <option value="local">{t("new.model.local")}</option>
              {Object.entries(CLOUDS).map(([value, label]) => (
                <option key={value} value={value}>
                  {label}
                </option>
              ))}
            </select>
          )}
        </Field>
      )}
      {cloud && <Field label={t("new.modelId")}>{(id) => <input id={id} autoCapitalize="none" spellCheck={false} value={modelId} onChange={(e) => setModelId(e.target.value)} />}</Field>}
      <Field label={t("new.folder")} hint={t("new.folderHint")}>
        {(id, hint) => (
          <input ref={folderField} id={id} aria-describedby={hint} required list={list} value={folder} onChange={(e) => setFolder(e.target.value)} />
        )}
      </Field>
      <datalist id={list}>
        {folders.map((path) => (
          <option key={path} value={path}>
            {visible(path)}
          </option>
        ))}
      </datalist>
      <Field label={t("new.name")}>{(id) => <input id={id} value={name} onChange={(e) => setName(e.target.value)} />}</Field>
      <label className="check">
        <input type="checkbox" checked={worktree} onChange={(e) => setWorktree(e.target.checked)} />
        {t("new.worktree")}
      </label>
      <Button type="submit" look="primary" aria-disabled={busy || !open}>
        {busy ? t("new.starting") : t("new.start")}
      </Button>
      <p role="status" className="warning">
        {error}
      </p>
    </form>
  );
}

import type { SessionInfo, SessionState } from "@stayput/protocol";
import { Foreign, oneLine, State } from "@stayput/ui";
import { useState } from "react";
import { useApp, useSnapshot } from "../state/context.ts";
import { kindText } from "./Session.tsx";

const GROUPS = {
  "list.waiting": ["blocked"],
  "list.working": ["working"],
  "list.idle": ["idle"],
  "list.finished": ["done", "error", "lost"],
} as const satisfies Record<string, readonly SessionState[]>;

export function SessionList({ current }: { current: string | null }) {
  const { t, client, show } = useApp();
  const { sessions } = useSnapshot(client);
  const [query, setQuery] = useState("");
  const needle = query.trim().toLocaleLowerCase();
  const found = sessions.filter((s) => [s.name, s.folder, s.title ?? "", kindText(s, t)].some((text) => text.toLocaleLowerCase().includes(needle)));
  const item = (info: SessionInfo) => (
    <li key={info.id}>
      <button type="button" className="row" aria-current={current === info.id || undefined} onClick={() => show({ kind: "session", session: info.id })}>
        <span className="row-name">
          <Foreign text={info.name} />
        </span>
        <State kind={info.state} word={t(`state.${info.state}`)} />
        <span className="row-detail">
          {kindText(info, t)} · {oneLine(info.folder.split("/").pop() ?? info.folder)}
        </span>
      </button>
    </li>
  );
  return (
    <div className="list">
      <input id="session-search" type="search" value={query} aria-label={t("list.search")} placeholder={t("list.search")} onChange={(e) => setQuery(e.target.value)} />
      {found.length === 0 && <p className="hint padded">{t("list.empty")}</p>}
      {Object.entries(GROUPS).map(([title, states]) => {
        const group = found.filter((s) => (states as readonly SessionState[]).includes(s.state)).sort((a, b) => b.changed_ms - a.changed_ms);
        return (
          group.length > 0 && (
            <section key={title}>
              <h2>{t(title as keyof typeof GROUPS)}</h2>
              <ul>{group.map(item)}</ul>
            </section>
          )
        );
      })}
    </div>
  );
}

import { Button, Dialog } from "@stayput/ui";
import { useEffect, useId, useState } from "react";
import { useApp } from "../state/context.ts";
import { type Command, chord, commandFor, commands, defaults, type Shortcuts, show } from "../state/shortcuts.ts";

/** Nothing here answers an approval: those buttons are pressed where the facts are shown. */
export type Action = { id: string; label: string; keys: string; run: () => void };

export function Palette({ actions, onClose }: { actions: Action[]; onClose: () => void }) {
  const { t, mac } = useApp();
  const [query, setQuery] = useState("");
  const [at, setAt] = useState(0);
  const list = useId();
  const needle = query.trim().toLocaleLowerCase();
  const found = actions.filter((a) => a.label.toLocaleLowerCase().includes(needle));
  const current = Math.min(at, found.length - 1);
  const run = (action: Action | undefined) => {
    if (!action) return;
    onClose();
    // After the dialog has given the focus back, so that the command can move it.
    setTimeout(action.run);
  };
  useEffect(() => {
    document.getElementById(`${list}-${current}`)?.scrollIntoView({ block: "nearest" });
  }, [list, current]);
  return (
    <Dialog title={t("palette.title")} onClose={onClose}>
      <input
        role="combobox"
        aria-expanded="true"
        aria-controls={list}
        aria-activedescendant={current >= 0 ? `${list}-${current}` : undefined}
        aria-label={t("palette.search")}
        placeholder={t("palette.search")}
        value={query}
        onChange={(e) => {
          setQuery(e.target.value);
          setAt(0);
        }}
        onKeyDown={(e) => {
          if (e.key === "ArrowDown" || e.key === "ArrowUp") {
            e.preventDefault();
            setAt((current + (e.key === "ArrowDown" ? 1 : -1) + found.length) % Math.max(found.length, 1));
          } else if (e.key === "Enter") {
            e.preventDefault();
            run(found[current]);
          }
        }}
      />
      <div id={list} role="listbox" aria-label={t("palette.title")} className="options">
        {found.map((action, i) => (
          // The keys are handled by the combobox above, which keeps the focus.
          // biome-ignore lint/a11y/useKeyWithClickEvents: see above
          <div
            key={action.id}
            id={`${list}-${i}`}
            role="option"
            tabIndex={-1}
            aria-selected={i === current}
            onClick={() => run(action)}
            onPointerMove={() => setAt(i)}
          >
            <span>{action.label}</span>
            {action.keys && <kbd>{show(action.keys, mac)}</kbd>}
          </div>
        ))}
      </div>
      <p className="hint" role="status">
        {found.length === 0 ? t("palette.none") : ""}
      </p>
    </Dialog>
  );
}

export function ShortcutsDialog({ onChange, onClose }: { onChange: (next: Shortcuts) => void; onClose: () => void }) {
  const { t, mac, shortcuts } = useApp();
  const [capturing, setCapturing] = useState<Command | null>(null);
  const [note, setNote] = useState("");

  const capture = (id: Command, event: React.KeyboardEvent) => {
    if (capturing !== id || event.key === "Tab") return;
    event.preventDefault();
    event.stopPropagation();
    if (event.key === "Escape") return setCapturing(null);
    const keys = chord(event.nativeEvent, mac);
    if (!keys) return setNote(/^(Control|Alt|Shift|Meta)$/.test(event.key) ? "" : t("keys.needModifier"));
    const taken = commandFor(keys, shortcuts);
    if (taken && taken !== id) return setNote(t("keys.taken", { name: t(commands[taken][0]) }));
    onChange({ ...shortcuts, [id]: keys });
    setCapturing(null);
    setNote("");
  };

  return (
    <Dialog title={t("keys.title")} onClose={onClose}>
      <p className="hint" role="status">
        {note || (capturing ? t("keys.press") : "")}
      </p>
      <ul className="keys">
        {(Object.keys(commands) as Command[]).map((id) => (
          <li key={id}>
            <span>{t(commands[id][0])}</span>
            <kbd>{show(shortcuts[id], mac)}</kbd>
            <Button
              aria-label={t("keys.changeFor", { name: t(commands[id][0]) })}
              aria-pressed={capturing === id}
              onClick={() => {
                setCapturing(capturing === id ? null : id);
                setNote("");
              }}
              onKeyDown={(e) => capture(id, e)}
              onBlur={() => setCapturing((now) => (now === id ? null : now))}
            >
              {t("keys.change")}
            </Button>
          </li>
        ))}
      </ul>
      <div className="answers">
        <Button onClick={() => onChange(defaults())}>{t("keys.reset")}</Button>
        <Button look="primary" onClick={onClose}>
          {t("keys.close")}
        </Button>
      </div>
    </Dialog>
  );
}

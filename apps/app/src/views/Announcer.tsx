import { useCallback, useRef, useState } from "react";

export type Said = { id: number; text: string; key?: string };

/** A short list of whole sentences; a live region reads what is added. */
export function useSaid(): [Said[], (text: string, key?: string) => void, (key: string) => void] {
  const [said, setSaid] = useState<Said[]>([]);
  const next = useRef(0);
  const say = useCallback((text: string, key?: string) => setSaid((old) => [...old.slice(-4), { id: next.current++, text, ...(key ? { key } : {}) }]), []);
  // A sentence that is no longer true must not stay to be read.
  const forget = useCallback((key: string) => setSaid((old) => old.filter((s) => s.key !== key)), []);
  return [said, say, forget];
}

export function Announcer({ polite, urgent }: { polite: Said[]; urgent: Said[] }) {
  return (
    <aside className="sr-only">
      <div aria-live="polite" data-live="polite">
        {polite.map((s) => (
          <p key={s.id}>{s.text}</p>
        ))}
      </div>
      <div aria-live="assertive" data-live="assertive">
        {urgent.map((s) => (
          <p key={s.id}>{s.text}</p>
        ))}
      </div>
    </aside>
  );
}

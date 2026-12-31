import { type ButtonHTMLAttributes, type ReactNode, type Ref, useEffect, useId, useRef } from "react";
import { oneLine, visible } from "./visible.ts";

export { oneLine, visible };

type ButtonProps = ButtonHTMLAttributes<HTMLButtonElement> & {
  look?: "plain" | "primary" | "danger" | "quiet";
  ref?: Ref<HTMLButtonElement>;
};

export function Button({ look = "plain", className = "", ...props }: ButtonProps) {
  return <button type="button" className={`btn btn-${look} ${className}`} {...props} />;
}

/** A label above its control. The child receives the id. */
export function Field({ label, hint, children }: { label: string; hint?: string; children: (id: string, hintId: string | undefined) => ReactNode }) {
  const id = useId();
  const hintId = hint ? `${id}-hint` : undefined;
  return (
    <div className="field">
      <label htmlFor={id}>{label}</label>
      {children(id, hintId)}
      {hint && (
        <p id={hintId} className="hint">
          {hint}
        </p>
      )}
    </div>
  );
}

/** A modal dialog of the browser: focus stays inside, Escape closes, focus returns to the opener. */
export function Dialog({ title, onClose, children }: { title: string; onClose: () => void; children: ReactNode }) {
  const ref = useRef<HTMLDialogElement>(null);
  const titleId = useId();
  useEffect(() => {
    const dialog = ref.current;
    const opener = document.activeElement as HTMLElement | null;
    if (dialog && !dialog.open) dialog.showModal();
    return () => {
      dialog?.close();
      if (opener?.isConnected) opener.focus();
    };
  }, []);
  return (
    <dialog
      ref={ref}
      className="dialog"
      aria-labelledby={titleId}
      onCancel={(event) => {
        event.preventDefault();
        onClose();
      }}
    >
      <h2 id={titleId}>{title}</h2>
      {children}
    </dialog>
  );
}

/** Text from a session, a file or a program. Always shown through this. */
export function Foreign({ text, block = false }: { text: string; block?: boolean }) {
  return block ? <pre className="foreign-block">{visible(text)}</pre> : <bdi className="foreign">{oneLine(text)}</bdi>;
}

/** A state as a word; the shape before it only repeats it. */
export function State({ kind, word }: { kind: string; word: string }) {
  return (
    <span className={`state state-${kind}`}>
      <span aria-hidden="true" className="state-mark" />
      {word}
    </span>
  );
}

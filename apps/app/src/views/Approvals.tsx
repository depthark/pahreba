import type { Effect, Question } from "@pahreba/protocol";
import { Button, Foreign, oneLine } from "@pahreba/ui";
import { type RefObject, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { allowKey, mcpServer, sentence, where } from "../lib/describe.ts";
import { useApp, useSnapshot } from "../state/context.ts";

export type Pending = { session: string; ask: number; question: Question; at: number };

/** Questions answered from this window: their going away is no news to the person. */
export const answeredHere = new Set<string>();
export const pendingKey = (p: { session: string; ask: number }) => `${p.session}/${p.ask}`;

const KNOWN: Effect["effect"][] = ["read", "search", "edit", "run", "fetch", "send", "unknown", "start_guest"];
const ARM_MS = 500;

/** Open questions, oldest first, so that a new one never moves the ones above it. */
export function usePending(session?: string): Pending[] {
  const { client } = useApp();
  const { data } = useSnapshot(client);
  const pending: Pending[] = [];
  for (const entry of data.values()) {
    if (session && entry.id !== session) continue;
    for (const [ask, question] of entry.asks) {
      const at = entry.events.findLast((e) => e.event.type === "ask" && e.event.ask === ask)?.at_ms ?? 0;
      pending.push({ session: entry.id, ask, question, at });
    }
  }
  return pending.sort((a, b) => a.at - b.at);
}

/** The buttons answer only after half a second, counted again whenever the list changes or the list
 * gets another size: shown again, split, zoomed. A button that has just moved must not be hit. */
function useArmed(cards: string, list: RefObject<HTMLElement | null>): boolean {
  const [size, setSize] = useState("");
  const [armed, setArmed] = useState<string | null>(null);
  useEffect(() => {
    const element = list.current;
    if (!element) return;
    const observer = new ResizeObserver(() => setSize(`${element.clientWidth}x${element.clientHeight}`));
    observer.observe(element);
    return () => observer.disconnect();
  }, [list]);
  const generation = `${cards} ${size}`;
  useEffect(() => {
    const timer = setTimeout(() => setArmed(generation), ARM_MS);
    return () => clearTimeout(timer);
  }, [generation]);
  return armed === generation;
}

function Facts({ question }: { question: Question }) {
  const { t } = useApp();
  if (question.from === "guest") {
    return (
      <>
        <p className="warning">{t("ask.guestEffect")}</p>
        <dl className="facts">
          <dt>{t("ask.effect")}</dt>
          <dd>
            <Foreign text={question.title} />
          </dd>
          <dt>{t("ask.data")}</dt>
          <dd>
            <span className="hint">{t("ask.foreign")}</span>
            <Foreign block text={question.detail} />
          </dd>
          <dt>{t("ask.undo")}</dt>
          <dd>{t("ask.unknownUndo")}</dd>
        </dl>
      </>
    );
  }
  const { request, preview } = question;
  const { effect } = request;
  const known = KNOWN.includes(effect.effect);
  const yesNo = (value: boolean) => t(value ? "yes" : "no");
  return (
    <dl className="facts">
      <dt>{t("ask.effect")}</dt>
      <dd>{known ? sentence(effect, t) : <Foreign text={JSON.stringify(effect)} />}</dd>
      <dt>{t("ask.where")}</dt>
      <dd>
        {effect.effect === "run" ? (
          <>
            <Foreign text={effect.cwd.path} /> · {effect.net === "closed" ? t("ask.net.closed") : t("ask.net.hosts", { hosts: oneLine(effect.net.hosts.join(", ")) })}
            <Foreign block text={effect.command} />
          </>
        ) : known ? (
          <>
            <bdi className="foreign">{where(effect)}</bdi>
            {"target" in effect && effect.target.root === "outside" && ` (${t("ask.outside")})`}
          </>
        ) : null}
      </dd>
      <dt>{t("ask.data")}</dt>
      <dd>
        {effect.effect === "start_guest" ? (
          <>
            {mcpServer(effect) !== null && <Foreign block text={preview.added} />}
            <p className="warning">
              {t(mcpServer(effect) !== null ? "ask.mcp.may" : "ask.guest.may", { folder: oneLine(effect.folder.path), settings: effect.settings.map((s) => oneLine(`~/${s}`)).join(", ") || t("ask.guest.none") })}
            </p>
            {!!effect.keys?.length && <p className="warning">{t("ask.mcp.keys", { keys: oneLine(effect.keys.join(", ")) })}</p>}
            <p>{effect.hosts.length ? t("ask.guest.hosts", { hosts: oneLine(effect.hosts.join(", ")) }) : t("ask.guest.closed")}</p>
          </>
        ) : preview.removed || preview.added ? (
          <>
            <span className="hint">{t("ask.foreign")}</span>
            {(["removed", "added"] as const).map(
              (side) =>
                preview[side] && (
                  <figure key={side} className={`preview preview-${side}`}>
                    <figcaption>{t(`ask.${side}`)}</figcaption>
                    <Foreign block text={preview[side]} />
                  </figure>
                ),
            )}
          </>
        ) : (
          t("ask.noData")
        )}
      </dd>
      <dt>{t("ask.why")}</dt>
      <dd>{t(mcpServer(effect) !== null ? "reason.starts_mcp" : `reason.${request.reason}`)}</dd>
      <dt>{t("ask.tainted")}</dt>
      <dd className={request.tainted ? "warning" : ""}>{yesNo(request.tainted)}</dd>
      <dt>{t("ask.undo")}</dt>
      <dd className={request.reversible ? "" : "warning"}>{yesNo(request.reversible)}</dd>
    </dl>
  );
}

function Card({ pending, armed }: { pending: Pending; armed: boolean }) {
  const { t, client, show, phone } = useApp();
  // A phone has no pane heading between the title and this one.
  const Heading = phone ? "h2" : "h3";
  const { sessions, status, data } = useSnapshot(client);
  const [note, setNote] = useState<"sent" | "failed" | null>(null);
  const ref = useRef<HTMLElement>(null);
  const titleId = useId();
  const { session, ask, question } = pending;
  const name = sessions.find((s) => s.id === session)?.name ?? session;
  const refused = data.get(session)?.refused;
  const may = status.kind === "open" && status.right === "approve";
  const known = question.from === "guest" || KNOWN.includes(question.request.effect.effect);
  const waiting = !armed || note === "sent";

  // An answer that may have been lost can be given again.
  // biome-ignore lint/correctness/useExhaustiveDependencies: these two are the reasons to forget
  useEffect(() => setNote(null), [status.kind, refused]);

  // When the card goes away while focus is in it, focus goes to the next question, or to the heading
  // of the view when none is left. Looked up after React is done: more than one card may go.
  useLayoutEffect(() => {
    const node = ref.current;
    return () => {
      const list = node?.parentElement;
      if (!node || !list || !node.contains(document.activeElement)) return;
      const at = [...list.querySelectorAll(":scope > .approval")].indexOf(node);
      const pane = list.closest("[data-pane]");
      queueMicrotask(() => {
        if (!list.isConnected) return;
        const cards = list.querySelectorAll<HTMLElement>(":scope > .approval [data-question]");
        const heading = cards[Math.min(at, cards.length - 1)] ?? (pane ?? document).querySelector<HTMLElement>(pane ? "[data-heading]" : ".phone h1");
        heading?.focus();
      });
    };
  }, []);

  const answer = (value: "approved" | "refused") => {
    if (waiting) return;
    const sent = client.send(session, { type: "answer", ask, answer: value });
    if (sent) answeredHere.add(pendingKey(pending));
    setNote(sent ? "sent" : "failed");
  };
  // Two waiting questions have two "Refuse" buttons: a reader hears which is which.
  const button = (value: "approved" | "refused", label: string) => (
    <Button
      aria-label={value === "refused" ? `${label}: ${oneLine(name)}` : undefined}
      aria-describedby={value === "approved" ? titleId : undefined}
      look={value === "approved" ? "primary" : "plain"}
      aria-disabled={waiting}
      onClick={() => answer(value)}
      // A key that is held down must not answer.
      onKeyDown={(event) => event.repeat && event.preventDefault()}
    >
      {label}
    </Button>
  );

  return (
    <section ref={ref} className="approval" aria-labelledby={titleId}>
      <Heading id={titleId} data-question tabIndex={-1}>
        {t("ask.title")}: <Foreign text={name} />
      </Heading>
      <Button look="quiet" onClick={() => show({ kind: "session", session })}>
        {t("ask.session")}: <Foreign text={name} />
      </Button>
      <Facts question={question} />
      {may ? (
        <div className="answers">
          {button("refused", t("ask.refuse"))}
          {known && button("approved", t(allowKey(question)))}
          <span className="hint" role="status">
            {note === "sent" ? t("ask.sent") : note === "failed" ? t("ask.notSent") : ""}
          </span>
        </div>
      ) : (
        <p className="hint">{t("ask.mayNot")}</p>
      )}
    </section>
  );
}

export function ApprovalStack({ session, className = "" }: { session?: string; className?: string }) {
  const { t } = useApp();
  const pending = usePending(session);
  const list = useRef<HTMLDivElement>(null);
  const armed = useArmed(pending.map(pendingKey).join(), list);
  return (
    // biome-ignore lint/a11y/useSemanticElements: a fieldset is for form fields; this group receives focus
    <div ref={list} className={`stack ${pending.length ? "" : "stack-empty"} ${className}`} tabIndex={-1} role="group" aria-label={t("nav.approvals")}>
      {!session && pending.length === 0 && <p>{t("ask.none")}</p>}
      {pending.map((p) => (
        <Card key={pendingKey(p)} pending={p} armed={armed} />
      ))}
    </div>
  );
}

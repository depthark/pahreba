import type { SessionData } from "@pahreba/client";
import type { SessionInfo, When } from "@pahreba/protocol";
import { Button, Dialog, Foreign, oneLine, State } from "@pahreba/ui";
import { lazy, Suspense, useEffect, useId, useMemo, useRef, useState } from "react";
import { asked, failure, notice, sentence } from "../lib/describe.ts";
import { type Item, type Step, timeline } from "../lib/timeline.ts";
import { useApp, useSnapshot } from "../state/context.ts";
import { ApprovalStack } from "./Approvals.tsx";

// The terminal library is large and only terminal sessions need it.
const TerminalView = lazy(() => import("./Terminal.tsx").then((m) => ({ default: m.TerminalView })));

// Unsent text outlives the view: a closed or moved pane must not lose it.
const drafts = new Map<string, string>();

export const kindText = (info: SessionInfo, t: ReturnType<typeof useApp>["t"]) =>
  info.kind === "guest" ? t("kind.guest", { agent: oneLine(info.agent) }) : t(`kind.${info.kind}`);

function StepLine({ step }: { step: Step }) {
  const { t } = useApp();
  const state = step.state === "denied" ? t("step.denied", { why: t(`deny.${step.why ?? "refused_by_user"}`) }) : t(`step.${step.state}`);
  return (
    <li className={`step step-${step.state}`}>
      {step.effect ? <bdi>{sentence(step.effect, t)}</bdi> : <Foreign text={step.title ?? ""} />} <span className="hint">({state})</span>
      {step.output && <Foreign block text={step.output} />}
    </li>
  );
}

function Steps({ steps }: { steps: Step[] }) {
  const { t } = useApp();
  const bad = steps.filter((s) => s.state === "failed" || s.state === "denied").length;
  const last = steps[steps.length - 1] as Step;
  return (
    <details className="steps">
      <summary>
        {t("steps.count", { count: steps.length })}
        {bad > 0 && `, ${t("steps.failed", { count: bad })}`}
        {": "}
        {last.effect ? <bdi>{sentence(last.effect, t)}</bdi> : <Foreign text={last.title ?? ""} />}
        {last.state === "running" && ` (${t("step.running")})`}
      </summary>
      <ul>
        {steps.map((step, i) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: steps are only ever added at the end
          <StepLine key={i} step={step} />
        ))}
      </ul>
    </details>
  );
}

function Entry({ item, agent }: { item: Item; agent: string }) {
  const { t } = useApp();
  switch (item.kind) {
    case "said":
      return (
        <div className="said">
          <p className="who">{t("who.you")}</p>
          <Foreign block text={item.text} />
        </div>
      );
    case "answer":
      return (
        <div className={item.thought ? "answer thought" : "answer"}>
          <p className="who">{item.thought ? t("who.thought", { agent }) : agent}</p>
          <Foreign block text={item.text} />
        </div>
      );
    case "steps":
      return <Steps steps={item.steps} />;
    case "pahreba":
      return <p className={item.error ? "note warning" : "note"}>{item.text}</p>;
    case "notice":
      return <p className="note">{notice(item.notice, t)}</p>;
    case "failure":
      return <p className="note warning">{failure(item.failure, t)}</p>;
    case "decided":
      return <p className="note">{t(`decided.${item.answer}`, { what: asked(item.question, t) })}</p>;
    case "ended":
      return <p className="note">{t("ended", { how: t(`exit.${item.exit}`) })}</p>;
  }
}

function History({ info, data }: { info: SessionInfo; data: SessionData | undefined }) {
  const { t } = useApp();
  const ref = useRef<HTMLElement>(null);
  const follow = useRef(true);
  const items = useMemo(() => timeline(data?.events ?? []), [data]);
  const agent = info.kind === "guest" ? oneLine(info.agent) : t("who.pahreba");
  useEffect(() => {
    if (items && follow.current && ref.current) ref.current.scrollTop = ref.current.scrollHeight;
  }, [items]);
  return (
    <section
      ref={ref}
      className="history"
      // biome-ignore lint/a11y/noNoninteractiveTabindex: a region that scrolls must be reachable by keyboard
      tabIndex={0}
      aria-label={t("session.history")}
      onScroll={(e) => {
        const el = e.currentTarget;
        follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
      }}
    >
      {items.length === 0 && <p className="hint">{data ? t("session.empty") : t("session.loading")}</p>}
      {items.map((item) => (
        <Entry key={item.key} item={item} agent={agent} />
      ))}
    </section>
  );
}

function Composer({ session }: { session: string }) {
  const { t, client } = useApp();
  const [text, setText] = useState(drafts.get(session) ?? "");
  const [when, setWhen] = useState<When>("now");
  const [failed, setFailed] = useState(false);
  const id = useId();
  const write = (value: string) => {
    drafts.set(session, value);
    setText(value);
  };
  const send = () => {
    if (!text.trim()) return;
    const sent = client.send(session, { type: "say", text, when });
    setFailed(!sent);
    if (sent) write("");
  };
  return (
    <form
      className="composer"
      onSubmit={(e) => {
        e.preventDefault();
        send();
      }}
    >
      <label htmlFor={id}>{t("msg.label")}</label>
      <textarea
        id={id}
        data-message
        rows={3}
        value={text}
        aria-describedby={`${id}-hint`}
        onChange={(e) => write(e.target.value)}
        onKeyDown={(e) => {
          if (e.key !== "Enter" || e.shiftKey || e.nativeEvent.isComposing) return;
          e.preventDefault();
          send();
        }}
      />
      <p id={`${id}-hint`} className="hint">
        {t("msg.hint")}
      </p>
      <div className="toolbar">
        <fieldset>
          <legend className="sr-only">{t("msg.when")}</legend>
          {(["now", "later"] as const).map((value) => (
            <label key={value} className="check">
              <input type="radio" name={id} checked={when === value} onChange={() => setWhen(value)} />
              {t(`msg.${value}`)}
            </label>
          ))}
        </fieldset>
        <Button type="submit" look="primary">
          {t("msg.send")}
        </Button>
      </div>
      <p className="warning" role="status">
        {failed ? t("msg.notSent") : ""}
      </p>
    </form>
  );
}

export function StopDialog({ info, onClose }: { info: SessionInfo; onClose: () => void }) {
  const { t, client } = useApp();
  return (
    <Dialog title={t("session.stopTitle", { name: oneLine(info.name) })} onClose={onClose}>
      <p>{t("session.stopText")}</p>
      <div className="answers">
        <Button onClick={onClose}>{t("session.cancel")}</Button>
        <Button
          look="danger"
          onClick={() => {
            client.send(info.id, { type: "stop" });
            onClose();
          }}
        >
          {t("session.stopConfirm")}
        </Button>
      </div>
    </Dialog>
  );
}

export function SessionView({ session }: { session: string }) {
  const { t, client, show } = useApp();
  const { sessions, data, status } = useSnapshot(client);
  const [stopping, setStopping] = useState(false);
  const info = sessions.find((s) => s.id === session);
  const mine = data.get(session);
  const open = status.kind === "open";

  useEffect(() => {
    if (open && info) client.attach(session);
  }, [client, session, open, info]);

  if (!info) return <p className="padded">{t("pane.gone")}</p>;
  const live = info.state === "idle" || info.state === "working" || info.state === "blocked";
  const mayWork = status.kind === "open" && status.right !== "read";
  return (
    <div className="session">
      <div className="meta">
        <State kind={info.state} word={t(`state.${info.state}`)} />
        <span>{kindText(info, t)}</span>
        <Foreign text={info.folder} />
        {info.branch && <Foreign text={info.branch} />}
        {info.model && <Foreign text={info.model} />}
        <span className="spacer" />
        <Button onClick={() => show({ kind: "changes", session })}>{t("session.changes")}</Button>
        {live && mayWork && (
          <Button look="danger" onClick={() => setStopping(true)}>
            {t("session.stop")}
          </Button>
        )}
      </div>
      {info.kind === "guest" && (
        <p className="banner">
          {t("session.guest")} {!info.sandboxed && t("session.unsandboxed")}
        </p>
      )}
      {mine?.otherVersion ? (
        <p className="padded warning">{t("session.otherVersion")}</p>
      ) : info.kind === "terminal" ? (
        <Suspense fallback={<p className="padded hint">{t("session.loading")}</p>}>
          <TerminalView session={session} name={oneLine(info.name)} />
        </Suspense>
      ) : (
        <History info={info} data={mine} />
      )}
      <ApprovalStack session={session} />
      {mine?.refused && <p className="padded warning">{t("session.refused", { why: t(`refusal.${mine.refused}`) })}</p>}
      {info.kind !== "terminal" && live && mayWork && !mine?.otherVersion && <Composer session={session} />}
      {stopping && <StopDialog info={info} onClose={() => setStopping(false)} />}
    </div>
  );
}

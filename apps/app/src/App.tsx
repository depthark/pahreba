import { Client } from "@stayput/client";
import { Button, oneLine } from "@stayput/ui";
import { useCallback, useEffect, useLayoutEffect, useMemo, useReducer, useRef, useState } from "react";
import { type Language, languageNames, languages, translator } from "./i18n/index.ts";
import { asked, sentence } from "./lib/describe.ts";
import { AppContext, type App as AppValue, useApp, useMedia, useSnapshot, useStored } from "./state/context.ts";
import { type Content, type Action as LayoutAction, reduce, restore } from "./state/layout.ts";
import { codeInAddress, pair, store, TOKEN } from "./state/pairing.ts";
import { readSettings, themes } from "./state/settings.ts";
import { type Command, chord, commandFor, commands, reachesTerminal } from "./state/shortcuts.ts";
import { Announcer, useSaid } from "./views/Announcer.tsx";
import { answeredHere, pendingKey, usePending } from "./views/Approvals.tsx";
import { ContentView, title } from "./views/Content.tsx";
import { Enter } from "./views/Enter.tsx";
import { Mark } from "./views/Mark.tsx";
import { type Action, Palette, ShortcutsDialog } from "./views/Palette.tsx";
import { StopDialog } from "./views/Session.tsx";
import { SessionList } from "./views/SessionList.tsx";
import { Workspace } from "./views/Workspace.tsx";

const mac = /Mac|iP(hone|ad)/.test(navigator.platform);
const gateway = () => `${location.protocol === "https:" ? "wss" : "ws"}://${location.host}/v1`;

export function App() {
  const [client] = useState(() => new Client({ url: gateway() }));
  const [settings, setSettings] = useStored("stayput.settings", readSettings);
  const [layout, dispatch] = useReducer(reduce, null, () => restore(localStorage.getItem("stayput.layout")));
  const phone = useMedia("(max-width: 47.99rem)");
  // `null` is the list, which only the phone shows as a screen of its own.
  const [screen, setScreen] = useState<Content | null>(null);
  const [polite, announce] = useSaid();
  const [urgent, alarm, silence] = useSaid();
  const t = useMemo(() => translator(settings.language), [settings.language]);
  const show = useCallback((content: Content) => (phone ? setScreen(content) : dispatch({ type: "show", content })), [phone]);

  const value: AppValue = {
    client,
    t,
    language: settings.language,
    mac,
    phone,
    shortcuts: settings.shortcuts,
    show,
    dispatch,
    announce,
    screenReaderTerminal: settings.screenReaderTerminal,
    setScreenReaderTerminal: (on) => setSettings((old) => ({ ...old, screenReaderTerminal: on })),
  };

  useLayoutEffect(() => localStorage.setItem("stayput.layout", JSON.stringify(layout)), [layout]);
  useEffect(() => {
    document.documentElement.lang = settings.language;
    if (settings.theme === "system") delete document.documentElement.dataset.theme;
    else document.documentElement.dataset.theme = settings.theme;
  }, [settings.language, settings.theme]);
  useEffect(() => {
    const token = store.getItem(TOKEN);
    if (token) client.enter(token);
    const online = () => client.retryNow();
    addEventListener("online", online);
    return () => {
      removeEventListener("online", online);
      client.close();
    };
  }, [client]);

  return (
    <AppContext.Provider value={value}>
      <Shell
        layout={layout}
        dispatch={dispatch}
        screen={screen}
        setScreen={setScreen}
        settings={settings}
        setSettings={setSettings}
        alarm={alarm}
        silence={silence}
      />
      <Announcer polite={polite} urgent={urgent} />
    </AppContext.Provider>
  );
}

type ShellProps = {
  layout: ReturnType<typeof restore>;
  dispatch: (action: LayoutAction) => void;
  screen: Content | null;
  setScreen: (screen: Content | null) => void;
  settings: ReturnType<typeof readSettings>;
  setSettings: (change: (old: ReturnType<typeof readSettings>) => ReturnType<typeof readSettings>) => void;
  alarm: (text: string, key: string) => void;
  silence: (key: string) => void;
};

function Shell({ layout, dispatch, screen, setScreen, settings, setSettings, alarm, silence }: ShellProps) {
  const app = useApp();
  const { client, t, phone, show, announce } = app;
  const { status, sessions } = useSnapshot(client);
  const pending = usePending();
  const [dialog, setDialog] = useState<"palette" | "shortcuts" | { stop: string } | null>(null);
  const [paired, setPaired] = useState(true);
  const [closedNote, setClosedNote] = useState("");
  const heading = useRef<HTMLHeadingElement>(null);
  const focused: Content | null = phone ? screen : (layout.panes[layout.focus] ?? null);
  const current = focused && "session" in focused ? focused.session : null;

  // What the person can see now, for announcements of finished steps.
  const visibleSessions = useRef(new Set<string>());
  visibleSessions.current = new Set((phone ? [screen] : Object.values(layout.panes)).flatMap((c) => (c && "session" in c ? [c.session] : [])));

  useEffect(() => {
    if (status.kind === "not_paired") store.removeItem(TOKEN);
  }, [status.kind]);

  // Open questions that were announced, with the session they belong to.
  const announced = useRef(new Map<string, string>());
  useEffect(() => {
    const nameOf = (session: string) => oneLine(client.getSnapshot().sessions.find((s) => s.id === session)?.name ?? session);
    const open = new Set(pending.map(pendingKey));
    for (const [key, session] of announced.current) {
      if (open.has(key)) continue;
      announced.current.delete(key);
      silence(key);
      // Leaving the app empties the list too; only a connected window has news.
      if (!answeredHere.delete(key) && client.getSnapshot().status.kind === "open") announce(t("say.closed", { name: nameOf(session) }));
    }
    for (const p of pending) {
      const key = pendingKey(p);
      if (announced.current.has(key)) continue;
      announced.current.set(key, p.session);
      alarm(t("say.ask", { name: nameOf(p.session), what: asked(p.question, t) }), key);
    }
  }, [pending, client, t, alarm, silence, announce]);

  useEffect(
    () =>
      client.onLive((session, event) => {
        if (!visibleSessions.current.has(session)) return;
        const name = oneLine(client.getSnapshot().sessions.find((s) => s.id === session)?.name ?? session);
        const step = (ok: boolean, what: string) => announce(t(ok ? "say.stepDone" : "say.stepFailed", { name, what }));
        if (event.type === "guest_tool" && event.step !== "started") step(event.step === "done", oneLine(event.title));
        if (event.type === "task" && event.event.type === "tool_finished") step(event.event.ok, sentence(event.event.effect, t));
        if (event.type === "task" && event.event.type === "denied") step(false, sentence(event.event.effect, t));
        if (event.type === "state" && event.state === "idle") announce(t("say.answer", { name }));
        if (event.type === "state" && event.state === "error") announce(t("say.error", { name }));
      }),
    [client, t, announce],
  );

  // On a phone the screen changes as a whole; the focus goes to its title.
  const screenKey = screen ? `${screen.kind} ${current}` : "list";
  const first = useRef(true);
  // biome-ignore lint/correctness/useExhaustiveDependencies: the screen is the trigger
  useEffect(() => {
    if (first.current) first.current = false;
    else if (phone) heading.current?.focus();
  }, [screenKey]);

  const close = (pane: string) => {
    dispatch({ type: "close", pane });
    setClosedNote(t("pane.closed"));
    announce(t("pane.closed"));
  };
  useEffect(() => {
    if (layout.closed.length === 0) setClosedNote("");
  }, [layout.closed.length]);

  const inPane = (selector: string) => document.querySelector<HTMLElement>(phone ? `main ${selector}` : `[data-pane="${layout.focus}"] ${selector}`);
  const info = sessions.find((s) => s.id === current);
  const live = info && (info.state === "idle" || info.state === "working" || info.state === "blocked");

  const run: Record<Command, () => void> = {
    palette: () => setDialog("palette"),
    shortcuts: () => setDialog("shortcuts"),
    new: () => show({ kind: "start" }),
    approvals: () => show({ kind: "approvals" }),
    splitRight: () => dispatch({ type: "split", dir: "row" }),
    splitDown: () => dispatch({ type: "split", dir: "column" }),
    close: () => close(layout.focus),
    undo: () => dispatch({ type: "undo" }),
    zoom: () => dispatch({ type: "zoom" }),
    float: () => dispatch({ type: "float" }),
    newTab: () => dispatch({ type: "newTab" }),
    closeTab: () => dispatch({ type: "closeTab" }),
    tabNext: () => dispatch({ type: "tabStep", by: 1 }),
    tabPrev: () => dispatch({ type: "tabStep", by: -1 }),
    paneNext: () => dispatch({ type: "move", by: 1 }),
    focusBack: () => dispatch({ type: "history", by: -1 }),
    focusForward: () => dispatch({ type: "history", by: 1 }),
    changes: () => current && show({ kind: "changes", session: current }),
    message: () => inPane("[data-message]")?.focus(),
    search: () => document.getElementById("session-search")?.focus(),
    leaveTerminal: () => (phone ? heading.current : inPane("[data-heading]"))?.focus(),
    stop: () => current && live && setDialog({ stop: current }),
  };

  const desktopOnly: Command[] = ["splitRight", "splitDown", "close", "undo", "zoom", "float", "newTab", "closeTab", "tabNext", "tabPrev", "paneNext", "focusBack", "focusForward", "search"];
  const available = (id: Command) => !(phone && desktopOnly.includes(id));

  const keys = useRef<(event: KeyboardEvent) => void>(() => {});
  keys.current = (event) => {
    if (event.repeat || document.querySelector("dialog[open]")) return;
    const pressed = chord(event, app.mac);
    const id = pressed ? commandFor(pressed, app.shortcuts) : undefined;
    if (!pressed || !id || !available(id)) return;
    if ((event.target as Element).closest?.(".xterm") && reachesTerminal(pressed, app.mac)) return;
    event.preventDefault();
    run[id]();
  };
  useEffect(() => {
    const listen = (event: KeyboardEvent) => keys.current(event);
    addEventListener("keydown", listen);
    return () => removeEventListener("keydown", listen);
  }, []);

  const pairWith = useCallback(
    async (code: string) => {
      const token = await pair(code);
      if (token) client.enter(token);
      return token !== null;
    },
    [client],
  );
  useEffect(() => {
    const code = codeInAddress();
    if (code) void pairWith(code).then(setPaired);
  }, [pairWith]);

  if (status.kind === "off" || status.kind === "not_paired" || status.kind === "other_version") {
    const problem = status.kind === "not_paired" ? t("conn.notPaired") : status.kind === "other_version" ? t("conn.otherVersion") : "";
    return (
      <Enter
        problem={problem}
        wrongCode={!paired}
        onEnter={async (code) => setPaired(await pairWith(code))}
      />
    );
  }

  const actions = (): Action[] => {
    const theme = themes[(themes.indexOf(settings.theme) + 1) % themes.length] ?? "system";
    return [
      ...(Object.keys(commands) as Command[])
        .filter((id) => id !== "palette" && available(id))
        .map((id) => ({ id, label: t(commands[id][0]), keys: app.shortcuts[id], run: run[id] })),
      { id: "theme", label: t("cmd.theme", { name: t(`theme.${theme}`) }), keys: "", run: () => setSettings((old) => ({ ...old, theme })) },
      ...(Object.keys(languages) as Language[])
        .filter((language) => language !== settings.language)
        .map((language) => ({
          id: `lang-${language}`,
          label: t("cmd.language", { name: languageNames[language] }),
          keys: "",
          run: () => setSettings((old) => ({ ...old, language })),
        })),
      {
        id: "leave",
        label: t("enter.leave"),
        keys: "",
        run: () => {
          store.removeItem(TOKEN);
          client.close();
        },
      },
      ...sessions.map((s) => ({ id: `open-${s.id}`, label: t("cmd.open", { name: oneLine(s.name) }), keys: "", run: () => show({ kind: "session", session: s.id }) })),
    ];
  };

  const connection = (
    <div className={`connection ${status.kind === "open" ? "hint" : "warning"}`} role="status">
      {status.kind === "open" && (
        <>
          {t("conn.open", { computer: oneLine(status.computer) })}
          {status.right === "read" && ` ${t("conn.readOnly")}`}
        </>
      )}
      {status.kind === "connecting" && t("conn.connecting")}
      {status.kind === "waiting" && (
        <>
          {t("conn.waiting", { seconds: Math.ceil(status.delayMs / 1000) })} <Button onClick={() => client.retryNow()}>{t("conn.retry")}</Button>
        </>
      )}
    </div>
  );
  const count = pending.length > 0 && <span className="count">{pending.length}</span>;
  const nav = (
    <>
      <Button aria-current={focused?.kind === "start" || undefined} onClick={() => show({ kind: "start" })}>
        {t("nav.new")}
      </Button>
      <Button aria-current={focused?.kind === "approvals" || undefined} onClick={() => show({ kind: "approvals" })}>
        {t("nav.approvals")} {count}
      </Button>
      <Button onClick={() => setDialog("palette")}>{t("nav.commands")}</Button>
    </>
  );

  return (
    <>
      {phone ? (
        <div className="phone">
          <header>
            {screen && (
              <Button look="quiet" onClick={() => setScreen(screen.kind === "changes" ? { kind: "session", session: screen.session } : null)}>
                {t("nav.back")}
              </Button>
            )}
            <h1 ref={heading} tabIndex={-1}>
              {screen ? title(screen, sessions, t) : t("nav.sessions")}
            </h1>
          </header>
          {connection}
          <main>{screen ? <ContentView content={screen} /> : <SessionList current={null} />}</main>
          <nav aria-label={t("nav.main")}>
            <Button aria-current={!screen || undefined} onClick={() => setScreen(null)}>
              {t("nav.sessions")}
            </Button>
            {nav}
          </nav>
        </div>
      ) : (
        <div className="desk">
          <header>
            <h1 className="brand">
<Mark />
{t("app.name")}
</h1>
            {connection}
            <span className="spacer" />
            {nav}
          </header>
          <nav aria-label={t("nav.sessions")}>
            <SessionList current={current} />
          </nav>
          <main>
            <Workspace layout={layout} close={close} />
            <p className="statusline">{closedNote}</p>
          </main>
        </div>
      )}
      {dialog === "palette" && <Palette actions={actions()} onClose={() => setDialog(null)} />}
      {dialog === "shortcuts" && <ShortcutsDialog onChange={(shortcuts) => setSettings((old) => ({ ...old, shortcuts }))} onClose={() => setDialog(null)} />}
      {typeof dialog === "object" && dialog && info && <StopDialog info={info} onClose={() => setDialog(null)} />}
    </>
  );
}

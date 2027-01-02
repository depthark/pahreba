import { Button } from "@stayput/ui";
import { type CSSProperties, useEffect, useRef } from "react";
import { useApp, useSnapshot } from "../state/context.ts";
import { type Divider, type Layout, place, type Rect, type Tab } from "../state/layout.ts";
import { ContentView, title } from "./Content.tsx";

const ICONS = {
  "pane.splitRight": "M2 3h12v10H2zM8 3v10",
  "pane.splitDown": "M2 3h12v10H2zM2 8h12",
  "pane.zoom": "M3 6V3h3M10 3h3v3M13 10v3h-3M6 13H3v-3",
  "pane.unzoom": "M6 3v3H3M13 6h-3V3M10 13v-3h3M3 10h3v3",
  "pane.float": "M2 3h12v10H2zM8 8h4v3H8z",
  "pane.dock": "M2 3h12v10H2zM2 10h12",
  "pane.close": "M4 4l8 8M12 4l-8 8",
} as const;

function Tool({ name, onClick }: { name: keyof typeof ICONS; onClick: () => void }) {
  const { t } = useApp();
  return (
    <Button look="quiet" className="tool" aria-label={t(name)} title={t(name)} onClick={onClick}>
      <svg viewBox="0 0 16 16" aria-hidden="true">
        <path d={ICONS[name]} />
      </svg>
    </Button>
  );
}

const percent = (value: number) => `${value * 100}%`;
const styleOf = (rect: Rect): CSSProperties => ({
  left: percent(rect.left),
  top: percent(rect.top),
  width: percent(rect.width),
  height: percent(rect.height),
});

function Separator({ divider }: { divider: Divider }) {
  const { t, dispatch } = useApp();
  const { split, dir, ratio, rect } = divider;
  const row = dir === "row";
  const set = (value: number) => dispatch({ type: "ratio", split, ratio: value });
  const style: CSSProperties = row
    ? { left: percent(rect.left + rect.width * ratio), top: percent(rect.top), height: percent(rect.height) }
    : { top: percent(rect.top + rect.height * ratio), left: percent(rect.left), width: percent(rect.width) };
  return (
    // biome-ignore lint/a11y/useSemanticElements: a divider that moves is a focusable separator, which <hr> is not
    <div
      role="separator"
      tabIndex={0}
      className={`divider divider-${dir}`}
      style={style}
      aria-label={t("pane.divider")}
      aria-orientation={row ? "vertical" : "horizontal"}
      aria-valuenow={Math.round(ratio * 100)}
      aria-valuemin={15}
      aria-valuemax={85}
      onKeyDown={(e) => {
        const step = e.key === (row ? "ArrowRight" : "ArrowDown") ? 0.05 : e.key === (row ? "ArrowLeft" : "ArrowUp") ? -0.05 : 0;
        const to = e.key === "Home" ? 0.15 : e.key === "End" ? 0.85 : step ? ratio + step : null;
        if (to === null) return;
        e.preventDefault();
        set(to);
      }}
      onPointerDown={(e) => e.currentTarget.setPointerCapture(e.pointerId)}
      onPointerMove={(e) => {
        if (!e.currentTarget.hasPointerCapture(e.pointerId)) return;
        const box = e.currentTarget.parentElement?.getBoundingClientRect();
        if (!box) return;
        const at = row ? (e.clientX - box.left) / box.width : (e.clientY - box.top) / box.height;
        set((at - (row ? rect.left : rect.top)) / (row ? rect.width : rect.height));
      }}
    />
  );
}

function TabBar({ layout }: { layout: Layout }) {
  const { t, client, dispatch } = useApp();
  const { sessions } = useSnapshot(client);
  const list = useRef<HTMLDivElement>(null);
  const name = (tab: Tab) => title(layout.panes[tab.focus] ?? { kind: "start" }, sessions, t);
  return (
    <div className="tabbar">
      <div ref={list} role="tablist" aria-label={t("tabs.label")}>
        {layout.tabs.map((tab, i) => (
          <button
            key={tab.id}
            id={`tab-${tab.id}`}
            type="button"
            role="tab"
            aria-selected={tab.id === layout.active}
            aria-controls="panes"
            tabIndex={tab.id === layout.active ? 0 : -1}
            onClick={() => dispatch({ type: "tab", id: tab.id })}
            onKeyDown={(e) => {
              const by = e.key === "ArrowRight" ? 1 : e.key === "ArrowLeft" ? -1 : 0;
              if (!by) return;
              e.preventDefault();
              const to = (i + by + layout.tabs.length) % layout.tabs.length;
              dispatch({ type: "tab", id: layout.tabs[to]?.id ?? tab.id });
              list.current?.querySelectorAll<HTMLButtonElement>("[role=tab]")[to]?.focus();
            }}
          >
            {name(tab)}
          </button>
        ))}
      </div>
      <Button look="quiet" onClick={() => dispatch({ type: "newTab" })}>
        {t("tabs.new")}
      </Button>
      {layout.tabs.length > 1 && (
        <Button look="quiet" onClick={() => dispatch({ type: "closeTab" })}>
          {t("tabs.close")}
        </Button>
      )}
      <span className="spacer" />
      {layout.closed.length > 0 && (
        <Button look="quiet" onClick={() => dispatch({ type: "undo" })}>
          {t("pane.undo")}
        </Button>
      )}
    </div>
  );
}

export function Workspace({ layout, close }: { layout: Layout; close: (pane: string) => void }) {
  const { t, client, dispatch } = useApp();
  const { sessions } = useSnapshot(client);
  const area = useRef<HTMLDivElement>(null);
  const tab = layout.tabs.find((x) => x.id === layout.active) as Tab;
  const { panes, dividers } = place(tab.root);
  const shown = [...panes, ...(layout.floating ? [[layout.floating, null] as const] : [])];

  // Focus follows the layout: after a close, a split or a jump it lands on the heading of the pane.
  // biome-ignore lint/correctness/useExhaustiveDependencies: only a change of `tick` moves focus
  useEffect(() => {
    if (layout.tick === 0) return;
    const pane = area.current?.querySelector(`[data-pane="${layout.focus}"]`);
    if (pane && !pane.contains(document.activeElement)) pane.querySelector<HTMLElement>("[data-heading]")?.focus();
  }, [layout.tick]);

  return (
    <>
      <TabBar layout={layout} />
      <div ref={area} id="panes" className="panes" role="tabpanel" aria-labelledby={`tab-${tab.id}`}>
        {shown.map(([pane, rect], index) => {
          const content = layout.panes[pane] ?? { kind: "start" as const };
          const name = title(content, sessions, t);
          const floating = layout.floating === pane;
          const zoomed = tab.zoom === pane;
          const hidden = !floating && tab.zoom !== null && !zoomed;
          const style = floating ? undefined : styleOf(zoomed ? { left: 0, top: 0, width: 1, height: 1 } : (rect as Rect));
          return (
            <section
              key={pane}
              className={`pane ${floating ? "pane-floating" : ""} ${layout.focus === pane && shown.length > 1 ? "pane-focused" : ""}`}
              style={style}
              hidden={hidden}
              data-pane={pane}
              aria-label={t("pane.label", { number: index + 1, title: name })}
              onFocusCapture={() => dispatch({ type: "focus", pane })}
              onPointerDownCapture={() => dispatch({ type: "focus", pane })}
            >
              <header className="pane-head">
                <h2 data-heading tabIndex={-1}>
                  {name}
                </h2>
                <div role="toolbar" aria-label={t("pane.tools")}>
                  <Tool name="pane.splitRight" onClick={() => dispatch({ type: "split", dir: "row" })} />
                  <Tool name="pane.splitDown" onClick={() => dispatch({ type: "split", dir: "column" })} />
                  {!floating && panes.length > 1 && <Tool name={zoomed ? "pane.unzoom" : "pane.zoom"} onClick={() => dispatch({ type: "zoom", pane })} />}
                  {(floating || (panes.length > 1 && !layout.floating)) && <Tool name={floating ? "pane.dock" : "pane.float"} onClick={() => dispatch({ type: "float", pane })} />}
                  <Tool name="pane.close" onClick={() => close(pane)} />
                </div>
              </header>
              <ContentView content={content} />
            </section>
          );
        })}
        {tab.zoom === null && dividers.map((divider) => <Separator key={divider.split} divider={divider} />)}
      </div>
    </>
  );
}

import { Button, Field } from "@vatra/ui";
import { useState } from "react";
import { useApp } from "../state/context.ts";

export function Enter({ problem, onEnter }: { problem: string; onEnter: (token: string) => void }) {
  const { t } = useApp();
  const [token, setToken] = useState("");
  return (
    <main className="enter">
      <h1>{t("app.name")}</h1>
      <h2>{t("enter.title")}</h2>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (token.trim()) onEnter(token.trim());
        }}
      >
        <Field label={t("enter.token")} hint={t("enter.hint")}>
          {(id, hint) => (
            <input id={id} type="password" autoComplete="off" spellCheck={false} aria-describedby={hint} value={token} onChange={(e) => setToken(e.target.value)} />
          )}
        </Field>
        <p className="warning" role="alert">
          {problem}
        </p>
        <Button type="submit" look="primary">
          {t("enter.connect")}
        </Button>
      </form>
    </main>
  );
}

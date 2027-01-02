import { Button, Field } from "@stayput/ui";
import { useState } from "react";
import { useApp } from "../state/context.ts";
import { Mark } from "./Mark.tsx";

type Props = { problem: string; wrongCode: boolean; onEnter: (code: string) => Promise<void> };

export function Enter({ problem, wrongCode, onEnter }: Props) {
  const { t } = useApp();
  const [code, setCode] = useState("");
  return (
    <main className="enter">
      <h1 className="brand">
<Mark />
{t("app.name")}
</h1>
      <h2>{t("enter.title")}</h2>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (code.trim()) void onEnter(code.trim());
        }}
      >
        <Field label={t("enter.code")} hint={t("enter.hint")}>
          {(id, hint) => (
            <input id={id} autoComplete="off" spellCheck={false} aria-describedby={hint} value={code} onChange={(e) => setCode(e.target.value)} />
          )}
        </Field>
        <p className="warning" role="alert">
          {wrongCode ? t("enter.wrong") : problem}
        </p>
        <Button type="submit" look="primary">
          {t("enter.connect")}
        </Button>
      </form>
    </main>
  );
}

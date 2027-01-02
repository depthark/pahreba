import type { Snapshot } from "@stayput/client";
import { oneLine } from "@stayput/ui";
import type { Content } from "../state/layout.ts";
import type { Translate } from "../texts/index.ts";
import { ApprovalStack } from "./Approvals.tsx";
import { Changes } from "./Changes.tsx";
import { NewSession } from "./NewSession.tsx";
import { SessionView } from "./Session.tsx";

export function title(content: Content, sessions: Snapshot["sessions"], t: Translate): string {
  if (content.kind === "approvals") return t("nav.approvals");
  if (content.kind === "start") return t("new.title");
  const name = oneLine(sessions.find((s) => s.id === content.session)?.name ?? content.session);
  return content.kind === "changes" ? t("changes.title", { name }) : name;
}

export function ContentView({ content }: { content: Content }) {
  switch (content.kind) {
    case "approvals":
      return <ApprovalStack className="page" />;
    case "start":
      return <NewSession />;
    case "changes":
      return <Changes key={content.session} session={content.session} />;
    case "session":
      return <SessionView key={content.session} session={content.session} />;
  }
}

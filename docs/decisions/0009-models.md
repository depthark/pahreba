# 0009 Models

**Decision.** Two adapters: `openai_chat` for llama-server and `anthropic` as the one cloud provider.
Local engines are searched on ports 8080 and 9931. Every tool call is untrusted text: strict
validation, an error goes back to the model, nothing is repaired. Provider blocks that must be sent
back unchanged are kept as opaque blocks.

Long conversations: old tool output is not cut out in place, because Anthropic rejects a changed
history. Stayput starts a new conversation from a summary, and the summary keeps the label of what it
summarises.

A model without an exam works with grade B: one tool at a time and only actions with undo. The grade
is about quality. Safety does not depend on it, so a missing exam must not block the first task.

Energy on macOS is "not measured". An estimate needs a wattage from the user and is called an
estimate.

**Rejected then.** OpenAI needs a third protocol for tools with reasoning. Decision 0022 added it, with Google and OpenCode. Router: later.

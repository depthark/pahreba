# 0022 Anthropic, OpenAI, Google and OpenCode

Replaces the part of decision 0009 that allowed one cloud provider.

**Decision.** A model on this computer stays the default. In the cloud Stayput speaks to five services with the key of
the person: `anthropic`, `openai`, `google`, `opencode-go` (a subscription) and `opencode` (prepaid credit). Each
protocol is one adapter: Messages, Responses, Interactions and chat completions. OpenCode offers models of many makers;
its public list says which of the four protocols a model speaks, and Stayput takes only that word from it, never an
address. `stayput models --use openai` keeps a choice for new tasks.

**What holds for all of them.**

- A key is kept in the key store of the system, bound to one host, and is never read from a file or a command line.
- No redirects and no proxy from the environment.
- Nothing is stored at the provider where the protocol lets us say so (`store: false` at OpenAI and Google), so the
  whole conversation is sent each time, with the signed or encrypted thinking exactly as it came.
- Text of a provider never becomes part of an error.
- The list of OpenCode marks models whose makers train on what they are sent; `stayput models --list` repeats it.

**Limits.** When a provider says "too many requests", Stayput waits as long as it is told, at most six hours in all,
says so and goes on. Waiting does not count as work. This is what makes a subscription with a limit per five hours usable.
It never waits when the credit is used up, because waiting does not help.

**Subscriptions of Claude, ChatGPT and Gemini.** Stayput does not read the sign-in of another program. Whoever has one
runs that program as a guest: `stayput guest claude`, `codex` or `gemini`.

**Not known.** OpenAI does not say how large a model's context is; Stayput assumes 272,000 tokens, or 128,000 for the
small ones. **Unverified:** no real provider has answered yet. The adapters follow the documentation of 2027-01-02
and were tried against a server that plays it, and the real services were asked only with an invalid key.

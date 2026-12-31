# A guest inside the sandbox

How a guest runs: the Guard judges `Effect::StartGuest` and asks the person (or denies). The permit
gives a `GuestPolicy` (`permit.guest_policy(&GuestEnvironment)`), `Sandbox::spawn` starts it after the
isolation probe and returns `Running` (stdin, stdout, stop, wait; dropping stops everything), and
`Guest::sandboxed(options, running)` talks to it. `Guest::new` is only for `sandbox: false`.

## What the guest gets (macOS Seatbelt, Linux bwrap)

| What | Access |
|---|---|
| Working folder, scratch (`TMPDIR`) | read, write; `.git`, `.pahreba` read only; secret files hidden |
| Settings folders of the entry | read, write, their login files too. A missing one is skipped |
| Program and `read_only` runtime folders | read and run only |
| Rest of home, `~/.pahreba`, session sockets, the gateway and its port, keychain | nothing |
| Network | our proxy, approved hosts on 443. No host: no network |
| `HOME` | the real one if a settings folder was opened, else the scratch folder |

Proxy variables and `NODE_USE_ENV_PROXY=1` are set by the sandbox. Standard error is thrown away.

## Settings folders that are refused

By name (the Guard): absolute, `..`, the home folder, a known place of secrets or a folder around
one (`.ssh`, `.config`, `.local`, `Library`, ...), `.pahreba`, `.git`, and places programs start from
by themselves (`Library/LaunchAgents`, `.config/autostart`, `.local/bin`, ...). By real location (the
sandbox): the same after links are resolved, anything outside home, and overlap with the working,
scratch or runtime folders. Session sockets (`~/.pahreba/sessions`, `/tmp/pahreba-<uid>`),
`~/.pahreba/gateway` and `~/.pahreba/orders` are never opened, to commands either; the last two also
count as secret files.

## What stays open

- The agent and every command it runs can read the agent's own login and everything in the folder,
  and send it to the approved hosts. A host that stores data for others is a way out.
- The agent can change its own settings (hooks, MCP servers, extensions). These run later, also
  outside Pahreba. Nothing lists the changed files yet.
- Its commands have the agent's rights, not those of a Pahreba command.
- The arguments of the program are not part of what the person approves.
- The environment the caller passes reaches the guest whole, keys included.

## What does not work

- An agent's own sandbox cannot start inside ours on macOS: start it with its sandbox off.
- Agents that ignore `HTTPS_PROXY` reach nothing. A local server on a random port does not work on
  macOS. `git push`, package installs, web fetch and MCP servers need their hosts approved.
- Linux forbids unix sockets and allows TCP only. Windows refuses every guest.

## Known agents (none was run; "can work" is unverified)

| Agent | Can it work so? |
|---|---|
| pi (`pi-acp`) | Likely: settings in `~/.pi`, proxy by variable. The person names the provider host |
| claude | Not with the macOS login in the Keychain. With a token or API key: likely. Set `CLAUDE_CONFIG_DIR` |
| codex | With a file credential store or an API key, and its own sandbox off: likely |
| opencode | Linux likely. macOS doubtful: it starts a local server for itself |
| gemini | With an API key: likely. Its own sandbox must stay off |

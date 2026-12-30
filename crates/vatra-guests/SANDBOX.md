# A guest inside the sandbox (proposal)

Today `Guest::new` refuses `sandbox: true`: `Sandbox::run` takes a Guard-made `SandboxPolicy` for one
shell command, gives it no input and ends it after a time limit. A guest needs both pipes for hours.

## Interface (smallest change)

- `vatra-guard`: `GuestPolicy { program, args, cwd, workspace, scratch, settings, read_only, env, hosts }`.
  Private fields, made only by the Guard from a new effect that the person approved (`StartGuest
  { agent, folder, hosts }`), as `SandboxPolicy` is made from a `Permit`. Settings folders are checked
  there: below home, from the entry, never a parent of another secret folder or of `~/.vatra`.
- `vatra-sandbox`: `Sandbox::spawn(&GuestPolicy) -> Result<Running, Refusal>`, where `Running` gives
  `stdin: Box<dyn Write + Send>`, `stdout: Box<dyn Read + Send>` and `stop()`; dropping it stops.
- Supervisor: after the `Job` line, the control pipe carries `STDIN` frames; its end still kills all.
  `wall_ms` becomes optional. The start script keeps input open: `printf marker >&2; exec "$0" "$@"`
  (program and arguments as arguments, never as shell text). `probe` runs first, as today.
- Here, only `process.rs` changes: it takes the two pipes from `Running`.

## Profile (macOS, prototype: `tests/guest/seatbelt.rs`; Linux: the same in `bwrap` mounts)

| What | Access |
|---|---|
| Working folder, scratch (`TMPDIR`) | read, write; `.git`, `.vatra` read only; secret files hidden |
| Settings folders of the entry | read, write; their `auth.json` and credentials files must stay open |
| Program, its runtime (Node, global packages) | read and run only; must not hold secrets |
| Rest of home, `~/.vatra`, other sockets | nothing |
| Network | only our proxy; the proxy allows the approved hosts on 443 |
| Keychain and other system services | nothing |

The rule that opens the settings folders must come **after** the secret rules (last match wins), and
the scan for secret files must skip exactly these folders. The test proves with a fake agent: work and
settings usable, provider reached through the proxy; decoy secret (also through a child `cat`),
`~/.vatra` socket, other port and other host refused. The same probe succeeds without the sandbox.
The prototype has no secret or `.git` rules and a stand-in proxy.

## To fix in the proxy first

`proxy.rs` keeps a duplicate of every connection in `closers` until the proxy is dropped. For one
command that is fine; a guest that runs for hours runs out of file descriptors. Remove the entry when
the connection ends. `MAX_CONNECTIONS` 64 may be too low for some agents (unverified).

## What stays open

- The agent and every command it runs can read the agent's own login and send it, and anything in the
  folder, to the provider. A provider host that can store data for others is a way out.
- The agent can change its own settings (hooks, MCP servers, extensions). These run later, also
  outside Vatra. The host should list changed settings files after a session, or mount them read only.
- Commands of the agent have the agent's rights, not those of a Vatra command.
- Without the sandbox: if the Vatra process is killed, only the end of input tells the agent to stop.

## What breaks

- **An agent's own sandbox cannot start inside ours** (`sandbox-exec` in `sandbox-exec` fails, proven
  in the test). Such agents must be started with their sandbox off; ours is the outer one.
- Agents that ignore `HTTPS_PROXY` reach nothing. Node needs `NODE_USE_ENV_PROXY=1` for its own `fetch`.
- A local server on a random port does not work on macOS; opening all of `localhost` would open the
  person's local services. On Linux the own network namespace makes it work.
- `git push`, package installs, web fetch and MCP servers fail unless their hosts are approved.

## Known agents (nothing was run; all "can work" is unverified)

| Agent | Can it work so? |
|---|---|
| pi (`pi-acp`) | Likely: settings in `~/.pi`, proxy by variable or `httpProxy`. The person names the provider host |
| claude (`claude-agent-acp`) | Not with the usual macOS login: it is in the Keychain. With `CLAUDE_CODE_OAUTH_TOKEN` (`claude setup-token`) or an API key: likely. Set `CLAUDE_CONFIG_DIR`, else it also wants `~/.claude.json` |
| codex (`codex-acp`) | With `cli_auth_credentials_store = "file"` or an API key, and its own sandbox off (`danger-full-access`): likely |
| opencode | Linux likely. macOS doubtful: `opencode acp` starts a local server for itself. Folders and provider hosts vary |
| gemini | With an API key: likely. Google login and hosts unverified. Its own sandbox must stay off |
| own entry | Works if it honours the proxy, needs no keychain, no local server and no sandbox of its own |

Linux: nothing tried. The seccomp filter forbids unix sockets and allows TCP only, which may stop
agents that use local sockets. Windows: refused, like commands.

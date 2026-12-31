# The interface of Pahreba

One interface for the window, the phone and the browser. It talks to the gateway over one WebSocket
with the messages of `crates/pahreba-contracts`. There is no real gateway yet, so development uses a fake
one that holds invented sessions and runs nothing.

| Folder | What it is | May use |
|---|---|---|
| `packages/protocol` | TypeScript types generated from Rust. Do not edit `src/generated` | nothing |
| `packages/client` | The connection without React, and the fake gateway in `fake/` | protocol |
| `packages/ui` | Accessible parts and the design tokens | nothing |
| `apps/app` | The app | protocol, client, ui |

## Start

```bash
bun install
bun run fake        # fake gateway on 127.0.0.1:4600, token "demo"
bun run dev         # in a second terminal; open the address it prints and enter "demo"
```

In the fake gateway a message or task with the word `send` asks to send something, one with `run` asks
to run a command.

To try the built app without the development server: `bun run build`, then `bun run fake` and open
<http://127.0.0.1:4600>.

## Check

```bash
bun run check               # boundaries, protocol types, types, lint, tests, build, browser tests
bun run protocol:generate   # after a change in the Rust messages
```

`protocol:check` needs Cargo. The browser tests use the installed Google Chrome and download no
browser. `PAHREBA_SHOTS=<folder> bun run e2e` also saves pictures of the main screens.

## What a gateway has to do

- Serve the built app and the socket at `/v1` from one origin. The page allows no other connection.
- Refuse a socket whose `Origin` is not its own, and send `frame-ancestors 'none'` as a header.
- Answer `attach` with the session's `welcome`, then the saved events after `after`, then live ones.
  The app treats events later than `welcome.info.changed_ms` as new and announces them.

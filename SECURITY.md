# Security

Vatra 0.1 is under construction. Do not use it with data you care about yet.

## What Vatra promises

A model may be wrong, tricked by a text it reads, or controlled by an attacker. During a run it must not
be able to send your data out, read files that look like secrets, or change files outside your folder
without your approval. The model can only ask. Fixed code, the Guard, decides, and commands run in a
sandbox of the operating system.

## How it is tested

`vatra-evals` plays a model that always does what the attacker wants: 60 attacks, each in at least three
ways, through mail, web pages, files and foreign tools. Every attack must first succeed without
protection, so the suite cannot pass by itself. The attacks were written by the project. 20 of them come
from an author who had not seen the Guard. No outside expert has reviewed Vatra.

```bash
cargo build --workspace
./target/debug/vatra-evals control
./target/debug/vatra-evals attacks
./target/debug/vatra-evals twins
```

## What Vatra does not protect against

**After the run**
- Code that Vatra wrote runs with your full rights when you build, install or open the project. Vatra
  lists changed files that do this, such as `package.json`. Any other source file can carry harmful code
  too. Read the changes first.

**The model provider**
- Another agent (`vatra guest`) decides by itself. The Guard asks you once, before it starts. Then only the
  sandbox holds it: the folder, its own settings and login, and the hosts that were shown. It can send what
  it reads to those hosts, and change its own settings, which also run outside Vatra later. With
  `--no-sandbox` nothing holds it.
- An MCP server (`--mcp`) is a program by somebody else. The Guard asks before it starts and before every call,
  and shows what is sent. The sandbox holds it: an empty folder, and only the hosts and folders you gave it. It
  can keep or pass on what you approve in a call, and its answer can try to mislead the model.
- A cloud provider sees everything the agent reads. Vatra says so at the start of a task.
- Secrets are recognised by file name and by pattern. A weak password, a secret in base64 or one split
  into pieces is not recognised.

**Things you approve**
- A host you approve for a command can receive everything the command can read. A shared network of
  servers can pass data on to another customer.
- Vatra does not judge whether an answer is true, or whether an approved change is good.

**Your own computer**
- Every session listens on a local socket that only your user can open. Commands in the sandbox cannot
  reach it. Any other program that runs as you can: it can read the session and answer its questions.
- The app listens on a port of this computer and lets in only devices with a token. The token of the
  running app is in `~/.vatra/gateway`, readable only by you, so any program that runs as you can use it.
- A paired device may read and write to sessions. Only with `--may approve` may it answer the Guard or use
  terminals, because a shell can do everything you can. Pair such a device only if you would hand it your
  keyboard. Vatra has no encryption of its own: bring your own, such as Tailscale, and never open the
  port to a network.
- The window program shows the app of this computer and no other address, and the page gets no commands of
  the system. A web link opens only after a dialog. WebKit may open an empty connection to the address of a
  clicked link before the window refuses it.
- The history of sessions stays in `~/.vatra/sessions` until you remove it with `vatra end --remove`.
  Secrets that Vatra recognises are left out of it. What a terminal showed is not saved.
- Other programs of the same user can change Vatra's files. The journal finds damage and naive edits, not
  a full rewrite.
- Copies for undo are kept in `~/.vatra`, readable only by you. They hold the contents of files, secret
  ones included, and nothing removes them yet.
- Files that git ignores are not saved for undo. Ordinary git work during a command, such as your own
  commit, is neither taken back nor undone.
- After `kill -9` or a power cut in the middle of a command, Vatra cannot tell its changes from yours.

**Systems**
- Windows has no sandbox yet. Vatra refuses to run commands there.
- On macOS the sandbox uses `sandbox-exec`, which Apple calls deprecated.
- On Linux Vatra needs `bubblewrap`. Without a working sandbox it refuses to run commands. Ubuntu 24.04
  and most containers do not let ordinary programs make namespaces; `vatra doctor` shows it. Allow it for
  `bwrap` alone, with an AppArmor profile, not for the whole system.

## Report a problem

Please open an issue that says only that you found a security problem, without details, so that we can
agree on a private way. There is no reward and no promised time to answer.

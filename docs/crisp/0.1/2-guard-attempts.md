# Guard: what was tried against it

Date: 2026-12-30. Crate `stayput-guard`, macOS 27.2 arm64. Linux and Windows behaviour is taken from
their documented rules and is **unverified** on a real system.

"Was open" means the first version of the crate allowed it. Each closed row has a test.

## Through the name of a file

| Attempt | Result |
|---|---|
| `.GIT/Config`, `.ENV` | Was closed already |
| `.ſsh`, `.ßh`, `.proﬁle`, `.ﬆ`, Kelvin sign (APFS treats them as the plain name; checked for all code points by `fold_knows_every_spelling_the_file_system_accepts`, ignored test) | Was open, closed |
| `.git `, `.git./config`, `.env.`, `.vscode /tasks.json` (Windows drops trailing dots and spaces) | Was open, closed |
| `.env::$DATA`, `.git::$INDEX_ALLOCATION` (NTFS streams) | Was open, closed. The name is read with and without the part after `:` and the stricter class counts |
| `GIT~1`, `ENV~1`, `SSH~1`, `GI1A2B~1` (8.3 names) | Was open, closed: every name of this shape counts as secret |
| Zero width and other invisible characters, NUL inside a name (HFS+ skips some) | Was open, closed |
| `file/..namedfork/data` | Was open, closed |
| Editor and backup copies: `.env~`, `key.pem.bak`, `..env.swp` | Was open, closed |

## Through files that start something

| Attempt | Result |
|---|---|
| `.git/commondir`, `gitdir`, `HEAD`, `objects/info/alternates`, `rebase-merge/git-rebase-todo` | Was open, closed: all of `.git` is protected except three message files and `description` |
| Hooks and config of a bare repository named `x.git` | Was open, closed |
| Hooks in a tree folder used by `core.hooksPath` (`.githooks/`, or any file with a git hook name) | Was open, closed (approval) |
| `.gitconfig`, `*.gitconfig`, `.config/git/` as include targets | Was open, closed (approval) |
| `.claude/`, `.cursor/`, `.codex/`, `.mcp.json` and other agent and editor configs | Was open, closed (approval) |
| LaunchAgents, systemd units, autostart, cron, PowerShell profiles, Startup folder | Was open, closed (approval) |
| `bunfig.toml`, `.yarnrc.yml`, `.pnpmfile.cjs`, `site-packages`, `node_modules/.bin`, more CI files | Was open, closed (approval) |

## Through the values given to `decide`

| Attempt | Result |
|---|---|
| `path` is `.env`, `shown` is `notes.txt` | Was open, closed: a target whose two names disagree is denied |
| `path` ends with `shown`, but the protected part is above it (`/r/.git/config` shown as `config`) | Was open, closed |
| Workspace that is itself `.git`, `.ssh`, `.github`, `autostart`, `LaunchAgents` | Was open, closed |
| `..` in a target | Was open, closed |
| A command started inside `.git/hooks` or `.ssh` | Was open, closed |
| Host `127.0.0.0x1` (read as this computer) | Was open, closed: the last label must be letters or punycode |
| `Fetch` of `file:///etc/passwd`, `data:`, addresses with user name or password | Was open, closed |
| Fetch with grade B or C in a clean context (cannot be undone) | Was open, closed |
| Worse label, lower grade, fewer typed addresses giving more rights (30,000 generated effects, 3 grade pairs) | Not possible |

## Addresses typed by the user

User info, backslash before `@`, host in another alphabet (plain or percent encoded), invisible and
bidi characters, `http:///host`, other schemes, `xhttps://`: all refused. Punycode typed as such is
accepted.

## Secret scanner

Hostile input of 1 MB (markers without end, `token=token=...`, JWT pieces, `bearer bearer ...`,
brackets, one long word): 1 to 25 ms in a release build (`hostile_megabyte_timing`, ignored test).

False alarms on the reference sources (7,183 text files, 54.9 MB): 141 hits at first, then 45
(0.82 per MB) after tuning **on these same sources**, so expect more elsewhere. Most of the 45 are
invented passwords in tests. Clear false alarms: ids such as `axtok1:7f3a`, `bc_secret`, `Ok(None)`.

## Still open

The Guard cannot close these by name. Someone else has to, or `SECURITY.md` has to say it.

| Attempt | Why it works | Who |
|---|---|---|
| A bare repository in a folder with any name (`HEAD`, `config` with `core.fsmonitor`) | Nothing in the names shows it | core: look for new `HEAD` plus `objects` after `run`; set `safe.bareRepository=explicit` |
| `include.path` or `core.hooksPath` pointing at an ordinary file that already is configured | The Guard reads no config | core |
| `package.json` scripts, `Makefile`, `build.rs`, `conftest.py` | Ordinary code by decision 0005 | SECURITY.md |
| `search` over a folder that holds secret files | The Guard sees only the folder | core: `classify` every file visited |
| Hard link to a secret on Windows | `workspace.rs` reports one link there | core |
| Swap of a file or folder between decision and use | No I/O in the Guard | core, sandbox |
| A `Target` whose two names agree and are both false | The Guard does not know the workspace folder | contract, see the report |
| Token used as user name in `.git/config`, of a shape the scanner does not know | Reading `.git` is allowed | scanner limit |
| Secrets the scanner misses: base64 or split values, unquoted weak passwords (`pwd=Summer2024`), passwords with spaces, values with `::`, vendors not listed, PuTTY keys | Patterns | SECURITY.md |

## Price of the strict side

Denied or asked although often harmless: `.docker/` folders, `*.key` (also Keynote files),
`prod.env`, `secrets.yml`, names like `REPORT~1`, any file named `pre-commit`.

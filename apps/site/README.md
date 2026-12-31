# The website

A static site in English, Slovak and Czech: home, docs, security, roadmap. It is built by a small Bun
script (`src/build.ts`) and not by a framework: a dozen pages made of strings and the repository's
Markdown, which Bun can already render, need no dependency of their own.

```bash
bun run site:build     # writes apps/site/dist
bun apps/site/src/serve.ts   # http://127.0.0.1:4621 with the headers of _headers
bun run site:check     # boundaries, types, lint, tests, build, axe in Chrome: two themes, three widths
```

## What comes from the repository

| On the site | From |
|---|---|
| Warning, measurements, install, background sessions, the app | sections of `README.md` |
| Security page, limits on the home page | `SECURITY.md` |
| Roadmap | `docs/roadmap.md` |
| Commands, reasons of the Guard, approval words, session states | `crates/vatra-cli/locales/*.ftl` and `help.rs` |
| Colours and fonts | `packages/ui/src/tokens.css` |

The other words are in `src/strings.ts` and `src/docs-strings.ts`. A claim there has to be supported by
the README, `SECURITY.md` or the status file; read them again before publishing.

## Translations

`content/sk` and `content/cs` translate the English files. Each records the hash of its source. When
the source changes, the page shows the English text with a note, and `bun test apps/site/test` warns.
To update: translate the change (keep `{{code}}` where the code blocks go), then

```bash
bun apps/site/src/stamp.ts sk security
```

## Terminal transcript

`content/transcript.<lang>.txt` is a real run of `vatra` with a scripted model. Record it again when
the program's output changes: `python3 apps/site/tools/record.py target/debug/vatra` (macOS or Linux,
port 9999 free).

## How it could be published

Nothing is published yet, and that is the owner's decision. `apps/site/dist` is plain files with
relative links, so any static host works.

- Cloudflare Pages: build command `bun install --frozen-lockfile && bun run site:build`, output folder
  `apps/site/dist`. `_headers` is applied as it is.
- GitHub Pages: upload `apps/site/dist` with a workflow. It ignores `_headers`, so only the policy in
  the pages applies: framing by other sites is then not forbidden.

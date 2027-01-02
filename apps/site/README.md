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
| Security page | `SECURITY.md` |
| Numbers in the bars of the home page | the table in `README.md` |
| Lines next to each attempt of the attack | `content/transcript.<lang>.txt` |
| Roadmap | `docs/roadmap.md` |
| Commands, reasons of the Guard, approval words, session states | `crates/stayput-cli/locales/*.ftl` and `help.rs` |
| Colours that the site shares with the app | `packages/ui/src/tokens.css` |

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

`content/transcript.<lang>.txt` is a real run of `stayput` with a scripted model. Record it again when
the program's output changes: `python3 apps/site/tools/record.py target/debug/stayput` (macOS or Linux,
port 9999 free).

## Where it is published

<https://depthark.github.io/stayput/>, by `.github/workflows/site.yml` after every push to `main` that
changes something the site is made of. GitHub Pages ignores `_headers`, so only the policy in the pages
applies: framing by other sites is not forbidden there. The site has nothing to click that does anything, so
this is accepted.

The links are relative, so `apps/site/dist` works on any other static host too. Cloudflare Pages would apply
`_headers` as it is.

## Pictures and fonts

The house is drawn in `src/picture.ts`, the mark is `src/mark.svg`. `images/` holds pictures of the app, taken from
the built app with the made up sessions of the fake gateway: run `bun run build`, `bun run site:build` and
`bun apps/site/tools/images.ts` when the app looks different. The fonts Gabarito and Figtree come from npm, with their
licences next to them in `dist/fonts`.

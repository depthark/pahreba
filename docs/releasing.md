# Releasing

The programs of a release are built by GitHub (`.github/workflows/programs.yml`), never on somebody's own
computer: a program built there carries the names of its folders, and nobody could tell what went into it.

1. CI on `main` is green, and the gate of the release in [roadmap.md](roadmap.md) has passed.
2. Try the build. It keeps nothing: `gh workflow run programs.yml`.
3. Set the tag, which has to name the version in `Cargo.toml`: `git tag v0.1.0 && git push origin v0.1.0`.
4. GitHub builds the programs, tries each on its own system, and makes a **draft** that only the owners see.
5. Read the draft, write what changed, and publish it.

Each package holds the program, the README, `SECURITY.md`, both licences and the licences of all parts made by
others (`scripts/licences.ts`). `SHA256SUMS` lists the packages.

`sh scripts/package.sh` does the same for the computer it runs on, to try it.

## Known limits

- The program for macOS is not signed by Apple. Downloaded with a browser, macOS may refuse to open it until
  the person allows it in the system settings.
- The program for Linux needs glibc 2.39 or newer, as in Ubuntu 24.04 and Debian 13, and `bubblewrap`.
- On Windows commands, other agents and MCP servers are refused, because there is no sandbox yet.
- While a tag is built, the packages are also kept for a day as files of that run, where anybody signed in to
  GitHub can find them.

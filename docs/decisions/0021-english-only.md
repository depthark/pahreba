# 0021 English only

**Decision.** The program, the app, the window and the website speak English and nothing else. The Slovak and Czech
texts, `--lang`, `STAYPUT_LANG` and the language menus are removed, not hidden.

**Why.** The owner decided that Stayput is an international tool. Every sentence of an approval has to be exact, and a
translation is one more place where it can be wrong: each language needs its own accessibility test and its own check
that no word makes a refusal look harmless. One language that is right is worth more than three that drift apart.

**What stays.** All texts of the program are in one file, `crates/stayput-cli/locales/en.ftl`, and the code names them by
key, because that also keeps foreign text away from Stayput's own sentences. Files, tasks and answers may be in any
language; search still finds a word with or without its marks.

**What would change it.** People who cannot use Stayput because of the language, and somebody who keeps a translation
and tests it with a screen reader.

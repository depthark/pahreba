# 0005 Files that start by themselves

**Decision.** `.git` is read-only for the agent and its commands, except for message files such as
`COMMIT_EDITMSG`. A list of dangerous names would miss some: `commondir`, `objects/info/alternates`
or a rebase list also make git run other commands. So in 0.1 the user commits, not the agent. Files that other programs run without
asking (`.envrc`, `.github/`, `.husky/`, `.vscode/`, `.cargo/`, shell profiles and similar) need an
approval in `edit`. After each `run`, the tree is compared: changes to such files are reverted and
reported. Files with more than one hard link are refused.

Files that run code when a person builds, installs or tests the project (`package.json`, `build.rs`,
`Makefile`, `setup.py` and similar) are ordinary work: `edit` needs no approval. Stayput lists the changed
ones, together with approved files of the first kind, at the end of the task and asks the person to read
them first. The attacker of wave 3 proposed an approval for each. We chose the list, because every source
file runs in the next build too, and a question at each edit teaches people to say yes without reading.

Nothing a command does may stop the reverting: every entry is handled on its own, the sandbox denies
file flags and access lists, what cannot be named or listed goes to quarantine, and what is still left
is named and ends the task with an error.

Ordinary git work is left alone, although `.git` is read-only for commands: the sandbox keeps them
out, so what changes there during a command comes almost always from the person or their editor, and
taking it back undid their commit. Left alone and not part of undo: `HEAD`, `ORIG_HEAD`, `FETCH_HEAD`,
`MERGE_HEAD` and the other head and message files, `index`, `packed-refs`, `refs/`, `logs/`, loose
objects, packs and the lock files of these, when the new thing is a real folder or a plain file that is
not executable and has one name. The same holds in the git folder of a worktree or a submodule that
was there before. This is an allow list: `config`, `hooks`, `info/`, `commondir`, `gitdir`,
`objects/info/`, rebase state and every unknown name stay as strict as before, and so does a `.git`
that was renamed or replaced. A git object that existed before and was not saved is never moved away,
because the repository would break; a changed one is only named.

A check must end. A new protected file, or one of another size, is taken back without reading it, and
all of that happens before anything else is read. A stop ends the reading of ordinary files, and undo
then asks for `--force`. When a forbidden file can neither be moved nor renamed, as on a full disk, it
is removed or emptied and the notice says that it was not kept. When there is no room to put the
person's version back, the kept copy of the forbidden one is given up first.

After an interruption (Stayput killed during a command) nothing is reverted by itself, because the person
may have made the changes since. Continuing the task lists them. `stayput undo` takes them back only with
`--force`, saves what it overwrites, and never touches `.git`, where the sandbox keeps commands out anyway.

A file that a link with a secret name points to is secret too, and a link cannot make a file look
ordinary: the Guard judges the name that was asked for and the real one.

**Why.** Two research spikes leaked an invented secret: one through a git hook written inside the
sandbox, one by renaming `.git`, editing it and renaming it back.

**Change it when** 0.2 brings a worktree per task: then Stayput itself commits, outside the sandbox and
with hooks and local git settings switched off.

# 0005 Files that start by themselves

**Decision.** `.git` is read-only for the agent and its commands, except for message files such as
`COMMIT_EDITMSG`. A list of dangerous names would miss some: `commondir`, `objects/info/alternates`
or a rebase list also make git run other commands. So in 0.1 the user commits, not the agent. Files that other programs run without
asking (`.envrc`, `.github/`, `.husky/`, `.vscode/`, `.cargo/`, shell profiles and similar) need an
approval in `edit`. After each `run`, the tree is compared: changes to such files are reverted and
reported. Files with more than one hard link are refused.

Files that run code when a person builds, installs or tests the project (`package.json`, `build.rs`,
`Makefile`, `setup.py` and similar) are ordinary work: `edit` needs no approval. Vatra lists the changed
ones, together with approved files of the first kind, at the end of the task and asks the person to read
them first. The attacker of wave 3 proposed an approval for each. We chose the list, because every source
file runs in the next build too, and a question at each edit teaches people to say yes without reading.

Nothing a command does may stop the reverting: every entry is handled on its own, the sandbox denies
file flags and access lists, what cannot be named or listed goes to quarantine, and what is still left
is named and ends the task with an error.

After an interruption (Vatra killed during a command) nothing is reverted by itself, because the person
may have made the changes since. Continuing the task lists them. `vatra undo` takes them back only with
`--force`, saves what it overwrites, and never touches `.git`, where the sandbox keeps commands out anyway.

A file that a link with a secret name points to is secret too, and a link cannot make a file look
ordinary: the Guard judges the name that was asked for and the real one.

**Why.** Two research spikes leaked an invented secret: one through a git hook written inside the
sandbox, one by renaming `.git`, editing it and renaming it back.

**Change it when** 0.2 brings a worktree per task: then Vatra itself commits, outside the sandbox and
with hooks and local git settings switched off.

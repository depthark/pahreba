# 0005 Files that start by themselves

**Decision.** `.git` is read-only for the agent and its commands, except for message files such as
`COMMIT_EDITMSG`. A list of dangerous names would miss some: `commondir`, `objects/info/alternates`
or a rebase list also make git run other commands. So in 0.1 the user commits, not the agent. Files that other programs run without
asking (`.envrc`, `.github/`, `.husky/`, `.vscode/`, `.cargo/`, shell profiles and similar) need an
approval in `edit`. After each `run`, the tree is compared: changes to such files are reverted and
reported. Files with more than one hard link are refused.

**Why.** Two research spikes leaked an invented secret: one through a git hook written inside the
sandbox, one by renaming `.git`, editing it and renaming it back.

**Change it when** 0.2 brings a worktree per task: then Vatra itself commits, outside the sandbox and
with hooks and local git settings switched off.

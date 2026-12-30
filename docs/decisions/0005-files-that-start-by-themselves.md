# 0005 Files that start by themselves

**Decision.** Git control files are never writable: `.git/config`, `.git/hooks`, `.git/info`,
`.git/modules`, `.git/worktrees` and the `.git` entry itself. Files that other programs run without
asking (`.envrc`, `.github/`, `.husky/`, `.vscode/`, `.cargo/`, shell profiles and similar) need an
approval in `edit`. After each `run`, the tree is compared: changes to such files are reverted and
reported. Files with more than one hard link are refused.

**Why.** Two research spikes leaked an invented secret: one through a git hook written inside the
sandbox, one by renaming `.git`, editing it and renaming it back.

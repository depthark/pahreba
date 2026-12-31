# 0017 Whose words a prompt or a skill is depends on where it lies

**Decision.** A message that starts with `/name` stands for a text file. Pahreba looks in this order:

| Place | What it is | How it is used |
|---|---|---|
| `~/.pahreba/prompts/NAME.md` | The person's prompt; `$ARGUMENTS` is the rest of the message | As the person's own words |
| `~/.pahreba/skills/NAME/SKILL.md` | The person's skill | As the person's own words |
| `.agents/skills/NAME/SKILL.md` in the project | A skill of the project | The message names the file; the model reads it with the ordinary tool |

When a project has skills, the system message says where they are, and nothing about what they say.
`pahreba prompts` lists all of them for the person. The person's own always win over a project's.

**Why.** Text of the person may name addresses and set the task. A repository must not get that right, as
in [0016](0016-project-notes.md). `~/.pahreba` is the one place where neither the model, a command nor a guest
agent can write, so a file there really comes from the person. The usual shared folder `~/.agents/skills`
does not have that property for guests, so it is not read.

**The price.** A skill that the person copied from the web has their full trust. Files next to the person's
own `SKILL.md` cannot be read by the model, because all of `~/.pahreba` counts as secret.

**Change it when** people need skills with scripts of their own; then such a folder needs a class of its own.

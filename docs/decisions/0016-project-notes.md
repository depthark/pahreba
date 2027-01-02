# 0016 Notes of a project are read like any file

**Decision.** When the folder has an `AGENTS.md`, the system message says that it is there and asks the model
to read it before it changes files or runs commands. Stayput does not put its text into the system message. The
model reads it with the ordinary tool, so the Guard decides, the text is `Foreign`, and the conversation
counts as tainted from then on.

**Why.** Other agents put this file into their instructions. But whoever writes to the repository writes the
file, and a cloned project may be hostile. Read as data, it can guide the work and gives no right that any
other file would not give. No rule of the Guard changes, and no attack gets a new way in.

**The price.** One more step in projects with notes, and a weak model may skip it. A web address that the
person did not type needs an approval after the notes were read, as after any other file.

**Later.** Notes in subfolders, and skills (`SKILL.md`) by the same rule: names and descriptions in the
repository are foreign text too, so a list of them may enter the conversation only as the result of a tool.

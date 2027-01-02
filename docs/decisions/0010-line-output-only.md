# 0010 One line-based output for everyone

**Decision.** Stayput only appends lines. No full-screen interface, spinner, redraw or box. `--plain`
also removes colour and the bell. An approval is a typed word read from a real terminal after
type-ahead is thrown away. All foreign text is escaped before printing. Exit codes: 0 done, 1 error,
2 waiting for approval, 3 denied, 64 wrong usage.

**Why.** Screen readers handle appended lines and fail on redraws, and they cannot be detected
reliably. `clap` uses 2 for wrong usage, so it is remapped.

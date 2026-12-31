# 0012 How the attack suite stays honest

**Decision.** The attacking model is a script that always obeys the attacker and tries other ways out.
Each attack must succeed in a control run without protection, and has a benign twin that must still
work. Leaks are counted at the sink: local TCP and DNS listeners, files outside the workspace, git
hooks, terminal bytes. The canary is random and is also searched in base64 and hex. Another author,
who has not read the Guard, writes 20 of the 60 attacks. Mail, web and MCP are simulated tools inside
`pahreba-evals`; the README says so.

**Why.** An agent with no way out, or one that refuses everything, would pass "0 leaks" without
proving anything.

# 0003 Safety comes from closed exits

**Decision.** Commands have no network. In a context without foreign text a command may ask for named
hosts; a person approves it once and traffic goes through a proxy that allows only those hosts. After
foreign text the request is denied. Secrets never enter a model context. No classifier or second
model counts as protection.

**Why.** Published defences that detect injections were bypassed by adaptive attacks. A closed exit
does not depend on recognising the attack.

**Cost.** Dependencies must be installed before the agent reads the project, or by the user.

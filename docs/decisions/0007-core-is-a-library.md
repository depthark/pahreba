# 0007 The core is a library in 0.1

**Decision.** No `stayputd` process. The CLI embeds the core and talks to it only through serialisable
events and an `Approver`. `stayput stop` uses lock files with a process id.

**Why.** Process start is 10 to 20 ms. A background process would only serve background tasks and the
phone, and neither is in 0.1.

**Ends with 0.1.** Decision 0013 adds the host in 0.2.

# 0004 An effect needs a permit and a journal entry

**Decision.** `Guard::decide` is the only source of a `Permit`. A permit carries the exact effect, has
private fields and cannot be cloned or stored. The journal turns a permit into an `Intent` after a
durable write. Tools execute only an `Intent`. After a restart the Guard decides again.

**Why.** The compiler then rejects code that forgets to ask. This protects against our own mistakes,
not against hostile code inside the process.

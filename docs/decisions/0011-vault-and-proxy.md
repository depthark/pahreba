# 0011 Vault and proxy stay in 0.1, small

**Decision.** The vault stores an API key in the system key store and binds it to one host. The model
client puts it in the request; no other code can read it. The proxy lives in `pahreba-sandbox`, handles
only HTTP CONNECT, exists for one command and allows the approved hosts.

**Why.** The opponent proposed cutting both. The owner made the 0.1 checklist a release condition, so
they are reduced instead.

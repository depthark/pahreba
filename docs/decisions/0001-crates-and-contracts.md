# 0001 Crates and contracts

**Decision.** Seven crates for 0.1; the four that came later are in [0014](0014-one-repository.md). `pahreba-contracts` holds plain data types and has no logic. Six crates are
built on it: `guard`, `core`, `sandbox`, `models`, `cli`, `evals`. Direction of dependencies:
`contracts` <- `guard` <- `core`, `sandbox`; `contracts` <- `models`; `cli` and `evals` use all.

Only the lead architect changes `pahreba-contracts`, files marked `CONTRACT`, and the root
`Cargo.toml`.

**Why.** Six people building at once would otherwise invent six versions of `Effect` and `Label`.

**Change it when** a contract file blocks two crates at the same time.

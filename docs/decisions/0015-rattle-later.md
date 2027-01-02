# 0015 Rattle later, Rust now

**Decision.** Stayput stays in Rust. [Rattle](https://github.com/anthropics/rattle) is a plan for later, by
the owner's decision of 2026-12-30: when it supports all common operating systems.

**Why.** Rattle is a language similar to Rust in which a program can carry a proof. That fits the Guard
well. But its README of 2026-12-17 says that it is an unmaintained research preview, that it must not be used
in production or for untrusted code, and it runs only on x86-64 Linux with AVX2. Stayput has to run on macOS,
Windows and ARM. Nothing was tried: no program was compiled or proven.

**Prepared for it.** The Guard is already small, has no I/O and decides from plain data. Only this part
would move, or only its rules would be proven and the Rust code compared with them by tests.

**Look again when** Rattle, or a maintained fork, builds for macOS, Linux and Windows on x86-64 and ARM, has
releases, and no longer warns against production use.

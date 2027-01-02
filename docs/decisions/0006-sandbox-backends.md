# 0006 Sandbox backends

**Decision.** macOS: a generated Seatbelt profile through `/usr/bin/sandbox-exec`. Linux: the system
`bwrap` plus seccomp, with Landlock as a second layer where the kernel has it. Windows: `run` is
refused until a backend passes the tests in CI; the first candidate is AppContainer without
capabilities plus a job object, which needs no administrator rights and closes the network. There is
no switch that turns the sandbox off. A failed probe means refusal.

Commands get no terminal, no inherited file descriptors and a cleared environment. A supervisor
kills the whole tree when Stayput dies.

**Why.** Measured overhead on macOS is 11 to 14 ms. `sandbox-exec` is deprecated, so CI has to test it
on every new macOS.

**Rejected.** Microsoft MXC has telemetry that must be compiled out; look at it again in 0.2.

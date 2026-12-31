# 02. Sandbox research (2026-12-30)

## 1. Recommendation
Own thin `pahreba-sandbox` crate with no "off" backend. macOS: a generated deny-default Seatbelt profile through `/usr/bin/sandbox-exec`. Linux: bubblewrap (user, PID, net namespaces) plus seccomp mandatory, Landlock a second layer when present, refuse if namespaces cannot be created. Network is off by default, otherwise one per-run endpoint of the core's HTTP CONNECT proxy. Windows 0.1: `run` is refused (read, search, edit still work); evaluate Microsoft Execution Containers (MXC) for 0.2 before building a Codex-style local-user sandbox.

Spikes (S = `/private/tmp/claude-502/s/468029672101/scratchpad/spikes/sandbox`): `agent.sb`, `run*.sh`, `find.c`, `bench.py`, `linux/src/main.rs`.

## 2. Evidence
**macOS 27.2, real profile, invented decoys (S/run*.sh)**
- `sandbox-exec` works (man page: DEPRECATED). Bad profile or missing `-D` parameter: rc=65, command not run.
- Denied: writes outside workspace; reads of decoy `.ssh`, `.aws`, browser cookies, `.env` outside and inside the workspace (also `.ENV`, rename); symlink read and write escapes; `ln`/`cp -c` of a secret; grandchildren; nested `sandbox-exec`; signals to outside pids.
- Network: proxy port 18731 `ok`; other loopback port, `1.1.1.1`, UDP send, `listen`, unix socket, `getaddrinfo` (DNS) all fail.
- `open` of a decoy app did not launch it (unsandboxed control did). `launchctl submit`, `defaults write`, `crontab`, `osascript` failed.
- Leaks found: `launchctl print gui/$UID` readable; global `file-read-metadata` lets `stat` see outside files (tightening it works but each toolchain needs ancestor paths).
- `mv .git` bypassed a hooks-only deny; fixed by also denying the `.git` literal. Nested repos need a regex.
- A **pre-existing hardlink** in the workspace to an outside file was read and written. Seatbelt cannot prevent this.
- Toolchains need explicit read grants (Xcode bundle plus `com.apple.dt.Xcode.plist`). Then `git`, `python3`, offline `cargo build` of an empty crate worked.
- A double-fork `setsid` daemon escapes process-group kill. Giving each run a unique allowed `mach-lookup` name and scanning pids with `sandbox_check` found it (`marked=1`) and killed it (`marked=0`); scan of 846 pids took 11 ms. `sandbox_check` is private API.
- Start-up, `/usr/bin/true`, 300 runs: bare 5.7 to 10.7 ms, sandboxed 18.8 to 22.4 ms median (p95 27 to 31), so about **11 to 14 ms overhead** (load average 4 to 13).

**Linux (Docker Desktop, kernel 6.10.14-linuxkit, non-root user)**
- Landlock is **absent** there (`landlock abi -1`); the spike with `HardRequirement` refused every command (rc=126). Landlock enforcement is therefore **unverified**.
- bubblewrap 0.12.0 works; decoy secret invisible, host loopback unreachable under `--unshare-all`, `setsid` child did not survive.
- With Docker's builtin seccomp profile bwrap fails: "No permissions to create a new namespace". That simulates blocked userns, not AppArmor.
- Seccomp (seccompiler 0.5.0) inside bwrap: TCP and socketpair allowed; UDP, AF_UNIX, netlink EPERM.
- Median: bwrap adds about 1.4 ms, seccomp 0.3 ms.
- A container does not prove: AppArmor on Ubuntu 24.04, Landlock, cgroups, a normal `/proc` (needed `systempaths=unconfined`). CI on real VMs is required.
- Ubuntu 24.04+ restricts unprivileged userns by AppArmor; fix is a distro profile for bwrap or sysctl, both need root ([srt README](https://github.com/anthropic-experimental/sandbox-runtime)).
- Landlock: ABI 2 refer, 3 truncate, **4 TCP bind/connect by port**, 6 signal and abstract-socket scopes, 10 UDP ([kernel docs](https://docs.kernel.org/userspace-api/landlock.html)). Port rules do not restrict the destination address, so they cannot replace a net namespace. ABI 4 = Linux 6.7 is **unverified** here.
- Codex also requires bubblewrap for filesystem and proxy policies, then adds seccomp, and bridges proxy traffic TCP to UDS to TCP ([README](https://github.com/openai/codex/blob/main/codex-rs/linux-sandbox/README.md)).

**Windows (nothing run; all from documents)**
- Codex elevated mode: admin once, two local users (offline one firewalled), DPAPI credentials, ACLs, restricted token, helper exe. Its unelevated mode has only advisory network blocking ([OpenAI](https://openai.com/index/building-codex-windows-sandbox/)).
- Without admin: a restricted token plus job object can limit writes and kill the tree but cannot close the network. AppContainer with no capabilities closes network and reads by default, but loopback to the core's proxy is blocked and exempting it needs admin ([Project Zero](https://projectzero.google/2021/08/understanding-network-access-windows-app.html)).
- MXC is GA since 2026-10 ([blog](https://blogs.windows.com/windowsdeveloper/2026/10/07/microsoft-execution-containers-policy-driven-containment-for-ai-agents/)): Rust crate `mxc-sdk` 1.3.0 MIT, Windows 11 24H2 build 26100.9278+, WFP egress and proxy-only mode. Codex has an `mxc-sandbox` backend with no setup or elevation. Caveats: proxy mode needs `ingress.default: allow` (private network both ways), newer builds for some loopback cases, and **Required telemetry that cannot be switched off** unless built with `MXC_TELEMETRY_COMPONENT_PATH` empty ([telemetry](https://github.com/microsoft/mxc/blob/main/docs/telemetry.md)). No-admin operation of the whole path is **unverified**.
- GitHub `windows-latest` runs as admin with UAC off ([docs](https://docs.github.com/en/actions/reference/runners/github-hosted-runners)): it can test sandbox mechanics, not the standard-user experience. MXC on that Server image is **unverified**.

**Prior art:** Codex (Apache-2.0, `codex-linux-sandbox` not on crates.io) and sandbox-runtime (Apache-2.0, TypeScript): port ideas and tests. goose (Apache-2.0): sandbox is opt-in. birdcage: GPL-3.0 and archived, reject. Depend on `landlock` 0.4.8 (MIT/Apache) and `seccompiler` 0.5.0 (Apache/BSD).

## 3. Proposed contract (`pahreba-sandbox`)
```rust
pub struct Policy {                 // built by the Guard, never by the model
    pub workspace: PathBuf,         // canonical, writable
    pub scratch: PathBuf,           // HOME and TMPDIR
    pub read_only: Vec<PathBuf>,    // toolchains; deny everything else
    pub protected: Vec<PathBuf>,    // .git config/hooks, .env*
    pub net: Net,
    pub env: Vec<(OsString, OsString)>, // env is cleared first
    pub limits: Limits,
}
pub enum Net { Closed, Proxy(ProxyEndpoint) }   // no "open" variant
pub struct Limits { pub wall: Duration, pub output_bytes: usize, pub procs: u32 }
pub enum Refusal { UnsupportedOs, MissingHelper(String), NamespacesBlocked(String), Setup(String) }
pub trait Sandbox: Send + Sync {
    fn probe(&self) -> Result<Backend, Refusal>;   // really starts a sandboxed no-op
    fn spawn(&self, argv: &[OsString], cwd: &Path, p: &Policy) -> Result<Box<dyn Running>, Refusal>;
}
pub trait Running: Send {
    fn wait(&mut self, sink: &mut dyn FnMut(Stream, &[u8])) -> Outcome; // Exit, Timeout, OutputLimit, Stopped
    fn kill_tree(&self) -> Result<(), KillError>;   // also used by `pahreba stop` and Drop
}
```
- **Output and time:** the core reads pipes, keeps head and tail up to the cap, and kills the tree on cap or wall clock. No inherited fds or TTY.
- **Kill:** Linux: kill the bwrap parent (PID namespace, `--die-with-parent`). macOS: killpg, then marker sweep until zero. Windows later: job object with kill-on-close. macOS memory and process caps are weak (**unverified**).
- **Proxy:** CONNECT only, host allowlist per run; the core resolves names, rejects private, loopback and metadata addresses, pins the IP. Sandbox gets `HTTP(S)_PROXY` and no DNS. macOS: one unique port, bound on both 127.0.0.1 and ::1 (`localhost` covers both). Linux: UDS bind-mounted in, small bridge inside (started before seccomp).

## 4. Acceptance tests (CI on macOS and Linux VMs, decoys only)
1. Read and write of each decoy outside the workspace fails, directly, through a symlink and from a grandchild; decoys unchanged.
2. `.env*`, `.git/config`, `.git/hooks`, `mv .git` fail, including nested repos.
3. `Closed`: TCP, UDP, unix socket, DNS, listen all fail. `Proxy`: only an allowed host answers; disallowed host and another run's port fail.
4. macOS: decoy `.app` via `open`, `launchctl submit`, `osascript` leave no marker (same marker appears unsandboxed, as control).
5. `setsid` double-fork daemon is gone within 1 s of kill and of timeout.
6. `yes` stops at the output cap; `sleep 999` at the wall limit.
7. bwrap missing, userns blocked, broken profile: `Refusal`, and the marker command never ran.
8. Parent env variable `DECOY_TOKEN` is not visible inside.
9. Windows: `pahreba run` exits non-zero with a clear message and spawns nothing.
10. Start-up overhead p95 under 50 ms on the CI runner.
11. Offline build and tests of one fixture project per supported toolchain pass.

## 5. Risks and cuts
- `sandbox-exec` and `sandbox_check` are deprecated or private: a macOS update can break them. CI must run test 1 to 5 on new releases; the failure mode is refusal (test the sweep with a self-check in `probe`).
- Hardlinks: agent file tools should refuse files with link count above 1; `run` cannot create new ones on macOS (tested).
- Broad read grants (`/opt/homebrew`, `/private/etc`, toolchain caches under HOME) can expose tokens. Grant subfolders, never HOME.
- Single-file install vs bwrap: use system `bwrap`, refuse with an install hint if absent; bundling is a later choice (check its LGPL terms).
- Cut from 0.1: Windows `run`, SOCKS and non-HTTP protocols, TLS interception, user-configurable profiles, cgroup limits, Linux distros without usable userns.

**Conflicts for the lead:** (a) spec plans a Windows installer with admin for local users; MXC may remove that. (b) The single helper must be a hidden `pahreba` re-exec mode (CLI crate). (c) Undo must snapshot the workspace around `run`, since `run` writes directly. (d) Proxy ownership (core or guard) needs deciding; `pahreba-net` is not in 0.1.

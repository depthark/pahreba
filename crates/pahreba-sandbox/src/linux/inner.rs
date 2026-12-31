//! Runs inside the namespaces, before the command: the bridge to the proxy, then Landlock and
//! seccomp on this process, which the command inherits.
#![allow(unsafe_code)]

use std::{
    collections::BTreeMap,
    ffi::OsString,
    io::{self, Read, Write},
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    os::unix::{net::UnixStream, process::CommandExt},
    path::PathBuf,
    process::{Command, ExitCode, Stdio},
    thread,
};

use landlock::{ABI, Access, AccessFs, Ruleset, RulesetAttr, RulesetCreatedAttr, path_beneath_rules};
use seccompiler::{
    BpfProgram, SeccompAction, SeccompCmpArgLen, SeccompCmpOp, SeccompCondition, SeccompFilter, SeccompRule,
    apply_filter,
};

use super::{HELPER, PORT, PROXY};
use crate::HELPER_FLAG;

#[derive(Default)]
struct Plan {
    bridge: bool,
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
    command: Vec<OsString>,
}

fn parse(args: &[OsString]) -> Option<Plan> {
    let mut plan = Plan::default();
    let mut args = args.iter();
    loop {
        match args.next()?.to_str()? {
            "--bridge" => plan.bridge = true,
            "--ro" => plan.read.push(args.next()?.into()),
            "--rw" => plan.write.push(args.next()?.into()),
            "--" => break,
            _ => return None,
        }
    }
    plan.command = args.cloned().collect();
    Some(plan)
}

/// Returns only on failure; its message becomes the reason of the refusal.
pub(crate) fn main(args: &[OsString]) -> ExitCode {
    let why = match enter(args) {
        Ok(never) => match never {},
        Err(why) => why,
    };
    // If stderr is gone there is nobody to tell.
    let _ = writeln!(io::stderr(), "{why}");
    ExitCode::from(126)
}

fn enter(args: &[OsString]) -> Result<std::convert::Infallible, String> {
    let plan = parse(args).ok_or("bad arguments")?;
    let Some((program, rest)) = plan.command.split_first() else { return Err("no command".to_owned()) };
    if plan.bridge {
        start_bridge().map_err(|error| format!("the bridge did not start: {error}"))?;
    }
    restrict_files(&plan).map_err(|error| format!("Landlock: {error}"))?;
    filter_calls(plan.bridge).map_err(|error| format!("seccomp: {error}"))?;
    Err(Command::new(program).args(rest).exec().to_string())
}

/// A second layer: it keeps working if a mount is wrong. Kernels without Landlock skip it.
fn restrict_files(plan: &Plan) -> Result<(), landlock::RulesetError> {
    let abi = ABI::V5;
    let system = ["/usr", "/bin", "/sbin", "/lib", "/lib32", "/lib64", "/etc", "/proc", HELPER].map(PathBuf::from);
    let read: Vec<&PathBuf> = system.iter().chain(&plan.read).collect();
    let own = [PathBuf::from("/tmp"), PathBuf::from("/dev")];
    let write: Vec<&PathBuf> = own.iter().chain(&plan.write).collect();
    Ruleset::default()
        .handle_access(AccessFs::from_all(abi))?
        .create()?
        .add_rules(path_beneath_rules(read, AccessFs::from_read(abi)))?
        .add_rules(path_beneath_rules(write, AccessFs::from_all(abi)))?
        .restrict_self()?;
    Ok(())
}

/// Calls that reach the kernel's own keys, other processes, or new namespaces and mounts.
const FORBIDDEN: &[libc::c_long] = &[
    libc::SYS_ptrace,
    libc::SYS_process_vm_readv,
    libc::SYS_process_vm_writev,
    libc::SYS_io_uring_setup,
    libc::SYS_io_uring_enter,
    libc::SYS_io_uring_register,
    libc::SYS_unshare,
    libc::SYS_setns,
    libc::SYS_mount,
    libc::SYS_umount2,
    libc::SYS_pivot_root,
    libc::SYS_open_tree,
    libc::SYS_move_mount,
    libc::SYS_fsopen,
    libc::SYS_fsconfig,
    libc::SYS_fsmount,
    libc::SYS_mount_setattr,
    libc::SYS_open_by_handle_at,
    libc::SYS_keyctl,
    libc::SYS_add_key,
    libc::SYS_request_key,
    libc::SYS_bpf,
    libc::SYS_perf_event_open,
    libc::SYS_userfaultfd,
];

const NAMESPACES: &[libc::c_int] = &[
    libc::CLONE_NEWUSER,
    libc::CLONE_NEWNS,
    libc::CLONE_NEWNET,
    libc::CLONE_NEWPID,
    libc::CLONE_NEWIPC,
    libc::CLONE_NEWUTS,
    libc::CLONE_NEWCGROUP,
];

type Rules = BTreeMap<i64, Vec<SeccompRule>>;

fn when(argument: u8, operator: SeccompCmpOp, value: u64) -> Result<SeccompCondition, seccompiler::BackendError> {
    SeccompCondition::new(argument, SeccompCmpArgLen::Dword, operator, value)
}

/// Without a proxy no socket can be made at all. With it, only TCP, which can reach nothing but
/// the bridge in this network namespace. `socketpair` stays allowed.
fn socket_rules(tcp: bool) -> Result<Vec<SeccompRule>, seccompiler::BackendError> {
    if !tcp {
        return Ok(Vec::new());
    }
    let (inet, inet6) = (libc::AF_INET as u64, libc::AF_INET6 as u64);
    let mut rules = vec![SeccompRule::new(vec![when(0, SeccompCmpOp::Ne, inet)?, when(0, SeccompCmpOp::Ne, inet6)?])?];
    for kind in [libc::SOCK_DGRAM, libc::SOCK_RAW, libc::SOCK_RDM, libc::SOCK_SEQPACKET, libc::SOCK_DCCP] {
        rules.push(SeccompRule::new(vec![when(1, SeccompCmpOp::MaskedEq(0xf), kind as u64)?])?);
    }
    // MPTCP and SCTP also come as stream sockets.
    let protocol = [when(2, SeccompCmpOp::Ne, 0)?, when(2, SeccompCmpOp::Ne, libc::IPPROTO_TCP as u64)?];
    rules.push(SeccompRule::new(protocol.into())?);
    Ok(rules)
}

/// On x86-64 the x32 calls pass the architecture check under other numbers.
fn with_x32(rules: Rules) -> Rules {
    if cfg!(target_arch = "x86_64") {
        rules.into_iter().flat_map(|(call, rule)| [(call, rule.clone()), (call | 0x4000_0000, rule)]).collect()
    } else {
        rules
    }
}

fn install(rules: Rules, errno: libc::c_int) -> Result<(), Box<dyn std::error::Error>> {
    let filter = SeccompFilter::new(
        with_x32(rules),
        SeccompAction::Allow,
        SeccompAction::Errno(errno.unsigned_abs()),
        std::env::consts::ARCH.try_into()?,
    )?;
    let program: BpfProgram = filter.try_into()?;
    apply_filter(&program)?;
    Ok(())
}

fn filter_calls(tcp: bool) -> Result<(), Box<dyn std::error::Error>> {
    let mut rules: Rules = FORBIDDEN.iter().map(|&call| (call, Vec::new())).collect();
    rules.insert(libc::SYS_socket, socket_rules(tcp)?);
    let mut clone = Vec::new();
    for &flag in NAMESPACES {
        let flag = flag as u64;
        clone.push(SeccompRule::new(vec![when(0, SeccompCmpOp::MaskedEq(flag), flag)?])?);
    }
    rules.insert(libc::SYS_clone, clone);
    install(rules, libc::EPERM)?;
    // The flags of `clone3` cannot be inspected; "no such call" makes libraries use `clone`.
    install([(libc::SYS_clone3, Vec::new())].into(), libc::ENOSYS)
}

fn start_bridge() -> io::Result<()> {
    let mut child = Command::new(HELPER)
        .args([HELPER_FLAG, "bridge"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut ready = [0];
    child.stdout.take().ok_or(io::ErrorKind::BrokenPipe)?.read_exact(&mut ready)
}

/// TCP on the loopback of the sandbox to the unix socket of the proxy. It ends with the namespace.
pub(crate) fn bridge(_args: &[OsString]) -> ExitCode {
    // SAFETY: an option of this process with integer arguments only. It keeps the command from
    // reaching into the memory of the bridge, which may open unix sockets.
    unsafe { libc::prctl(libc::PR_SET_DUMPABLE, 0, 0, 0, 0) };
    let Ok(listener) = TcpListener::bind((Ipv4Addr::LOCALHOST, PORT)) else { return ExitCode::FAILURE };
    let mut out = io::stdout();
    if out.write_all(b"r").and_then(|()| out.flush()).is_err() {
        return ExitCode::FAILURE;
    }
    for client in listener.incoming().flatten() {
        thread::spawn(move || forward(client));
    }
    ExitCode::SUCCESS
}

fn forward(client: TcpStream) -> io::Result<()> {
    let proxy = UnixStream::connect(PROXY)?;
    let (mut from_client, mut to_proxy) = (client.try_clone()?, proxy.try_clone()?);
    let upload = thread::spawn(move || {
        let _ = io::copy(&mut from_client, &mut to_proxy);
        let _ = to_proxy.shutdown(Shutdown::Write);
    });
    let (mut from_proxy, mut to_client) = (proxy, client);
    let _ = io::copy(&mut from_proxy, &mut to_client);
    let _ = to_client.shutdown(Shutdown::Both);
    let _ = upload.join();
    Ok(())
}

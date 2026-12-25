//! Android mode: a Redroid userspace under the agent.
//!
//! - `--android-init` runs Android's `/init` as PID 1 of new mount, UTS, IPC, cgroup and PID
//!   namespaces, with the guest's cgroup2 mount out of its view, under the fixed arguments and the
//!   guest's resolvers, and writes its PID to `/run/agentrun-agent/android-init.pid`.
//! - `--android-exec -- PROGRAM [ARG...]` runs a program in those namespaces with the environment
//!   Android's init gives its services: the exports of `/init.environ.rc` and of
//!   `/data/system/environ/classpath`.
//! - `--android-ready [--for-ms N]` polls every 250 ms (10 s by default): Android reports
//!   `sys.boot_completed=1` and, with a network, its table for the link holds a default route.
//!   The IPv4 address Android's network setup clears is written back, and without IPv4 the guest
//!   solicits a router. It exits 0 ready, 1 not ready yet, 2 when Android's init has not been
//!   running for a 5 s grace, 3 when the check failed.

use std::net::IpAddr;
use std::time::Duration;

use agentrun_guest_wire::boot::NetworkArguments;

/// Where the agent keeps the PID of Android's init.
pub const PID_FILE: &str = "/run/agentrun-agent/android-init.pid";
/// Android's init in the template's root.
pub const ANDROID_INIT: &str = "/init";
/// The files whose exports make a service's environment.
pub const ENVIRON_FILES: [&str; 2] = ["/init.environ.rc", "/data/system/environ/classpath"];
/// The native link.
pub const LINK: &str = "eth0";
/// What Android writes the address back with.
pub const IPCONFIGSTORE: &str = "/vendor/bin/ipconfigstore";
/// Android's property reader.
pub const GETPROP: &str = "/system/bin/getprop";
/// Android's route tool.
pub const IP: &str = "/system/bin/ip";

/// The fixed arguments of Android's init.
pub const FIXED_ARGUMENTS: [&str; 9] = [
    "qemu=1",
    "androidboot.hardware=redroid",
    "androidboot.use_memfd=1",
    "androidboot.selinux=permissive",
    "androidboot.redroid_gpu_mode=guest",
    "androidboot.redroid_width=720",
    "androidboot.redroid_height=1280",
    "androidboot.redroid_dpi=240",
    "androidboot.redroid_fps=30",
];

/// The interval between two looks of the readiness check.
pub const POLL: Duration = Duration::from_millis(250);
/// The readiness check's window by default.
pub const DEFAULT_WINDOW: Duration = Duration::from_secs(10);
/// How long Android's init may be missing before the boot is judged never to complete.
pub const INIT_GRACE: Duration = Duration::from_secs(5);

/// The readiness check's verdicts, as exit statuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Ready = 0,
    NotYet = 1,
    NeverCompletes = 2,
    Failed = 3,
}

/// Android init's arguments: the fixed ones, then the guest's resolvers.
pub fn init_arguments(network: Option<&NetworkArguments>) -> Vec<String> {
    let mut args: Vec<String> = FIXED_ARGUMENTS.iter().map(|a| a.to_string()).collect();
    let resolvers: Vec<IpAddr> = network.and_then(|n| n.dns).into_iter().collect();
    args.push(format!("androidboot.redroid_net_ndns={}", resolvers.len()));
    for (index, resolver) in resolvers.iter().enumerate() {
        args.push(format!(
            "androidboot.redroid_net_dns{}={resolver}",
            index + 1
        ));
    }
    args
}

/// The `export NAME VALUE` lines of an init script or an environ file, in order; a later
/// export of a name wins where they are applied.
pub fn parse_exports(text: &str) -> Vec<(String, String)> {
    text.lines()
        .filter_map(|line| {
            let mut words = line.trim().splitn(3, char::is_whitespace);
            if words.next()? != "export" {
                return None;
            }
            let name = words.next()?.trim();
            let value = words.next().unwrap_or("").trim();
            (!name.is_empty()).then(|| (name.to_string(), value.to_string()))
        })
        .collect()
}

/// Whether `ip route show table all` names a default route over `link` in a table of the link's
/// own: Android's per-link table, not the main or local one.
pub fn table_has_default(routes: &str, link: &str) -> bool {
    routes.lines().any(|line| {
        let words: Vec<&str> = line.split_whitespace().collect();
        if words.first() != Some(&"default") {
            return false;
        }
        let after = |key: &str| {
            words
                .windows(2)
                .find(|pair| pair[0] == key)
                .map(|pair| pair[1])
        };
        after("dev") == Some(link) && after("table").is_some_and(|t| t != "main" && t != "local")
    })
}

/// `--android-ready`'s window: `--for-ms N`, else the default.
pub fn parse_ready_args(args: &[String]) -> Result<Duration, String> {
    match args {
        [] => Ok(DEFAULT_WINDOW),
        [flag, ms] if flag == "--for-ms" => ms
            .parse::<u64>()
            .map(Duration::from_millis)
            .map_err(|_| format!("`--for-ms {ms}` is not a number of milliseconds")),
        _ => Err(format!("unknown arguments `{}`", args.join(" "))),
    }
}

/// The command after `--android-exec`'s `--`.
pub fn parse_exec_args(args: &[String]) -> Result<Vec<String>, String> {
    match args.split_first() {
        Some((separator, command)) if separator == "--" && !command.is_empty() => {
            Ok(command.to_vec())
        }
        _ => Err("usage: --android-exec -- PROGRAM [ARG...]".to_string()),
    }
}

/// What one look of the readiness check saw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Look {
    /// Android's init runs.
    pub init_running: bool,
    /// For how long, up to now, it has not been running.
    pub missing_for: Duration,
    /// `sys.boot_completed` is `1`.
    pub boot_completed: bool,
    /// The guest has a network.
    pub networked: bool,
    /// Android's table for the link holds a default route.
    pub default_route: bool,
}

/// The verdict of one look: `None` to look again.
pub fn judge(look: &Look) -> Option<Verdict> {
    if !look.init_running {
        return (look.missing_for >= INIT_GRACE).then_some(Verdict::NeverCompletes);
    }
    (look.boot_completed && (!look.networked || look.default_route)).then_some(Verdict::Ready)
}

/// The ICMPv6 router solicitation: type 133, code 0, the checksum the kernel fills, reserved.
pub const ROUTER_SOLICITATION: [u8; 8] = [133, 0, 0, 0, 0, 0, 0, 0];

#[cfg(target_os = "linux")]
pub use linux::{exec, init, ready};

/// The Android modes: this system is no Linux guest.
#[cfg(not(target_os = "linux"))]
pub fn init() -> u8 {
    crate::log::line("--android-init: this system is no Linux guest");
    1
}

/// The Android modes: this system is no Linux guest.
#[cfg(not(target_os = "linux"))]
pub fn exec(_args: &[String]) -> u8 {
    crate::log::line("--android-exec: this system is no Linux guest");
    1
}

/// The Android modes: this system is no Linux guest.
#[cfg(not(target_os = "linux"))]
pub fn ready(_args: &[String]) -> u8 {
    crate::log::line("--android-ready: this system is no Linux guest");
    Verdict::Failed as u8
}

#[cfg(target_os = "linux")]
mod linux {
    use std::os::fd::AsFd as _;
    use std::os::unix::process::ExitStatusExt as _;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    use rustix::mount::{MountPropagationFlags, UnmountFlags, mount_change, unmount};
    use rustix::thread::{LinkNameSpaceType, UnshareFlags, move_into_link_name_space};

    use super::*;

    fn log(mode: &str, text: &str) {
        crate::log::line(&format!("--android-{mode}: {text}"));
    }

    /// Unshares the namespaces of Android's init; the `--android-init` process has one thread.
    #[allow(unsafe_code)]
    fn unshare_for_android() -> rustix::io::Result<()> {
        let flags = UnshareFlags::NEWNS
            | UnshareFlags::NEWUTS
            | UnshareFlags::NEWIPC
            | UnshareFlags::NEWCGROUP
            | UnshareFlags::NEWPID;
        // SAFETY: the descriptor table is not unshared, so no thread observes another table's
        // descriptors; this process runs no other thread.
        unsafe { rustix::thread::unshare_unsafe(flags) }
    }

    /// `--android-init`: starts Android's init and writes its PID.
    pub fn init() -> u8 {
        let network = match crate::boot_arguments() {
            Ok(boot) => boot.network,
            Err(error) => {
                log("init", &format!("the command line is refused: {error}"));
                return 1;
            }
        };
        if let Err(error) = unshare_for_android() {
            log(
                "init",
                &format!("cannot make Android's namespaces: {error}"),
            );
            return 1;
        }
        // Android's mounts stay its own, and the guest's cgroup2 mount leaves its view.
        if let Err(error) = mount_change(
            "/",
            MountPropagationFlags::PRIVATE | MountPropagationFlags::REC,
        ) {
            log("init", &format!("cannot make the mounts private: {error}"));
            return 1;
        }
        let _ = unmount("/sys/fs/cgroup", UnmountFlags::DETACH);
        let child = Command::new(ANDROID_INIT)
            .args(init_arguments(network.as_ref()))
            .env_clear()
            .current_dir("/")
            .stdin(Stdio::null())
            .spawn();
        let child = match child {
            Ok(child) => child,
            Err(error) => {
                log("init", &format!("cannot start {ANDROID_INIT}: {error}"));
                return 1;
            }
        };
        if let Err(error) = std::fs::write(PID_FILE, format!("{}\n", child.id())) {
            log("init", &format!("cannot write {PID_FILE}: {error}"));
            return 1;
        }
        // The guest's PID 1 reaps Android's init once this process ends.
        0
    }

    fn android_pid() -> Option<u32> {
        let pid: u32 = std::fs::read_to_string(PID_FILE)
            .ok()?
            .trim()
            .parse()
            .ok()?;
        std::path::Path::new(&format!("/proc/{pid}"))
            .exists()
            .then_some(pid)
    }

    /// Enters Android's namespaces: those of its init.
    fn enter(pid: u32) -> Result<(), String> {
        for (name, kind) in [
            ("cgroup", LinkNameSpaceType::ControlGroup),
            ("ipc", LinkNameSpaceType::InterProcessCommunication),
            ("uts", LinkNameSpaceType::HostNameAndNISDomainName),
            ("pid", LinkNameSpaceType::ProcessID),
            ("mnt", LinkNameSpaceType::Mount),
        ] {
            let path = format!("/proc/{pid}/ns/{name}");
            let ns = std::fs::File::open(&path).map_err(|e| format!("cannot open {path}: {e}"))?;
            move_into_link_name_space(ns.as_fd(), Some(kind))
                .map_err(|e| format!("cannot enter {path}: {e}"))?;
        }
        std::env::set_current_dir("/").map_err(|e| format!("cannot enter Android's root: {e}"))
    }

    /// `--android-exec`: runs the program in Android's namespaces and answers its status.
    pub fn exec(args: &[String]) -> u8 {
        let command = match parse_exec_args(args) {
            Ok(command) => command,
            Err(why) => {
                log("exec", &why);
                return crate::env_exec::REFUSED;
            }
        };
        let Some(pid) = android_pid() else {
            log("exec", "Android's init is not running");
            return crate::env_exec::REFUSED;
        };
        if let Err(why) = enter(pid) {
            log("exec", &why);
            return crate::env_exec::REFUSED;
        }
        let mut env: Vec<(String, String)> = Vec::new();
        for file in ENVIRON_FILES {
            if let Ok(text) = std::fs::read_to_string(file) {
                env.extend(parse_exports(&text));
            }
        }
        // A child, so the program is in Android's PID namespace.
        match Command::new(&command[0])
            .args(&command[1..])
            .env_clear()
            .envs(env)
            .status()
        {
            Ok(status) => match (status.code(), status.signal()) {
                (Some(code), _) => u8::try_from(code).unwrap_or(1),
                (None, Some(signal)) => u8::try_from(128 + signal).unwrap_or(255),
                (None, None) => 1,
            },
            Err(error) => {
                log("exec", &format!("cannot execute `{}`: {error}", command[0]));
                if error.kind() == std::io::ErrorKind::NotFound {
                    crate::env_exec::NOT_FOUND
                } else {
                    crate::env_exec::NOT_EXECUTABLE
                }
            }
        }
    }

    /// Runs `program` in Android's namespaces through `--android-exec` and answers its output.
    fn in_android(program: &[&str]) -> Result<String, String> {
        let exe = std::fs::read_link("/proc/self/exe").map_err(|e| e.to_string())?;
        let output = Command::new(exe)
            .arg("--android-exec")
            .arg("--")
            .args(program)
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .output()
            .map_err(|e| e.to_string())?;
        if !output.status.success() {
            return Err(format!(
                "`{}` exited with {}",
                program.join(" "),
                output.status
            ));
        }
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    }

    /// `--android-ready`: the readiness check's exit status.
    pub fn ready(args: &[String]) -> u8 {
        let window = match parse_ready_args(args) {
            Ok(window) => window,
            Err(why) => {
                log("ready", &why);
                return Verdict::Failed as u8;
            }
        };
        let network = match crate::boot_arguments() {
            Ok(boot) => boot.network,
            Err(error) => {
                log("ready", &format!("the command line is refused: {error}"));
                return Verdict::Failed as u8;
            }
        };
        let start = Instant::now();
        let mut missing_since: Option<Instant> = None;
        let mut stored = false;
        loop {
            let running = android_pid().is_some();
            let now = Instant::now();
            let missing_for = if running {
                missing_since = None;
                Duration::ZERO
            } else {
                now - *missing_since.get_or_insert(now)
            };
            let boot_completed = running
                && in_android(&[GETPROP, "sys.boot_completed"]).is_ok_and(|out| out.trim() == "1");
            let mut default_route = false;
            if boot_completed && let Some(network) = &network {
                if let Err(error) = write_back(network, &mut stored) {
                    log("ready", &format!("the address write-back failed: {error}"));
                    return Verdict::Failed as u8;
                }
                default_route = in_android(&[IP, "route", "show", "table", "all"])
                    .is_ok_and(|out| table_has_default(&out, LINK))
                    || in_android(&[IP, "-6", "route", "show", "table", "all"])
                        .is_ok_and(|out| table_has_default(&out, LINK));
            }
            let look = Look {
                init_running: running,
                missing_for,
                boot_completed,
                networked: network.is_some(),
                default_route,
            };
            if let Some(verdict) = judge(&look) {
                if verdict == Verdict::Ready
                    && let Some(network) = network.as_ref().filter(|n| n.ipv4.is_none())
                    && let Err(error) = solicit_router(network)
                {
                    log("ready", &format!("the router solicitation failed: {error}"));
                }
                return verdict as u8;
            }
            if start.elapsed() + POLL > window {
                return Verdict::NotYet as u8;
            }
            std::thread::sleep(POLL);
        }
    }

    /// Writes back the IPv4 address Android's network setup cleared, and has Android store it once.
    fn write_back(network: &NetworkArguments, stored: &mut bool) -> Result<(), String> {
        let steps = crate::net::write_back(network);
        if steps.is_empty() {
            return Ok(());
        }
        // Android's guest is no sentry guest, and these steps write no resolver file.
        crate::net::run(&steps, crate::net::ResolverFile::default()).map_err(|e| e.to_string())?;
        if !*stored {
            in_android(&[IPCONFIGSTORE])?;
            *stored = true;
        }
        Ok(())
    }

    /// Sends one router solicitation on the link, so the node's advertisement names its resolver.
    fn solicit_router(_network: &NetworkArguments) -> Result<(), String> {
        use rustix::net::{
            AddressFamily, SendFlags, SocketAddrV6, SocketType, ipproto, sendto, socket, sockopt,
        };

        let index = agentrun_rtnl::NetlinkSocket::open()
            .and_then(|mut s| s.link_index(LINK))
            .map_err(|e| e.to_string())?;
        let fd = socket(AddressFamily::INET6, SocketType::RAW, Some(ipproto::ICMPV6))
            .map_err(|e| e.to_string())?;
        sockopt::set_ipv6_multicast_hops(&fd, 255).map_err(|e| e.to_string())?;
        let all_routers = SocketAddrV6::new(
            std::net::Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 2),
            0,
            0,
            index,
        );
        sendto(&fd, &ROUTER_SOLICITATION, SendFlags::empty(), &all_routers)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
#[path = "android.test.rs"]
mod tests;

//! Android mode: a Redroid userspace under the agent.
//!
//! - `--android-init` runs Android's `/init` as PID 1 of new mount, UTS, IPC, cgroup and PID
//!   namespaces, with the guest's cgroup2 mount out of its view, under the fixed arguments and the
//!   guest's IPv4 resolver, and records it in `/run/agentrun-agent/android-init.pid`: its PID and
//!   when it started. The agent's collector clears the record when it ends. A copy of the image's
//!   `/system/build.prop` lies over the file there, with what a guest needs before the image's own
//!   lines ([`properties`]).
//! - `--android-exec -- PROGRAM [ARG...]` runs a program in those namespaces with the environment
//!   Android's init gives its services: its own, then the exports of `/init.environ.rc` and of
//!   `/data/system/environ/classpath`.
//! - `--android-ready [--for-ms N]` looks every 250 ms (10 s by default) whether Android has
//!   booted: it reports `sys.boot_completed=1`, its services are registered ([`SERVICES`]) and,
//!   with a network, its table for the link holds a default route. It then gives back, once, what
//!   Android's network setup took. It exits 0 ready, 1 not ready yet, 2 when Android's init has not
//!   been running for a 5 s grace, 3 when the check failed, with its reason on standard error.
//! - `--android-serving` looks once whether an Android that has booted still has its services: its
//!   property says "booted" also while its system server is gone. It exits 0 when they are there, 1
//!   when one is missing, 2 when Android's init is not running, 3 when the look failed, and names
//!   what is missing on standard error.
//!
//! Android sets an IPv4 network up by itself, from the link's address. Without IPv4 it takes its
//! resolver only from a router's advertisement, which the node sends to a guest that asks: the
//! check gives the guest its IPv6 back once Android has turned it on again, asks once, and then
//! waits for Android's route.

use std::ffi::OsString;
use std::net::{IpAddr, Ipv6Addr};
use std::time::Duration;

use agentrun_guest_wire::boot::NetworkArguments;

/// Where the agent keeps which process Android's init is.
pub const PID_FILE: &str = "/run/agentrun-agent/android-init.pid";
/// Android's init in the template's root.
pub const ANDROID_INIT: &str = "/init";
/// The files whose exports make a service's environment.
pub const ENVIRON_FILES: [&str; 2] = ["/init.environ.rc", "/data/system/environ/classpath"];
/// The native link.
pub const LINK: &str = "eth0";
/// What makes Android's static network from the link's IPv4 address, at Android's boot.
pub const IPCONFIGSTORE: &str = "/vendor/bin/ipconfigstore";
/// The search path that Android's init starts with.
pub const INIT_PATH: &str = "/system/bin:/system/xbin";
/// Android's property reader.
pub const GETPROP: &str = "/system/bin/getprop";
/// Android's route tool.
pub const IP: &str = "/system/bin/ip";
/// Android's tool for its registered services.
pub const SERVICE: &str = "/system/bin/service";
/// The services without which nothing of Android can be used: its composer, its input and what
/// starts applications. `sys.boot_completed` stays set when they are gone.
pub const SERVICES: [&str; 3] = ["SurfaceFlinger", "input", "activity"];
/// The first property file that Android's init loads.
pub const BUILD_PROP: &str = "/system/build.prop";
/// The copy of it that a guest's Android reads.
pub const PROPERTIES: &str = "/run/agentrun-agent/android-build.prop";
/// Where an image keeps its OpenGL drivers.
const EGL_DIRECTORIES: [&str; 2] = ["/vendor/lib64/egl", "/system/lib64"];
/// The OpenGL drivers of a guest without a graphics processor and the library of each, in the order
/// in which the image's own script takes them.
const EGL_DRIVERS: [(&str, &str); 2] = [
    ("angle", "libEGL_angle.so"),
    ("swiftshader", "libEGL_swiftshader.so"),
];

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

/// Android init's arguments: the fixed ones, then the guest's resolver. The static network that
/// takes it is an IPv4 one and refuses an IPv6 resolver, with which Android would not boot.
pub fn init_arguments(network: Option<&NetworkArguments>) -> Vec<String> {
    let mut args: Vec<String> = FIXED_ARGUMENTS.iter().map(|a| a.to_string()).collect();
    let resolver = network
        .filter(|network| network.ipv4.is_some())
        .and_then(|network| network.dns)
        .filter(IpAddr::is_ipv4);
    if let Some(resolver) = resolver {
        args.push("androidboot.redroid_net_ndns=1".to_string());
        args.push(format!("androidboot.redroid_net_dns1={resolver}"));
    }
    args
}

/// The OpenGL driver that the image's own script would name, of the files that `exists` finds: none
/// where the image has neither.
pub fn egl_driver(exists: impl Fn(&str) -> bool) -> Option<&'static str> {
    let holds = |library: &str| {
        EGL_DIRECTORIES
            .iter()
            .any(|directory| exists(&format!("{directory}/{library}")))
    };
    EGL_DRIVERS
        .iter()
        .find(|(_, library)| holds(library))
        .map(|(driver, _)| *driver)
}

/// The property file of a guest's Android: two lines, then the `image`'s own. A later line of a name
/// wins, and so does a later file: what the image sets itself holds.
///
/// - The composer compiles no shader ahead. It does so at a real-time priority, for seconds, and
///   without a graphics processor nothing else runs on that CPU meanwhile. It compiles each when a
///   picture first needs it.
/// - The OpenGL `driver` has its name before anything looks for one. The image's script names it a
///   stage of the boot after the first process that needs it, which ends without and starts again.
pub fn properties(image: &[u8], driver: Option<&str>) -> Vec<u8> {
    let mut text = b"service.sf.prime_shader_cache=0\n".to_vec();
    if let Some(driver) = driver {
        text.extend_from_slice(format!("ro.hardware.egl={driver}\n").as_bytes());
    }
    text.extend_from_slice(image);
    text
}

/// Whether Android's tool says in `answer` that `service` is registered. It exits with 0 either way.
pub fn is_registered(answer: &str, service: &str) -> bool {
    answer.trim() == format!("Service {service}: found")
}

/// Which process Android's init is: a PID alone names another process once its own has ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InitRecord {
    /// Its PID in the guest.
    pub pid: u32,
    /// When it started, in ticks since the guest's boot.
    pub started: u64,
}

impl InitRecord {
    /// The record's text.
    pub fn text(&self) -> String {
        format!("{} {}\n", self.pid, self.started)
    }

    /// The record of `text`: none in a file that is empty, as it is before Android's init starts
    /// and after it ended.
    pub fn parse(text: &str) -> Option<Self> {
        let mut words = text.split_whitespace();
        let pid = words.next()?.parse().ok()?;
        let started = words.next()?.parse().ok()?;
        words
            .next()
            .is_none()
            .then_some(InitRecord { pid, started })
    }
}

/// When a process started, from its `/proc/<pid>/stat`: its 22nd field. The second is the
/// program's name in brackets, which may hold blanks and brackets.
pub fn started_at(stat: &str) -> Option<u64> {
    let (_, after_name) = stat.rsplit_once(')')?;
    after_name.split_whitespace().nth(19)?.parse().ok()
}

/// How a process ended, of what `waitid` says: its `si_code` is `CLD_EXITED` (1) or a signal's.
pub fn ended_text(code: i32, status: i32) -> String {
    match code {
        1 => format!("exit code {status}"),
        _ => format!("signal {status}"),
    }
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

/// The environment of a command in Android: what its init runs with, as `/proc` holds it, and then
/// the exports in their order. The last value of a name wins.
pub fn environment(init: &[u8], exports: &[(String, String)]) -> Vec<(OsString, OsString)> {
    use std::os::unix::ffi::OsStringExt as _;

    let own = init.split(|byte| *byte == 0).filter_map(|entry| {
        let at = entry.iter().position(|byte| *byte == b'=')?;
        let (name, value) = (entry[..at].to_vec(), entry[at + 1..].to_vec());
        Some((OsString::from_vec(name), OsString::from_vec(value)))
    });
    let exports = exports
        .iter()
        .map(|(name, value)| (name.into(), value.into()));
    let mut environment: Vec<(OsString, OsString)> = Vec::new();
    for (name, value) in own.chain(exports) {
        match environment.iter_mut().find(|(known, _)| *known == name) {
            Some(known) => known.1 = value,
            None => environment.push((name, value)),
        }
    }
    environment
}

/// What the guest's network asks of the readiness check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LinkKind {
    /// The guest has no network.
    None,
    /// It has IPv4, which Android sets up by itself.
    Ipv4,
    /// It has IPv6 alone: Android waits for a router's advertisement.
    Ipv6Only,
}

impl LinkKind {
    /// The kind of `network`.
    pub fn of(network: Option<&NetworkArguments>) -> Self {
        match network {
            Some(network) if network.ipv4.is_some() => LinkKind::Ipv4,
            Some(network) if network.ipv6.is_some() => LinkKind::Ipv6Only,
            _ => LinkKind::None,
        }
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
    /// What the guest's network asks.
    pub link: LinkKind,
    /// Android has turned the link's IPv6 off and on again ([`ipv6_restarted`]).
    pub ipv6_restarted: bool,
    /// This check asked for a router's advertisement.
    pub solicited: bool,
    /// Android's table for the link holds a default route.
    pub default_route: bool,
    /// Android's services are registered.
    pub serving: bool,
}

/// What follows from one look.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    /// Look again.
    Again,
    /// Give the network back what Android took; the guest is then ready.
    Restore,
    /// Give the network back what Android took, and ask for a router's advertisement.
    Solicit,
    /// The check ends.
    End(Verdict),
}

/// What follows from `look`. Nothing is written before Android's own setup is over: what is written
/// while it runs, it clears.
pub fn next_step(look: &Look) -> Step {
    if !look.init_running {
        return match look.missing_for >= INIT_GRACE {
            true => Step::End(Verdict::NeverCompletes),
            false => Step::Again,
        };
    }
    if !look.boot_completed {
        return Step::Again;
    }
    match look.link {
        // Its services may come after its network: neither waits for the other.
        LinkKind::Ipv6Only if !look.solicited && look.ipv6_restarted => Step::Solicit,
        _ if !look.serving => Step::Again,
        LinkKind::None => Step::End(Verdict::Ready),
        LinkKind::Ipv4 if look.default_route => Step::Restore,
        LinkKind::Ipv6Only if look.solicited && look.default_route => Step::End(Verdict::Ready),
        LinkKind::Ipv4 | LinkKind::Ipv6Only => Step::Again,
    }
}

/// Whether Android has turned the link's IPv6 off and on again, by the values of its `accept_ra`
/// and `disable_ipv6`: it then takes advertisements, which the guest's network init had turned off.
pub fn ipv6_restarted(accept_ra: &str, disable_ipv6: &str) -> bool {
    accept_ra.trim() == "2" && disable_ipv6.trim() == "0"
}

/// The group that every router of a link is in.
const ALL_ROUTERS: Ipv6Addr = Ipv6Addr::new(0xff02, 0, 0, 0, 0, 0, 0, 2);
/// ICMPv6 as the next header of an IPv6 packet.
const ICMPV6: u8 = 58;

/// A router solicitation with its IPv6 header, from the unspecified address. The node's kernel
/// notes the sender of any other as a neighbour, in a table that all its guests share, so the node
/// admits only this one.
pub fn router_solicitation() -> [u8; 48] {
    let mut packet = [0; 48];
    packet[0] = 6 << 4;
    packet[5] = 8;
    packet[6] = ICMPV6;
    // The most hops there are: one that a router passed on has fewer.
    packet[7] = 255;
    packet[24..40].copy_from_slice(&ALL_ROUTERS.octets());
    packet[40] = 133;
    let sum = icmpv6_checksum(&packet[8..40], &packet[40..]);
    packet[42..44].copy_from_slice(&sum.to_be_bytes());
    packet
}

/// The checksum of an ICMPv6 `message` between `addresses`, the source's bytes and then the
/// destination's: the complement of the ones' complement sum of both, the length and the protocol.
fn icmpv6_checksum(addresses: &[u8], message: &[u8]) -> u16 {
    let words = |bytes: &[u8]| -> u32 {
        bytes
            .chunks(2)
            .map(|pair| {
                u32::from(u16::from_be_bytes([
                    pair[0],
                    pair.get(1).copied().unwrap_or(0),
                ]))
            })
            .sum()
    };
    let length = u32::try_from(message.len()).unwrap_or(u32::MAX);
    let mut sum = words(addresses) + words(message) + length + u32::from(ICMPV6);
    while sum > 0xffff {
        sum = (sum & 0xffff) + (sum >> 16);
    }
    !(sum as u16)
}

#[cfg(target_os = "linux")]
pub use linux::{ended, exec, init, ready, recorded_pid, serving};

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

/// The Android modes: this system is no Linux guest.
#[cfg(not(target_os = "linux"))]
pub fn serving(_args: &[String]) -> u8 {
    crate::log::line("--android-serving: this system is no Linux guest");
    Verdict::Failed as u8
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io::Write as _;
    use std::os::fd::AsFd as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    use std::os::unix::process::ExitStatusExt as _;
    use std::process::{Command, Stdio};
    use std::time::Instant;

    use rustix::mount::{MountPropagationFlags, UnmountFlags, mount_bind, mount_change, unmount};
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

    /// `--android-init`: starts Android's init and records it.
    pub fn init() -> u8 {
        match launch() {
            // The guest's PID 1 reaps Android's init once this process ends.
            Ok(()) => 0,
            Err(why) => {
                log("init", &why);
                1
            }
        }
    }

    fn launch() -> Result<(), String> {
        let boot = crate::boot_arguments()
            .map_err(|error| format!("the command line is refused: {error}"))?;
        let network = boot.network;
        // Both in the guest's own view: Android's init mounts in this process's, over either path.
        let mut record = std::fs::File::create(PID_FILE)
            .map_err(|error| format!("cannot make {PID_FILE}: {error}"))?;
        let proc =
            std::fs::File::open("/proc").map_err(|error| format!("cannot open /proc: {error}"))?;
        unshare_for_android()
            .map_err(|error| format!("cannot make Android's namespaces: {error}"))?;
        // Android's mounts stay its own, and the guest's cgroup2 mount leaves its view.
        mount_change(
            "/",
            MountPropagationFlags::PRIVATE | MountPropagationFlags::REC,
        )
        .map_err(|error| format!("cannot make the mounts private: {error}"))?;
        // Of a guest without IPv4 it would make a static network with no address, on which
        // Android's boot fails over and over. In its place Android takes what the link offers.
        if network.is_none_or(|network| network.ipv4.is_none())
            && std::path::Path::new(IPCONFIGSTORE).exists()
        {
            mount_bind("/dev/null", IPCONFIGSTORE)
                .map_err(|error| format!("cannot keep {IPCONFIGSTORE} from Android: {error}"))?;
        }
        give_properties()?;
        // Left in its view, it is the whole tree, in which Android could leave the workload's
        // cgroup and with it every limit. Nothing mounted there is no error.
        match unmount("/sys/fs/cgroup", UnmountFlags::DETACH) {
            Ok(()) | Err(rustix::io::Errno::INVAL) => {}
            Err(error) => {
                return Err(format!(
                    "cannot take the guest's cgroups out of Android's view: {error}"
                ));
            }
        }
        let child = Command::new(ANDROID_INIT)
            .args(init_arguments(network.as_ref()))
            .env_clear()
            .env("PATH", INIT_PATH)
            .current_dir("/")
            .stdin(Stdio::null())
            .spawn()
            .map_err(|error| format!("cannot start {ANDROID_INIT}: {error}"))?;
        let started = stat_below(&proc, child.id())
            .ok()
            .and_then(|stat| started_at(&stat))
            .ok_or_else(|| format!("cannot read when {ANDROID_INIT} started"))?;
        let entry = InitRecord {
            pid: child.id(),
            started,
        };
        record
            .write_all(entry.text().as_bytes())
            .map_err(|error| format!("cannot write {PID_FILE}: {error}"))
    }

    /// Lays the guest's property file over the image's, in this mount namespace alone: nothing is
    /// written to the sandbox's disk.
    fn give_properties() -> Result<(), String> {
        let image = std::fs::read(BUILD_PROP)
            .map_err(|error| format!("cannot read {BUILD_PROP}: {error}"))?;
        let driver = egl_driver(|path| std::path::Path::new(path).exists());
        std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(PROPERTIES)
            .and_then(|mut file| file.write_all(&properties(&image, driver)))
            .map_err(|error| format!("cannot write {PROPERTIES}: {error}"))?;
        mount_bind(PROPERTIES, BUILD_PROP)
            .map_err(|error| format!("cannot lay {PROPERTIES} over {BUILD_PROP}: {error}"))
    }

    /// The `stat` of the process `pid` below the open `/proc`.
    fn stat_below(proc: &std::fs::File, pid: u32) -> std::io::Result<String> {
        let flags = rustix::fs::OFlags::RDONLY | rustix::fs::OFlags::CLOEXEC;
        let stat = rustix::fs::openat(
            proc,
            format!("{pid}/stat"),
            flags,
            rustix::fs::Mode::empty(),
        )?;
        std::io::read_to_string(std::fs::File::from(stat))
    }

    fn start_of(pid: u32) -> Option<u64> {
        started_at(&std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?)
    }

    fn record() -> Option<InitRecord> {
        InitRecord::parse(&std::fs::read_to_string(PID_FILE).ok()?)
    }

    /// The PID that the launcher recorded: what the agent's collector looks for.
    pub fn recorded_pid() -> Option<u32> {
        record().map(|record| record.pid)
    }

    /// Android's init ended, as the collector saw: nothing starts it again. No later process of its
    /// PID is taken for it.
    pub fn ended(how: &str) {
        crate::log::line(&format!("Android's init ended with {how}"));
        if let Err(error) = std::fs::write(PID_FILE, "") {
            crate::log::line(&format!("cannot clear {PID_FILE}: {error}"));
        }
    }

    /// The PID of Android's init, while it runs.
    fn android_pid() -> Option<u32> {
        let record = record()?;
        (start_of(record.pid) == Some(record.started)).then_some(record.pid)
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
        // Before its namespaces are entered: `/proc` is another there, and so is the PID.
        let own = match std::fs::read(format!("/proc/{pid}/environ")) {
            Ok(own) => own,
            Err(error) => {
                log(
                    "exec",
                    &format!("cannot read the environment of Android's init: {error}"),
                );
                return crate::env_exec::REFUSED;
            }
        };
        if let Err(why) = enter(pid) {
            log("exec", &why);
            return crate::env_exec::REFUSED;
        }
        let exports: Vec<(String, String)> = ENVIRON_FILES
            .iter()
            .filter_map(|file| std::fs::read_to_string(file).ok())
            .flat_map(|text| parse_exports(&text))
            .collect();
        // A child, so the program is in Android's PID namespace.
        match Command::new(&command[0])
            .args(&command[1..])
            .env_clear()
            .envs(environment(&own, &exports))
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
        match check(args) {
            Ok(verdict) => verdict as u8,
            Err(why) => {
                log("ready", &why);
                Verdict::Failed as u8
            }
        }
    }

    /// `--android-serving`: one look's exit status.
    pub fn serving(args: &[String]) -> u8 {
        if !args.is_empty() {
            log(
                "serving",
                &format!("unknown arguments `{}`", args.join(" ")),
            );
            return Verdict::Failed as u8;
        }
        if android_pid().is_none() {
            log("serving", "Android's init is not running");
            return Verdict::NeverCompletes as u8;
        }
        match missing_service() {
            Ok(None) => Verdict::Ready as u8,
            Ok(Some(service)) => {
                log(
                    "serving",
                    &format!("the service {service} is not registered"),
                );
                Verdict::NotYet as u8
            }
            Err(why) => {
                log("serving", &why);
                Verdict::Failed as u8
            }
        }
    }

    /// The first of Android's services that is not registered.
    fn missing_service() -> Result<Option<&'static str>, String> {
        for service in SERVICES {
            if !is_registered(&in_android(&[SERVICE, "check", service])?, service) {
                return Ok(Some(service));
            }
        }
        Ok(None)
    }

    fn check(args: &[String]) -> Result<Verdict, String> {
        let window = parse_ready_args(args)?;
        let network = crate::boot_arguments()
            .map_err(|error| format!("the command line is refused: {error}"))?
            .network;
        let link = LinkKind::of(network.as_ref());
        let start = Instant::now();
        let mut missing_since: Option<Instant> = None;
        let mut solicited = false;
        loop {
            let init_running = android_pid().is_some();
            let now = Instant::now();
            let missing_for = match init_running {
                true => {
                    missing_since = None;
                    Duration::ZERO
                }
                false => now - *missing_since.get_or_insert(now),
            };
            let boot_completed = init_running
                && in_android(&[GETPROP, "sys.boot_completed"]).is_ok_and(|out| out.trim() == "1");
            let step = next_step(&Look {
                init_running,
                missing_for,
                boot_completed,
                link,
                ipv6_restarted: boot_completed
                    && link == LinkKind::Ipv6Only
                    && !solicited
                    && ipv6_restarted(&ipv6_setting("accept_ra"), &ipv6_setting("disable_ipv6")),
                solicited,
                default_route: boot_completed && has_default_route(link),
                serving: boot_completed && missing_service().is_ok_and(|missing| missing.is_none()),
            });
            match step {
                Step::Again => {}
                Step::Restore => {
                    restore(network.as_ref())?;
                    return Ok(Verdict::Ready);
                }
                Step::Solicit => {
                    restore(network.as_ref())?;
                    solicit_router().map_err(|error| {
                        format!("cannot ask for a router's advertisement: {error}")
                    })?;
                    solicited = true;
                }
                Step::End(verdict) => return Ok(verdict),
            }
            if start.elapsed() + POLL > window {
                return Ok(Verdict::NotYet);
            }
            std::thread::sleep(POLL);
        }
    }

    /// Whether Android's own table for the link holds the default route of the family that Android
    /// sets its network up with.
    fn has_default_route(link: LinkKind) -> bool {
        let table: &[&str] = match link {
            LinkKind::None => return false,
            LinkKind::Ipv4 => &[IP, "route", "show", "table", "all"],
            LinkKind::Ipv6Only => &[IP, "-6", "route", "show", "table", "all"],
        };
        in_android(table).is_ok_and(|out| table_has_default(&out, LINK))
    }

    /// An IPv6 setting of the link; empty where it cannot be read.
    fn ipv6_setting(name: &str) -> String {
        std::fs::read_to_string(format!("/proc/sys/net/ipv6/conf/{LINK}/{name}"))
            .unwrap_or_default()
    }

    /// Gives the network back what Android's setup took.
    fn restore(network: Option<&NetworkArguments>) -> Result<(), String> {
        let steps = network.map(crate::net::restoration).unwrap_or_default();
        // Android's guest is no sentry guest, and these steps write no resolver file.
        crate::net::run(&steps, crate::net::ResolverFile::default())
            .map_err(|error| format!("cannot give the network back what Android took: {error}"))
    }

    /// Sends one router solicitation on the link. The socket takes the packet with its header: one
    /// that makes the header picks its own source.
    fn solicit_router() -> Result<(), String> {
        use rustix::net::{
            AddressFamily, SendFlags, SocketAddrV6, SocketType, ipproto, sendto, socket,
        };

        let index = agentrun_rtnl::NetlinkSocket::open()
            .and_then(|mut s| s.link_index(LINK))
            .map_err(|e| e.to_string())?;
        let fd = socket(AddressFamily::INET6, SocketType::RAW, Some(ipproto::RAW))
            .map_err(|e| e.to_string())?;
        let to = SocketAddrV6::new(ALL_ROUTERS, 0, 0, index);
        sendto(&fd, &router_solicitation(), SendFlags::empty(), &to)
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
#[path = "android.test.rs"]
mod tests;

//! The command line. Each word of an option is an argument of its own, so a path may hold a
//! colon. The arguments are read whole before anything else happens: a refused argument changes
//! nothing of the process.

use std::ffi::OsString;
use std::os::unix::ffi::OsStrExt;

use agentrun_sentry_kernel::net::Features;
use agentrun_sentry_kernel::net::features::NETWORK_NAMESPACES;

use crate::error::{Error, usage};

/// The usage text `--help` prints.
pub const USAGE: &str = "\
usage: agentrun-sentry [options] [--exec PROG ARGS...]
  --aspace-fd FD                  the switcher device (default: open /dev/aspace)
  --control-fd FD                 a listening Unix stream socket the launcher bound
  --bind-fd FD DEST               bind the directory FD names at DEST of the view
  --bind SRC DEST                 bind the directory SRC at DEST of the view
  --bind-file-fd FD NAME DEST     bind the file NAME of directory FD at DEST (needs --bind-flags)
  --bind-flags FLAGS              the flags the next bind shows: r, s, d, x, or - for none
  --bind-point-fd FD              the launcher's bind point, for binds after the start
  --console-fd FD                 the console terminal
  --hostname NAME, --domainname NAME
  --uid N, --gid N, --cwd DIR     the program's identity and directory with --exec
  --confine DIR                   confine the sentry, with its empty root at DIR
  --userns-fd FD                  join this user namespace (needs --confine)
  --no-landlock-file-rules        no Landlock rule of a file (needs --confine)
  --tenant-user UID:GID[:G,G...]  the tenant's one user, no root (needs --confine)
  --netns-factory-fd FD           the launcher's maker of network namespaces and mounts
  --netns-broker FD               run as the broker on this channel
  --log-fd FD                     the log, one JSON line a record
  --watchdog S, --watchdog-action log|abort
  --indirect-branch-barrier       force the indirect branch barrier on before the first thread
  --no-guest-record-locks         keep the tenants' record locks in the sentry's table alone
  --close LIST                    close to the tenants, of their sockets, any of multicast,
                                  urgent_data, congestion_control, socket_timestamps
  --network-namespaces-max N      the most network namespaces at once beside the first, 0 to 64
  --dump PID, --dump-control SOCKET, --dump-symbols FILE
  --exec PROG ARGS...             run one program as the init process
  --help                          print this text
";

/// The flags a bind's view mount shows, from the letters of `--bind-flags`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BindFlags {
    pub read_only: bool,
    pub nosuid: bool,
    pub nodev: bool,
    pub noexec: bool,
}

impl BindFlags {
    /// Parses `r`, `s`, `d`, `x` or `-`; an empty value or another letter is refused.
    pub fn parse(text: &[u8]) -> Option<BindFlags> {
        if text == b"-" {
            return Some(BindFlags::default());
        }
        if text.is_empty() {
            return None;
        }
        let mut f = BindFlags::default();
        for &b in text {
            match b {
                b'r' => f.read_only = true,
                b's' => f.nosuid = true,
                b'd' => f.nodev = true,
                b'x' => f.noexec = true,
                _ => return None,
            }
        }
        Some(f)
    }
}

/// Where a bind's source comes from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BindSource {
    /// `--bind-fd`: a directory the launcher opened.
    Fd(i32),
    /// `--bind`: a directory the sentry opens itself.
    Path(Vec<u8>),
    /// `--bind-file-fd`: the one file `name` of the directory `fd`.
    File { fd: i32, name: Vec<u8> },
}

/// One bind of the view.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bind {
    pub source: BindSource,
    /// Its place in the view; starts with `/`.
    pub dest: Vec<u8>,
    /// The flags of a `--bind-flags` before it.
    pub flags: Option<BindFlags>,
}

impl Bind {
    pub fn is_file(&self) -> bool {
        matches!(self.source, BindSource::File { .. })
    }
}

/// `--tenant-user`: the tenant's one user.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TenantUser {
    pub uid: u32,
    pub gid: u32,
    pub groups: Vec<u32>,
}

impl TenantUser {
    /// Parses `UID:GID[:GROUP,GROUP...]`: unsigned decimals below 4,294,967,295, a UID other than
    /// 0, two or three fields.
    pub fn parse(text: &[u8]) -> Option<TenantUser> {
        let fields: Vec<&[u8]> = text.split(|&b| b == b':').collect();
        if fields.len() < 2 || fields.len() > 3 {
            return None;
        }
        let uid = id(fields[0])?;
        let gid = id(fields[1])?;
        if uid == 0 {
            return None;
        }
        let groups = match fields.get(2) {
            Some(list) => list.split(|&b| b == b',').map(id).collect::<Option<_>>()?,
            None => Vec::new(),
        };
        Some(TenantUser { uid, gid, groups })
    }
}

/// An unsigned decimal ID below 4,294,967,295: the "no change" ID is refused.
fn id(text: &[u8]) -> Option<u32> {
    if text.is_empty() || !text.iter().all(u8::is_ascii_digit) {
        return None;
    }
    let v: u64 = std::str::from_utf8(text).ok()?.parse().ok()?;
    if v >= u64::from(u32::MAX) {
        return None;
    }
    u32::try_from(v).ok()
}

/// What a finding of the watchdog thread does.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum WatchdogAction {
    #[default]
    Log,
    Abort,
}

/// The dump tool's arguments.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DumpArgs {
    pub pid: i32,
    pub control: Option<Vec<u8>>,
    pub symbols: Option<Vec<u8>>,
}

/// A sentry's options.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    pub aspace_fd: Option<i32>,
    pub control_fd: Option<i32>,
    /// Every bind, in the order given.
    pub binds: Vec<Bind>,
    pub bind_point_fd: Option<i32>,
    pub console_fd: Option<i32>,
    pub hostname: Option<Vec<u8>>,
    pub domainname: Option<Vec<u8>>,
    pub uid: u32,
    pub gid: u32,
    pub cwd: Vec<u8>,
    /// Whether `--uid` or `--gid` was given.
    pub uid_given: bool,
    pub gid_given: bool,
    pub confine: Option<Vec<u8>>,
    pub userns_fd: Option<i32>,
    pub no_landlock_file_rules: bool,
    pub tenant_user: Option<TenantUser>,
    pub netns_factory_fd: Option<i32>,
    pub netns_broker: Option<i32>,
    pub log_fd: Option<i32>,
    /// The watchdog's bound in seconds.
    pub watchdog: Option<u32>,
    pub watchdog_action: WatchdogAction,
    pub indirect_branch_barrier: bool,
    /// The tenants' record locks stay in the sentry's table: the guest kernel keeps none of
    /// them, so no process outside the sentry takes part in them.
    pub no_guest_record_locks: bool,
    /// What is open to the tenants of their sockets.
    pub features: Features,
    pub dump: Option<DumpArgs>,
    /// The program and its arguments.
    pub exec: Option<Vec<Vec<u8>>>,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            aspace_fd: None,
            control_fd: None,
            binds: Vec::new(),
            bind_point_fd: None,
            console_fd: None,
            hostname: None,
            domainname: None,
            uid: 0,
            gid: 0,
            cwd: b"/".to_vec(),
            uid_given: false,
            gid_given: false,
            confine: None,
            userns_fd: None,
            no_landlock_file_rules: false,
            tenant_user: None,
            netns_factory_fd: None,
            netns_broker: None,
            log_fd: None,
            watchdog: None,
            watchdog_action: WatchdogAction::Log,
            indirect_branch_barrier: false,
            no_guest_record_locks: false,
            features: Features::default(),
            dump: None,
            exec: None,
        }
    }
}

impl Options {
    /// Every descriptor an argument names, which the start's close keeps.
    pub fn named_fds(&self) -> Vec<i32> {
        let mut fds: Vec<i32> = [
            self.aspace_fd,
            self.control_fd,
            self.bind_point_fd,
            self.console_fd,
            self.userns_fd,
            self.netns_factory_fd,
            self.netns_broker,
            self.log_fd,
        ]
        .into_iter()
        .flatten()
        .collect();
        for b in &self.binds {
            match b.source {
                BindSource::Fd(fd) | BindSource::File { fd, .. } => fds.push(fd),
                BindSource::Path(_) => {}
            }
        }
        fds.sort_unstable();
        fds.dedup();
        fds
    }

    /// Step 3 of the start: the confinement options need `--confine`, and a `--uid` or `--gid`
    /// that is not 0 must name the tenant's one user.
    pub fn check(&self) -> Result<(), Error> {
        if self.confine.is_none() {
            for (given, name) in [
                (self.userns_fd.is_some(), "--userns-fd"),
                (self.no_landlock_file_rules, "--no-landlock-file-rules"),
                (self.tenant_user.is_some(), "--tenant-user"),
            ] {
                if given {
                    return Err(usage(format!("{name} requires --confine")));
                }
            }
        }
        if let Some(t) = &self.tenant_user {
            if self.uid != 0 && self.uid != t.uid {
                return Err(usage("--uid names another user than --tenant-user"));
            }
            if self.gid != 0 && self.gid != t.gid {
                return Err(usage("--gid names another group than --tenant-user"));
            }
        }
        Ok(())
    }

    /// The program's user and group: the one user's, else `--uid` and `--gid`.
    pub fn program_identity(&self) -> (u32, u32, Vec<u32>) {
        match &self.tenant_user {
            Some(t) => (t.uid, t.gid, t.groups.clone()),
            None => (self.uid, self.gid, Vec::new()),
        }
    }
}

/// What the command line asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// Print [`USAGE`] and end with status 0.
    Help,
    /// Run the dump tool.
    Dump(DumpArgs),
    /// Run as the broker on this channel, with the user namespace when one is named, and make at
    /// most so many network namespaces at once.
    Broker {
        channel: i32,
        userns: Option<i32>,
        network_namespaces: u32,
    },
    /// Run the sentry.
    Run(Box<Options>),
}

/// Parses the arguments after the program's name.
pub fn parse(args: &[OsString]) -> Result<Command, Error> {
    let mut o = Options::default();
    let mut words = args.iter().map(|a| a.as_bytes());
    let mut pending_flags: Option<BindFlags> = None;
    while let Some(word) = words.next() {
        let name = String::from_utf8_lossy(word).into_owned();
        if pending_flags.is_some() && !matches!(word, b"--bind" | b"--bind-fd" | b"--bind-file-fd")
        {
            return Err(usage("--bind-flags must come right before a bind"));
        }
        let mut value = || {
            words
                .next()
                .map(<[u8]>::to_vec)
                .ok_or_else(|| usage(format!("{name} needs a value")))
        };
        match word {
            b"--help" => return Ok(Command::Help),
            b"--aspace-fd" => o.aspace_fd = Some(fd(&name, &value()?)?),
            b"--control-fd" => o.control_fd = Some(fd(&name, &value()?)?),
            b"--bind-fd" => {
                let f = fd(&name, &value()?)?;
                let dest = dest(&value()?)?;
                o.binds.push(Bind {
                    source: BindSource::Fd(f),
                    dest,
                    flags: pending_flags.take(),
                });
            }
            b"--bind" => {
                let src = value()?;
                let dest = dest(&value()?)?;
                o.binds.push(Bind {
                    source: BindSource::Path(src),
                    dest,
                    flags: pending_flags.take(),
                });
            }
            b"--bind-file-fd" => {
                let f = fd(&name, &value()?)?;
                let file = value()?;
                let dest = dest(&value()?)?;
                if !plain_file_name(&file) {
                    return Err(usage("--bind-file-fd needs one plain name"));
                }
                let Some(flags) = pending_flags.take() else {
                    return Err(usage("--bind-file-fd requires --bind-flags before it"));
                };
                o.binds.push(Bind {
                    source: BindSource::File { fd: f, name: file },
                    dest,
                    flags: Some(flags),
                });
            }
            b"--bind-flags" => {
                let v = value()?;
                pending_flags = Some(
                    BindFlags::parse(&v)
                        .ok_or_else(|| usage("--bind-flags takes r, s, d, x or -"))?,
                );
            }
            b"--bind-point-fd" => o.bind_point_fd = Some(fd(&name, &value()?)?),
            b"--console-fd" => o.console_fd = Some(fd(&name, &value()?)?),
            b"--hostname" => o.hostname = Some(value()?),
            b"--domainname" => o.domainname = Some(value()?),
            b"--uid" => {
                o.uid = number(&name, &value()?)? as u32;
                o.uid_given = true;
            }
            b"--gid" => {
                o.gid = number(&name, &value()?)? as u32;
                o.gid_given = true;
            }
            b"--cwd" => o.cwd = value()?,
            b"--confine" => o.confine = Some(value()?),
            b"--userns-fd" => o.userns_fd = Some(fd(&name, &value()?)?),
            b"--no-landlock-file-rules" => o.no_landlock_file_rules = true,
            b"--tenant-user" => {
                o.tenant_user = Some(
                    TenantUser::parse(&value()?)
                        .ok_or_else(|| usage("--tenant-user takes UID:GID[:GROUP,GROUP...]"))?,
                );
            }
            b"--netns-factory-fd" => o.netns_factory_fd = Some(fd(&name, &value()?)?),
            b"--netns-broker" => o.netns_broker = Some(fd(&name, &value()?)?),
            b"--log-fd" => o.log_fd = Some(fd(&name, &value()?)?),
            b"--watchdog" => {
                let s = number(&name, &value()?)?;
                if s <= 0 {
                    return Err(usage("--watchdog takes a positive number of seconds"));
                }
                o.watchdog = Some(s as u32);
            }
            b"--watchdog-action" => {
                o.watchdog_action = match value()?.as_slice() {
                    b"log" => WatchdogAction::Log,
                    b"abort" => WatchdogAction::Abort,
                    _ => return Err(usage("--watchdog-action takes log or abort")),
                };
            }
            b"--indirect-branch-barrier" => o.indirect_branch_barrier = true,
            b"--no-guest-record-locks" => o.no_guest_record_locks = true,
            b"--close" => {
                let list = value()?;
                o.features
                    .close(&String::from_utf8_lossy(&list))
                    .map_err(|unknown| usage(format!("--close knows no `{unknown}`")))?;
            }
            b"--network-namespaces-max" => {
                o.features.network_namespaces = u32::try_from(number(&name, &value()?)?)
                    .ok()
                    .filter(|n| *n <= NETWORK_NAMESPACES)
                    .ok_or_else(|| {
                        usage(format!(
                            "--network-namespaces-max takes 0 to {NETWORK_NAMESPACES}"
                        ))
                    })?;
            }
            b"--dump" => {
                o.dump.get_or_insert_with(DumpArgs::default).pid = number(&name, &value()?)?
            }
            b"--dump-control" => {
                o.dump.get_or_insert_with(DumpArgs::default).control = Some(value()?)
            }
            b"--dump-symbols" => {
                o.dump.get_or_insert_with(DumpArgs::default).symbols = Some(value()?)
            }
            b"--exec" => {
                let program: Vec<Vec<u8>> = words.by_ref().map(<[u8]>::to_vec).collect();
                if program.is_empty() {
                    return Err(usage("--exec needs a program"));
                }
                o.exec = Some(program);
                break;
            }
            _ => return Err(usage(format!("unknown option {name}"))),
        }
    }
    if pending_flags.is_some() {
        return Err(usage("--bind-flags must come right before a bind"));
    }
    if let Some(d) = o.dump.take() {
        if d.pid <= 0 {
            return Err(usage("--dump needs a process ID"));
        }
        return Ok(Command::Dump(d));
    }
    if let Some(channel) = o.netns_broker {
        return Ok(Command::Broker {
            channel,
            userns: o.userns_fd,
            network_namespaces: o.features.network_namespaces,
        });
    }
    Ok(Command::Run(Box::new(o)))
}

/// A signed 32-bit decimal.
fn number(name: &str, text: &[u8]) -> Result<i32, Error> {
    let digits = text.strip_prefix(b"-").unwrap_or(text);
    if digits.is_empty() || !digits.iter().all(u8::is_ascii_digit) {
        return Err(usage(format!("{name} takes a number")));
    }
    std::str::from_utf8(text)
        .ok()
        .and_then(|t| t.parse().ok())
        .ok_or_else(|| usage(format!("{name} takes a signed 32-bit number")))
}

/// A descriptor: a number of 0 or more.
fn fd(name: &str, text: &[u8]) -> Result<i32, Error> {
    let n = number(name, text)?;
    if n < 0 {
        return Err(usage(format!("{name} takes a descriptor")));
    }
    Ok(n)
}

/// A bind's place: it starts with `/`.
fn dest(text: &[u8]) -> Result<Vec<u8>, Error> {
    if text.first() != Some(&b'/') {
        return Err(usage("a bind's place must start with /"));
    }
    Ok(text.to_vec())
}

/// One name: not empty, no `/`, not `.` or `..`.
pub fn plain_file_name(name: &[u8]) -> bool {
    !name.is_empty() && !name.contains(&b'/') && name != b"." && name != b".."
}

#[cfg(test)]
#[path = "cli.test.rs"]
mod tests;

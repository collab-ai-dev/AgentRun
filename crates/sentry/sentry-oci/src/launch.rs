//! The sentry's command line, in the order the runtime gives it.

use std::os::fd::{AsRawFd, RawFd};
use std::path::Path;

use crate::host::{View, cmdline_has, cmdline_value};

/// The watchdog's bound, in seconds.
pub const WATCHDOG: &str = "180";

/// What the sentry's command line names.
#[derive(Debug)]
pub struct Launch<'a> {
    pub aspace: RawFd,
    pub control: RawFd,
    /// The sentry's empty root, `<dir>/root`.
    pub confine: &'a Path,
    /// The guest kernel's command line, whose words the template's start decided.
    pub kernel: &'a str,
    pub view: &'a View,
    pub console: Option<RawFd>,
    pub hostname: Option<&'a str>,
    pub domainname: Option<&'a str>,
    pub userns: Option<RawFd>,
}

/// The arguments: `--log-fd 2 --watchdog 180 --aspace-fd <dev> --control-fd <listener> --confine
/// <dir>/root`, the barrier, what the start closes of the sockets and the most network namespaces,
/// as the kernel's command line has them, the binds of the view (the root first, then each mount with its
/// submounts, then each file), the console, the names and the user namespace. Each word is an
/// argument of its own, so a place may hold a colon. No switch of the record locks: each
/// container has a sentry of its own and containers of a pod share a volume, so the guest
/// kernel's locks are what make two of them exclude each other.
pub fn sentry_args(l: &Launch<'_>) -> Vec<String> {
    let mut a: Vec<String> = vec![
        "--log-fd".into(),
        "2".into(),
        "--watchdog".into(),
        WATCHDOG.into(),
        "--aspace-fd".into(),
        l.aspace.to_string(),
        "--control-fd".into(),
        l.control.to_string(),
        "--confine".into(),
        l.confine.to_string_lossy().into_owned(),
    ];
    if cmdline_has(l.kernel, "agentrun_sentry_branch_barrier=on") {
        a.push("--indirect-branch-barrier".into());
    }
    for (key, option) in [
        ("agentrun_sentry_closed", "--close"),
        (
            "agentrun_sentry_network_namespaces",
            "--network-namespaces-max",
        ),
    ] {
        if let Some(value) = cmdline_value(l.kernel, key) {
            a.extend([option.into(), value.into()]);
        }
    }
    for b in &l.view.binds {
        a.extend([
            "--bind-flags".into(),
            b.letters.clone(),
            "--bind-fd".into(),
            b.fd.as_raw_fd().to_string(),
            b.place.clone(),
        ]);
    }
    for f in &l.view.files {
        a.extend([
            "--bind-flags".into(),
            f.letters.clone(),
            "--bind-file-fd".into(),
            f.dir.as_raw_fd().to_string(),
            f.name.clone(),
            f.place.clone(),
        ]);
    }
    if let Some(c) = l.console {
        a.extend(["--console-fd".into(), c.to_string()]);
    }
    if let Some(h) = l.hostname {
        a.extend(["--hostname".into(), h.to_owned()]);
    }
    if let Some(d) = l.domainname {
        a.extend(["--domainname".into(), d.to_owned()]);
    }
    if let Some(u) = l.userns {
        a.extend(["--userns-fd".into(), u.to_string()]);
    }
    a
}

#[cfg(test)]
#[path = "launch.test.rs"]
mod tests;

use std::os::fd::OwnedFd;

use super::*;
use crate::host::{DirBind, FileBind};

fn fd() -> OwnedFd {
    std::fs::File::open("/").unwrap().into()
}

#[test]
fn what_the_start_decided_comes_from_the_kernels_command_line() {
    let view = View::default();
    let mut l = Launch {
        aspace: 5,
        control: 6,
        confine: Path::new("/run/r/c1/root"),
        kernel: "console=ttyS0 agentrun_sentry_branch_barrier=on aspace=on \
                 agentrun_sentry_closed=multicast,urgent_data agentrun_sentry_network_namespaces=0",
        view: &view,
        console: None,
        hostname: None,
        domainname: None,
        userns: None,
    };
    let with = sentry_args(&l);
    assert_eq!(
        with,
        [
            "--log-fd",
            "2",
            "--watchdog",
            "180",
            "--aspace-fd",
            "5",
            "--control-fd",
            "6",
            "--confine",
            "/run/r/c1/root",
            "--indirect-branch-barrier",
            "--close",
            "multicast,urgent_data",
            "--network-namespaces-max",
            "0"
        ]
    );
    for nothing in [
        "",
        "xagentrun_sentry_branch_barrier=on agentrun_sentry_closedx=multicast",
    ] {
        l.kernel = nothing;
        assert_eq!(sentry_args(&l), with[..10], "{nothing}");
    }
    // The record locks of the guest kernel stay on: containers of a pod share a volume, each
    // with a sentry of its own, and only the guest's locks make the two exclude each other.
    assert!(!sentry_args(&l).contains(&"--no-guest-record-locks".to_owned()));
}

#[test]
fn binds_then_files_then_the_rest() {
    let view = View {
        binds: vec![
            DirBind {
                letters: "r".into(),
                fd: fd(),
                place: "/".into(),
            },
            DirBind {
                letters: "rsdx".into(),
                fd: fd(),
                place: "/dev/shm".into(),
            },
        ],
        files: vec![FileBind {
            letters: "-".into(),
            dir: fd(),
            name: "hosts".into(),
            place: "/etc/hosts".into(),
        }],
        cwd: "/".into(),
    };
    let l = Launch {
        aspace: 5,
        control: 6,
        confine: Path::new("/r/root"),
        kernel: "",
        view: &view,
        console: Some(9),
        hostname: Some("web-pod"),
        domainname: Some("example"),
        userns: Some(11),
    };
    let args = sentry_args(&l);
    let tail: Vec<&str> = args[10..].iter().map(String::as_str).collect();
    let r0 = view.binds[0].fd.as_raw_fd().to_string();
    let r1 = view.binds[1].fd.as_raw_fd().to_string();
    let f0 = view.files[0].dir.as_raw_fd().to_string();
    assert_eq!(
        tail,
        [
            "--bind-flags",
            "r",
            "--bind-fd",
            &r0,
            "/",
            "--bind-flags",
            "rsdx",
            "--bind-fd",
            &r1,
            "/dev/shm",
            "--bind-flags",
            "-",
            "--bind-file-fd",
            &f0,
            "hosts",
            "/etc/hosts",
            "--console-fd",
            "9",
            "--hostname",
            "web-pod",
            "--domainname",
            "example",
            "--userns-fd",
            "11",
        ]
    );
}

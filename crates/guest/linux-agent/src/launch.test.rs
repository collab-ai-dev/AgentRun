use std::io::Read as _;
use std::os::fd::OwnedFd;

use super::{Hook, Launch, start};
use crate::confine::Confine;

/// A launch of `argv`, and the read ends of its output and its errors.
fn launch(argv: &[&str]) -> (Launch, std::io::PipeReader, std::io::PipeReader) {
    let (output, child_output) = std::io::pipe().unwrap();
    let (errors, child_errors) = std::io::pipe().unwrap();
    let launch = Launch {
        argv: argv.iter().map(|arg| (*arg).to_owned()).collect(),
        environment: vec![("PATH".to_owned(), "/usr/bin:/bin".to_owned())],
        directory: "/".to_owned(),
        stdio: [
            OwnedFd::from(std::fs::File::open("/dev/null").unwrap()),
            child_output.into(),
            child_errors.into(),
        ],
        kept: Vec::new(),
        hook: Hook {
            door: None,
            must_enter: false,
            pty: false,
            oom_score_adj: None,
            ids: None,
            confine: Confine::Free,
        },
    };
    (launch, output, errors)
}

/// What `launch` wrote until it closed `output`, its child reaped.
fn said(launch: Launch, mut output: std::io::PipeReader) -> String {
    let (mut child, _watch) = start(launch).unwrap();
    let mut text = String::new();
    output.read_to_string(&mut text).unwrap();
    child.wait().unwrap();
    text
}

#[test]
fn a_program_without_a_path_is_looked_for_where_the_child_s_path_says() {
    let looked = |name: &str, path: Option<&str>| {
        let (mut launch, _, _) = launch(&[name]);
        launch.environment = (path.into_iter())
            .map(|path| ("PATH".to_owned(), path.to_owned()))
            .collect();
        launch.programs()
    };
    assert_eq!(looked("/bin/tool", Some("/a")), ["/bin/tool"]);
    assert_eq!(looked("./tool", Some("/a")), ["./tool"]);
    assert_eq!(
        looked("tool", Some("/a:b:/c")),
        ["/a/tool", "b/tool", "/c/tool"]
    );
    // An empty place is the child's directory.
    assert_eq!(looked("tool", Some(":/a")), ["tool", "/a/tool"]);
    let default = ["/usr/local/bin/tool", "/bin/tool", "/usr/bin/tool"];
    assert_eq!(looked("tool", None), default);
    assert_eq!(looked("", Some("/a")), [""]);
}

/// A child that gives up says why, and nothing of it is left: the pipes it had are closed.
#[test]
fn what_cannot_start_says_why_and_leaves_no_child() {
    use std::os::unix::fs::PermissionsExt as _;
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("plain");
    std::fs::write(&plain, "text").unwrap();
    let refused = |argv: &[&str], directory: Option<&str>, path: Option<&str>| {
        let (mut launch, mut output, _errors) = launch(argv);
        if let Some(directory) = directory {
            launch.directory = directory.to_owned();
        }
        if let Some(path) = path {
            launch.environment[0].1 = path.to_owned();
        }
        let error = start(launch).unwrap_err();
        let mut left = Vec::new();
        output.read_to_end(&mut left).unwrap();
        assert!(left.is_empty());
        error
    };
    let missing = refused(&["no-such-program"], None, None);
    assert_eq!(missing.raw_os_error(), Some(libc::ENOENT));
    let nowhere = refused(&["true"], Some("/no/such/directory"), None);
    assert_eq!(nowhere.raw_os_error(), Some(libc::ENOENT));
    let plain = plain.to_str().unwrap();
    let forbidden = refused(&[plain], None, None);
    assert_eq!(forbidden.raw_os_error(), Some(libc::EACCES));
    let null = refused(&["true", "a\0b"], None, None);
    assert_eq!(null.kind(), std::io::ErrorKind::InvalidInput);
    // One that may not run is no reason to look no further.
    let held = dir.path().join("first");
    std::fs::create_dir(&held).unwrap();
    std::fs::write(held.join("true"), "").unwrap();
    std::fs::set_permissions(held.join("true"), std::fs::Permissions::from_mode(0o644)).unwrap();
    let (mut found, _output, _errors) = launch(&["true"]);
    found.environment[0].1 = format!("{}:/usr/bin:/bin", held.display());
    start(found).unwrap().0.wait().unwrap();
}

/// Linux: the kernel tells what a process does with its signals in `/proc`.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_child_has_the_default_of_every_signal_and_blocks_none() {
    use tokio::signal::unix::{SignalKind, signal};
    let _handled = signal(SignalKind::user_defined1()).unwrap();
    let (launch, output, _errors) = launch(&["cat", "/proc/self/status"]);
    let own = || std::fs::read_to_string("/proc/thread-self/status").unwrap();
    let set = |status: &str, name: &str| {
        let line = status.lines().find(|line| line.starts_with(name)).unwrap();
        u64::from_str_radix(line.split_once(':').unwrap().1.trim(), 16).unwrap()
    };
    let before = own();
    let child = said(launch, output);
    let handled = 1 << (libc::SIGUSR1 - 1);
    assert_eq!(set(&before, "SigCgt") & handled, handled);
    assert_eq!(set(&child, "SigCgt"), 0);
    assert_eq!(set(&child, "SigBlk"), 0);
    // What whoever started this process had it ignore stays ignored, but for the broken pipe.
    let ignored = set(&before, "SigIgn") & !(1 << (libc::SIGPIPE - 1));
    assert_eq!(set(&child, "SigIgn"), ignored);
    // This thread takes its signals as before.
    assert_eq!(set(&own(), "SigBlk"), set(&before, "SigBlk"));
}

/// The children of several threads share the memory of a process whose other threads allocate all
/// the while.
#[test]
fn many_children_start_while_the_process_runs_on() {
    let ends = std::sync::atomic::AtomicBool::new(false);
    std::thread::scope(|scope| {
        for _ in 0..2 {
            scope.spawn(|| {
                let mut held: Vec<Vec<u8>> = Vec::new();
                while !ends.load(std::sync::atomic::Ordering::Relaxed) {
                    held.push(vec![held.len() as u8; 1 + held.len() * 97 % 5_000]);
                    if held.len() > 200 {
                        assert!(
                            (held.drain(..).enumerate())
                                .all(|(at, bytes)| bytes.iter().all(|byte| *byte == at as u8))
                        );
                    }
                }
            });
        }
        let starts: Vec<_> = (0..4)
            .map(|thread| {
                scope.spawn(move || {
                    for round in 0..25 {
                        let word = format!("{thread}-{round}");
                        let (launch, output, _errors) = launch(&["echo", &word]);
                        assert_eq!(said(launch, output), format!("{word}\n"));
                        let (launch, _output, _errors) = launch_of_nothing();
                        assert!(start(launch).is_err());
                    }
                })
            })
            .collect();
        let ended: Vec<_> = starts.into_iter().map(|start| start.join()).collect();
        ends.store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(ended.iter().all(Result::is_ok));
    });
}

fn launch_of_nothing() -> (Launch, std::io::PipeReader, std::io::PipeReader) {
    launch(&["no-such-program"])
}

/// Only root gives a child another user's IDs, and only Linux keeps them for each thread.
#[cfg(target_os = "linux")]
fn as_another_user(mut launch: Launch) -> Option<Launch> {
    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: a child of another user needs root");
        return None;
    }
    let group = rustix::process::Gid::from_raw(54_322);
    launch.hook.ids = Some(super::Ids {
        uid: rustix::process::Uid::from_raw(54_321),
        gid: group,
        groups: vec![group, rustix::process::Gid::from_raw(54_323)],
    });
    Some(launch)
}

#[cfg(target_os = "linux")]
#[test]
fn as_another_user_a_child_holds_that_user_s_ids_alone() {
    let (mut launch, output, _errors) = launch(&["cat", "/proc/self/status"]);
    launch.hook.oom_score_adj = Some(b"345".to_vec());
    let Some(launch) = as_another_user(launch) else {
        return;
    };
    let status = said(launch, output);
    let line = |name: &str| {
        let line = status.lines().find(|line| line.starts_with(name)).unwrap();
        line.split_ascii_whitespace().skip(1).collect::<Vec<_>>()
    };
    assert_eq!(line("Uid:"), ["54321"; 4]);
    assert_eq!(line("Gid:"), ["54322"; 4]);
    assert_eq!(line("Groups:"), ["54322", "54323"]);
    assert_eq!(line("CapEff:"), ["0000000000000000"]);
    assert_eq!(line("CapPrm:"), ["0000000000000000"]);
    // This process's own are root's still, in every thread.
    assert!(rustix::process::geteuid().is_root());
    let own = std::fs::read_to_string("/proc/self/oom_score_adj").unwrap();
    assert_ne!(own.trim(), "345");
}

/// The value of `name` in a `/proc/PID/status`.
#[cfg(target_os = "linux")]
fn field<'a>(status: &'a str, name: &str) -> &'a str {
    let line = status.lines().find(|line| line.starts_with(name)).unwrap();
    line.split_ascii_whitespace().nth(1).unwrap()
}

#[cfg(target_os = "linux")]
fn hardened() -> Confine {
    Confine::Hardened {
        filter: crate::confine::filter(),
        privileged: rustix::process::geteuid().is_root(),
    }
}

/// Linux: the capabilities, the flag and the filter are its kernel's.
#[cfg(target_os = "linux")]
#[test]
fn a_hardened_child_holds_no_capability_and_gains_none() {
    let (mut launch, output, _errors) = launch(&["cat", "/proc/self/status"]);
    launch.hook.confine = hardened();
    let status = said(launch, output);
    for set in ["CapInh:", "CapPrm:", "CapEff:", "CapAmb:"] {
        assert_eq!(field(&status, set), "0000000000000000", "{set}");
    }
    if rustix::process::geteuid().is_root() {
        // Root's own programs give it nothing back either.
        assert_eq!(field(&status, "Uid:"), "0");
        assert_eq!(field(&status, "CapBnd:"), "0000000000000000");
    }
    assert_eq!(field(&status, "NoNewPrivs:"), "1");
    assert_eq!(field(&status, "Seccomp:"), "2");
    // Nothing of it is this process's.
    let own = std::fs::read_to_string("/proc/self/status").unwrap();
    assert_eq!(field(&own, "Seccomp:"), "0");
    assert_eq!(field(&own, "NoNewPrivs:"), "0");
}

#[cfg(target_os = "linux")]
#[test]
fn as_another_user_a_hardened_child_holds_no_capability() {
    let (mut launch, output, _errors) = launch(&["cat", "/proc/self/status"]);
    launch.hook.confine = hardened();
    let Some(launch) = as_another_user(launch) else {
        return;
    };
    let status = said(launch, output);
    assert_eq!(field(&status, "Uid:"), "54321");
    for set in ["CapInh:", "CapPrm:", "CapEff:", "CapBnd:", "CapAmb:"] {
        assert_eq!(field(&status, set), "0000000000000000", "{set}");
    }
    assert_eq!(field(&status, "Seccomp:"), "2");
}

/// Linux: a sandbox's program reads its options from a descriptor of the agent's.
#[cfg(target_os = "linux")]
#[test]
fn a_child_gets_the_descriptors_that_are_kept_for_it_and_no_other() {
    use std::io::Write as _;
    use std::os::fd::AsRawFd as _;
    let (kept, mut into) = std::io::pipe().unwrap();
    let (other, _open) = std::io::pipe().unwrap();
    into.write_all(b"an option").unwrap();
    drop(into);
    let (kept, other) = (OwnedFd::from(kept), OwnedFd::from(other));
    let script = format!(
        "cat /proc/self/fd/{}; test -e /proc/self/fd/{} || echo ' alone'",
        kept.as_raw_fd(),
        other.as_raw_fd()
    );
    let (mut launch, output, _errors) = launch(&["sh", "-c", &script]);
    launch.kept = vec![kept];
    assert_eq!(said(launch, output), "an option alone\n");
}

/// What a start costs the thread that makes it: with the memory shared, and as a fork makes it,
/// in a process that wrote about what an idle agent holds, and in one that wrote 64 MiB.
#[cfg(target_os = "linux")]
#[test]
#[ignore = "a measurement: run it alone as root, with --release --ignored --nocapture"]
#[allow(unsafe_code)]
fn as_another_user_what_a_start_costs() {
    use std::os::unix::process::CommandExt as _;
    use std::time::{Duration, Instant};
    const TIMES: usize = 400;
    let median = |mut step: Box<dyn FnMut()>| {
        let mut took: Vec<Duration> = (0..TIMES)
            .map(|_| {
                let begun = Instant::now();
                step();
                begun.elapsed()
            })
            .collect();
        took.sort();
        (took[TIMES / 2], took[TIMES * 99 / 100])
    };
    let started = |user: bool| -> Box<dyn FnMut()> {
        Box::new(move || {
            let (launch, _output, _errors) = launch(&["/bin/true"]);
            let launch = match user {
                true => as_another_user(launch).unwrap(),
                false => launch,
            };
            start(launch).unwrap().0.wait().unwrap();
        })
    };
    let forked = |user: bool| -> Box<dyn FnMut()> {
        Box::new(move || {
            let mut command = std::process::Command::new("/bin/true");
            command.stdin(std::process::Stdio::null());
            command.stdout(std::process::Stdio::piped());
            command.stderr(std::process::Stdio::piped());
            command.process_group(0);
            if user {
                let id = rustix::process::Uid::from_raw(54_321);
                // SAFETY: one system call, on data of its own.
                unsafe {
                    command.pre_exec(move || {
                        rustix::thread::set_thread_res_uid(id, id, id).map_err(Into::into)
                    });
                }
            }
            command.spawn().unwrap().wait().unwrap();
        })
    };
    if as_another_user(launch(&["/bin/true"]).0).is_none() {
        return;
    }
    for mib in [4usize, 64] {
        let held = std::hint::black_box(vec![1u8; mib << 20]);
        for (name, step) in [
            ("root, memory shared", started(false)),
            ("root, by the standard library", forked(false)),
            ("a user, memory shared", started(true)),
            ("a user, by a fork", forked(true)),
        ] {
            let (half, most) = median(step);
            println!("{mib} MiB, {name}: {half:?} at the median, {most:?} at p99");
        }
        drop(held);
    }
}

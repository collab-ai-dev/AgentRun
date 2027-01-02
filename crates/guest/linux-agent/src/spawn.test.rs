use std::time::Duration;

use agentrun_guest_wire::AgentErrorCode;
use agentrun_guest_wire::operations::{RunAs, RunAsUser};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::*;

fn launcher(dir: &std::path::Path) -> Launcher {
    let passwd = dir.join("passwd");
    std::fs::write(
        &passwd,
        "root:x:0:0:root:/root:/bin/sh\nuser:x:1000:1000::/home/user:/bin/sh\n",
    )
    .unwrap();
    let group = dir.join("group");
    std::fs::write(&group, "root:x:0:\n").unwrap();
    Launcher {
        users: Arc::new(crate::users::UserFiles::at(passwd, group)),
        privileged: false,
        oom: Arc::default(),
        trees: None,
        bubblewrap: dir.join("bwrap"),
        workspaces: None,
    }
}

fn spec(argv: &[&str], kind: LaunchKind) -> LaunchSpec {
    LaunchSpec {
        kind,
        argv: argv.iter().map(|arg| (*arg).to_string()).collect(),
        env: vec![("GREETING".to_string(), "hi".to_string())],
        cwd: Some("/".to_string()),
        run_as: None,
        confinement: None,
        oom_score_adj: None,
        whole_tree: WholeTree::Unasked,
    }
}

async fn start(launcher: &Launcher, spec: LaunchSpec) -> Result<SpawnedProcess, SpawnError> {
    let births = Births::start().unwrap();
    let on_birth = launcher.clone();
    match births
        .run(move || start_blocking(&on_birth, spec))
        .await
        .unwrap()
    {
        Ok(started) => drive(started),
        Err(error) => Err(error),
    }
}

async fn read_all(output: &mut ProcessOutput) -> Vec<u8> {
    let mut out = Vec::new();
    tokio::time::timeout(Duration::from_secs(10), output.read_to_end(&mut out))
        .await
        .unwrap()
        .unwrap();
    out
}

#[tokio::test]
async fn a_process_with_pipes_runs_its_command_with_its_environment() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let mut process = start(
        &launcher,
        spec(
            &[
                "/bin/sh",
                "-c",
                "read line; echo \"$GREETING $line $HOME\"; echo err >&2; exit 3",
            ],
            LaunchKind::Pipes,
        ),
    )
    .await
    .unwrap();
    let mut input = process.input.take().unwrap();
    input.write_all(b"there\n").await.unwrap();
    input.shutdown().await.unwrap();
    drop(input);
    let mut outputs = std::mem::take(&mut process.outputs);
    assert_eq!(outputs[0].0, OutputStream::Stdout);
    assert_eq!(read_all(&mut outputs[0].1).await, b"hi there /root\n");
    assert_eq!(read_all(&mut outputs[1].1).await, b"err\n");
    let exit = tokio::time::timeout(Duration::from_secs(10), process.control.exited())
        .await
        .unwrap();
    assert_eq!(exit.code, 3);
    process.control.reap();
}

#[tokio::test]
async fn a_kill_reaches_the_process_group() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let process = start(&launcher, spec(&["/bin/sleep", "30"], LaunchKind::Pipes))
        .await
        .unwrap();
    process.control.signal(Signal::Kill).unwrap();
    let exit = tokio::time::timeout(Duration::from_secs(10), process.control.exited())
        .await
        .unwrap();
    assert_eq!(exit.code, 137);
    process.control.reap();
    // A group that is gone answers an error.
    assert!(process.control.signal(Signal::Terminate).is_err());
    assert!(process.control.resize(1, 1).is_err());
}

#[tokio::test]
async fn a_pty_session_is_its_terminal_and_resizes() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let mut process = start(
        &launcher,
        spec(
            &["/bin/sh", "-c", "stty size; test -t 0 && echo terminal"],
            LaunchKind::Pty {
                rows: 33,
                columns: 99,
            },
        ),
    )
    .await
    .unwrap();
    assert_eq!(process.outputs.len(), 1);
    assert_eq!(process.outputs[0].0, OutputStream::Pty);
    let mut output = process.outputs.pop().unwrap().1;
    let text = String::from_utf8(read_all(&mut output).await).unwrap();
    assert!(text.contains("33 99"), "{text:?}");
    assert!(text.contains("terminal"), "{text:?}");
    let exit = tokio::time::timeout(Duration::from_secs(10), process.control.exited())
        .await
        .unwrap();
    assert_eq!(exit.code, 0);
    process.control.resize(40, 120).unwrap();
    process.control.reap();
}

#[tokio::test]
async fn a_missing_program_is_refused_before_any_child_exists() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let error = start(&launcher, spec(&["/no/such/program"], LaunchKind::Pipes))
        .await
        .unwrap_err();
    assert_eq!(error.error.code, AgentErrorCode::InvalidRequest);
    assert!(
        error.error.message.contains("No such file or directory"),
        "{}",
        error.error.message
    );
    assert!(!error.indeterminate);
}

#[tokio::test]
async fn confinement_and_a_user_the_agent_cannot_become_are_refused() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let mut confined = spec(&["/bin/true"], LaunchKind::Pipes);
    confined.confinement = Some(Confinement::Kernel(Default::default()));
    let error = start(&launcher, confined).await.unwrap_err();
    assert_eq!(error.error.code, AgentErrorCode::Unsupported);
    // A sandbox of root's would hold the guest's root.
    let error = start(&launcher, in_sandbox(&["/bin/true"], None, 1_000))
        .await
        .unwrap_err();
    let expected = match cfg!(target_os = "linux") {
        true => AgentErrorCode::InvalidRequest,
        false => AgentErrorCode::Unsupported,
    };
    assert_eq!(error.error.code, expected);
    let mut user = spec(&["/bin/true"], LaunchKind::Pipes);
    user.run_as = Some(RunAs::User(RunAsUser {
        name: "user".to_string(),
    }));
    let error = start(&launcher, user).await.unwrap_err();
    assert_eq!(error.error.code, AgentErrorCode::Unsupported);
    let mut unknown = spec(&["/bin/true"], LaunchKind::Pipes);
    unknown.run_as = Some(RunAs::User(RunAsUser {
        name: "nobody-here".to_string(),
    }));
    let error = start(&launcher, unknown).await.unwrap_err();
    assert_eq!(error.error.code, AgentErrorCode::InvalidRequest);
}

/// A sandbox of `user` with a network of its own.
fn in_sandbox(argv: &[&str], user: Option<&str>, timeout_ms: u32) -> LaunchSpec {
    let mut spec = spec(argv, LaunchKind::Pipes);
    spec.run_as = user.map(|name| {
        RunAs::User(RunAsUser {
            name: name.to_string(),
        })
    });
    spec.confinement = Some(Confinement::Sandbox(SandboxConfinement {
        network: agentrun_guest_wire::operations::SandboxNetwork::Private,
        timeout_ms,
        workspace_id: None,
    }));
    spec
}

/// Linux: only its kernel confines a process.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_hardened_command_runs_and_ends_as_any_other() {
    let dir = tempfile::tempdir().unwrap();
    let mut launcher = launcher(dir.path());
    launcher.privileged = rustix::process::geteuid().is_root();
    let mut hardened = spec(
        &["/bin/sh", "-c", "grep Seccomp: /proc/self/status; exit 4"],
        LaunchKind::Pipes,
    );
    hardened.confinement = Some(Confinement::Hardened(Default::default()));
    let mut process = start(&launcher, hardened).await.unwrap();
    assert_eq!(read_all(&mut process.outputs[0].1).await, b"Seccomp:\t2\n");
    assert_eq!(process.control.exited().await, ExitInfo::ended(4));
}

/// A stand-in for bubblewrap that runs the command as it is, and says how it ended where `says` is
/// true. A root's test alone starts a process of another user.
#[cfg(target_os = "linux")]
fn with_stand_in(dir: &std::path::Path, says: bool) -> Option<Launcher> {
    use std::os::unix::fs::PermissionsExt as _;
    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: a sandbox of another user needs root");
        return None;
    }
    let script = format!(
        "#!/bin/bash\nmapfile -d '' -u \"$2\" options\nshift 3\n\
         for at in \"${{!options[@]}}\"; do\n\
         case \"${{options[$at]}}\" in --json-status-fd) status=${{options[$((at + 1))]}} ;; esac\n\
         done\nif ! {says}; then echo cannot make it >&2; exit 1; fi\n\
         \"$@\"\ncode=$?\necho \"{{ \\\"exit-code\\\": $code }}\" >&\"$status\"\nexit \"$code\"\n"
    );
    let all = std::fs::Permissions::from_mode(0o755);
    std::fs::set_permissions(dir, all.clone()).unwrap();
    std::fs::write(dir.join("bwrap"), script).unwrap();
    std::fs::set_permissions(dir.join("bwrap"), all).unwrap();
    Some(Launcher {
        privileged: true,
        ..launcher(dir)
    })
}

/// Linux: the end of a sandbox's leader is not the command's where the command never ran.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_sandbox_ends_as_its_command_and_says_where_that_never_ran() {
    let dir = tempfile::tempdir().unwrap();
    let Some(launcher) = with_stand_in(dir.path(), true) else {
        return;
    };
    let command = ["/bin/sh", "-c", "id -u; echo \"$GREETING\"; exit 7"];
    let mut process = start(&launcher, in_sandbox(&command, Some("user"), 10_000))
        .await
        .unwrap();
    assert_eq!(read_all(&mut process.outputs[0].1).await, b"1000\nhi\n");
    assert_eq!(process.control.exited().await, ExitInfo::ended(7));

    let launcher = with_stand_in(dir.path(), false).unwrap();
    let mut process = start(&launcher, in_sandbox(&command, Some("user"), 10_000))
        .await
        .unwrap();
    assert_eq!(
        read_all(&mut process.outputs[1].1).await,
        b"cannot make it\n"
    );
    let ended = process.control.exited().await;
    assert_eq!(ended.code, -1);
    assert!(
        ended
            .setup_error
            .unwrap()
            .contains("bubblewrap ended with 1")
    );

    // Tools without it refuse the start, before a child exists.
    std::fs::remove_file(dir.path().join("bwrap")).unwrap();
    let error = start(&launcher, in_sandbox(&command, Some("user"), 10_000))
        .await
        .unwrap_err();
    assert_eq!(error.error.code, AgentErrorCode::Unsupported);
    assert!(!error.indeterminate);
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn a_sandbox_is_killed_at_its_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let Some(launcher) = with_stand_in(dir.path(), true) else {
        return;
    };
    let begun = Instant::now();
    let process = start(
        &launcher,
        in_sandbox(&["/bin/sleep", "60"], Some("user"), 300),
    )
    .await
    .unwrap();
    assert_eq!(process.control.exited().await, ExitInfo::ended(137));
    let took = begun.elapsed();
    assert!(took >= Duration::from_millis(300), "{took:?}");
    assert!(took < Duration::from_secs(30), "{took:?}");
    // The stand-in leaves its command, which a real one takes with it.
    process.control.reap();
    assert!(process.control.end_left());
}

#[tokio::test]
async fn an_oom_score_adjustment_is_written_as_the_child_starts() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let mut adjusted = spec(
        &[
            "/bin/sh",
            "-c",
            "cat /proc/self/oom_score_adj 2>/dev/null || echo none",
        ],
        LaunchKind::Pipes,
    );
    adjusted.oom_score_adj = Some(500);
    let result = start(&launcher, adjusted).await;
    if cfg!(target_os = "linux") {
        let mut process = result.unwrap();
        let mut output = process.outputs.remove(0).1;
        assert_eq!(read_all(&mut output).await, b"500\n");
    } else {
        // No /proc: the hook's open fails and the start is refused.
        assert!(result.is_err());
    }
}

#[test]
fn an_exit_code_is_the_status_or_128_plus_the_signal() {
    assert_eq!(exit_code(Some(0), None), 0);
    assert_eq!(exit_code(Some(255), None), 255);
    assert_eq!(exit_code(None, Some(9)), 137);
    assert_eq!(exit_code(None, Some(15)), 143);
    assert_eq!(exit_code(None, None), -1);
}

#[tokio::test]
async fn births_run_beside_each_other_and_one_too_many_is_refused() {
    let births = Births::start().unwrap();
    let (open, gate) = std::sync::mpsc::channel::<()>();
    let gate = Arc::new(Mutex::new(gate));
    let (begun, begins) = std::sync::mpsc::channel();
    // Each thread is in a birth of its own at the same time.
    let held: Vec<_> = (0..BIRTH_THREADS)
        .map(|_| {
            let (gate, begun) = (Arc::clone(&gate), begun.clone());
            births.run(move || {
                begun.send(()).unwrap();
                let _ = gate.lock().recv();
            })
        })
        .collect();
    for _ in 0..BIRTH_THREADS {
        begins.recv_timeout(Duration::from_secs(10)).unwrap();
    }
    let queued: Vec<_> = (0..BIRTHS_QUEUED).map(|n| births.run(move || n)).collect();
    let refused = births.run(|| ()).await.unwrap_err();
    assert_eq!(refused, NoBirth::Busy);
    let error = SpawnError::from(refused);
    assert_eq!(error.error.code, AgentErrorCode::ResourceExhausted);
    assert!(!error.indeterminate, "nothing was begun");
    drop(open);
    for birth in held {
        birth.await.unwrap();
    }
    for (n, birth) in queued.into_iter().enumerate() {
        assert_eq!(birth.await, Ok(n));
    }
}

#[tokio::test]
async fn a_birth_that_panics_leaves_every_thread() {
    let births = Births::start().unwrap();
    for _ in 0..=BIRTH_THREADS {
        let answer: Result<(), NoBirth> = births.run(|| panic!("a birth breaks off")).await;
        assert_eq!(answer, Err(NoBirth::Broken));
        assert!(SpawnError::from(NoBirth::Broken).indeterminate);
    }
    let all = Arc::new(std::sync::Barrier::new(BIRTH_THREADS));
    let meets: Vec<_> = (0..BIRTH_THREADS)
        .map(|_| {
            let all = Arc::clone(&all);
            births.run(move || {
                all.wait();
            })
        })
        .collect();
    for meet in meets {
        let met = tokio::time::timeout(Duration::from_secs(10), meet).await;
        assert_eq!(met.unwrap(), Ok(()));
    }
}

#[tokio::test]
async fn a_program_named_without_its_path_sees_the_name_it_was_given() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let mut named = spec(&["sh", "-c", "echo $0"], LaunchKind::Pipes);
    named
        .env
        .push(("PATH".to_owned(), "/usr/bin:/bin".to_owned()));
    let mut process = start(&launcher, named).await.unwrap();
    let mut outputs = std::mem::take(&mut process.outputs);
    assert_eq!(read_all(&mut outputs[0].1).await, b"sh\n");
    process.control.exited().await;
    process.control.reap();
}

/// Linux: a pidfd ends each process, and `/proc` lists them.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn the_kill_of_a_pty_ends_the_jobs_its_shell_left_in_the_background() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    // With job control each job has a process group of its own.
    let script = "set -m; sleep 300 & echo job=$!; wait";
    let kind = LaunchKind::Pty {
        rows: 24,
        columns: 80,
    };
    let mut process = start(&launcher, spec(&["/bin/sh", "-c", script], kind))
        .await
        .unwrap();
    let job = job_of(&mut process.outputs[0].1).await;
    let runs = || {
        std::fs::read_to_string(format!("/proc/{job}/stat"))
            .is_ok_and(|stat| !stat.rsplit_once(')').unwrap().1.starts_with(" Z"))
    };
    assert!(runs());
    assert_ne!(
        std::fs::read_to_string(format!("/proc/{job}/stat"))
            .unwrap()
            .split_ascii_whitespace()
            .nth(4)
            .unwrap(),
        process.pid.to_string(),
        "the job is in the group of its shell: nothing is proven"
    );
    process.control.signal(Signal::Kill).unwrap();
    let exit = tokio::time::timeout(Duration::from_secs(10), process.control.exited())
        .await
        .unwrap();
    assert_eq!(exit.code, 137);
    process.control.reap();
    tokio::time::timeout(Duration::from_secs(10), async {
        while runs() {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test]
async fn an_end_by_sigkill_asks_the_kernel_s_log_whether_it_was_for_memory() {
    let dir = tempfile::tempdir().unwrap();
    let (kernel, log) = std::os::unix::net::UnixDatagram::pair().unwrap();
    log.set_nonblocking(true).unwrap();
    let mut launcher = launcher(dir.path());
    launcher.oom = Arc::new(OomRecord::reading(std::os::fd::OwnedFd::from(log).into()));
    let process = start(&launcher, spec(&["/bin/sleep", "300"], LaunchKind::Pipes))
        .await
        .unwrap();
    process.control.signal(Signal::Kill).unwrap();
    let exit = tokio::time::timeout(Duration::from_secs(10), process.control.exited())
        .await
        .unwrap();
    assert_eq!(exit.code, 137);
    // Its caller's kill: the log says nothing.
    assert!(!process.control.oom_killed(&exit));
    let line = format!(
        "3,1,1,-;Out of memory: Killed process {} (sleep)",
        process.pid
    );
    kernel.send(line.as_bytes()).unwrap();
    let own = ExitInfo {
        code: 1,
        setup_error: None,
    };
    assert!(!process.control.oom_killed(&own));
    assert!(process.control.oom_killed(&exit));
    process.control.reap();
}

/// The PID that a script printed as `job=PID`.
#[cfg(target_os = "linux")]
async fn job_of(output: &mut ProcessOutput) -> i32 {
    let mut text = String::new();
    let mut piece = [0u8; 256];
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let read = output.read(&mut piece).await.unwrap();
            text.push_str(&String::from_utf8_lossy(&piece[..read]));
            if let Some((_, after)) = text.split_once("job=")
                && let Some((job, _)) = after.split_once(['\r', '\n'])
            {
                return job.parse().unwrap();
            }
        }
    })
    .await
    .unwrap()
}

/// Only Linux tells a group's members, in `/proc`.
#[cfg(target_os = "linux")]
#[tokio::test]
async fn what_a_leader_left_is_ended_after_the_leader_was_reaped() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let quiet = "sleep 300 < /dev/null > /dev/null 2>&1 & echo job=$!";
    // With job control the terminal's job has a group of its own.
    let with_jobs = format!("set -m; {quiet}");
    let terminal = LaunchKind::Pty {
        rows: 24,
        columns: 80,
    };
    for (script, kind) in [(quiet, LaunchKind::Pipes), (&with_jobs, terminal)] {
        let mut process = start(&launcher, spec(&["/bin/sh", "-c", script], kind))
            .await
            .unwrap();
        let job = job_of(&mut process.outputs[0].1).await;
        let runs = || {
            std::fs::read_to_string(format!("/proc/{job}/stat"))
                .is_ok_and(|stat| !stat.rsplit_once(')').unwrap().1.starts_with(" Z"))
        };
        let ended = tokio::time::timeout(Duration::from_secs(10), process.control.exited())
            .await
            .unwrap();
        assert_eq!(ended.code, 0);
        process.control.reap();
        assert!(runs(), "{script}: the job outlives its leader");
        assert!(process.control.signal(Signal::Kill).is_err());
        assert!(runs(), "{script}: a signal names the leader, which is gone");
        assert!(process.control.end_left(), "{script}");
        tokio::time::timeout(Duration::from_secs(10), async {
            while runs() {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        assert!(!process.control.end_left(), "{script}: nothing is left");
    }
}

#[tokio::test]
async fn a_leader_that_left_nothing_has_nothing_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let process = start(&launcher, spec(&["/bin/sh", "-c", ":"], LaunchKind::Pipes))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(10), process.control.exited())
        .await
        .unwrap();
    process.control.reap();
    assert!(!process.control.end_left());
}

/// Only Linux makes a terminal that the kernel knows by its owner.
#[cfg(target_os = "linux")]
#[test]
fn a_terminal_belongs_to_the_user_of_its_session() {
    let own = rustix::process::getuid();
    let (master, slave) = open_pty(24, 80, None).unwrap();
    assert_eq!(rustix::termios::tcgetwinsize(&master).unwrap().ws_col, 80);
    assert_eq!(rustix::fs::fstat(&slave).unwrap().st_uid, own.as_raw());
    if own.is_root() {
        let user = rustix::process::Uid::from_raw(1000);
        let (_master, slave) = open_pty(24, 80, Some(user)).unwrap();
        assert_eq!(rustix::fs::fstat(&slave).unwrap().st_uid, 1000);
    }
    for fd in [&master, &slave] {
        let flags = rustix::io::fcntl_getfd(fd).unwrap();
        assert!(flags.contains(rustix::io::FdFlags::CLOEXEC));
    }
}

#[tokio::test]
async fn a_child_that_nobody_comes_to_drive_is_ended_and_reaped() {
    let dir = tempfile::tempdir().unwrap();
    let launcher = launcher(dir.path());
    let started = start_blocking(&launcher, spec(&["/bin/sleep", "300"], LaunchKind::Pipes));
    let started = started.unwrap();
    let pid = rustix::process::Pid::from_raw(started.pid as i32).unwrap();
    assert!(rustix::process::test_kill_process(pid).is_ok());
    drop(started);
    let gone = async {
        // A zombie still takes a signal: the end of this says that it was reaped.
        while rustix::process::test_kill_process(pid).is_ok() {
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    };
    tokio::time::timeout(Duration::from_secs(30), gone)
        .await
        .unwrap();
}

/// The kernel says that a Unix socket has room only once most of what was sent is read, and takes
/// a small write before that: as with a vsock connection whose peer left, a write that waits for
/// the word alone would wait although it is answered at once.
#[cfg(target_os = "linux")]
#[tokio::test(start_paused = true)]
async fn a_write_of_a_socket_that_waits_is_tried_without_being_told_of_room() {
    use tokio::io::AsyncWriteExt;

    let (ours, theirs) = std::os::unix::net::UnixStream::pair().unwrap();
    let mut stream = FdStream::new(OwnedFd::from(ours), true).unwrap();
    let full = [1u8; 4096];
    let mut sent = 0;
    while let Ok(result) =
        tokio::time::timeout(std::time::Duration::from_millis(1), stream.write(&full)).await
    {
        sent += result.unwrap();
    }
    let mut some = vec![0u8; 16 * 1024];
    let read = rustix::io::read(&theirs, &mut some).unwrap();
    assert!(read > 0 && read < sent / 2, "{read} of {sent}");
    let waited = tokio::time::Instant::now();
    assert!(stream.write(&full).await.unwrap() > 0);
    let waited = waited.elapsed();
    assert!(
        waited >= std::time::Duration::from_millis(400),
        "{waited:?}"
    );
    assert!(waited <= std::time::Duration::from_secs(8), "{waited:?}");
    drop(theirs);
    let ended = async {
        loop {
            if let Err(error) = stream.write(&full).await {
                return error.kind();
            }
        }
    };
    assert_eq!(ended.await, std::io::ErrorKind::BrokenPipe);
}

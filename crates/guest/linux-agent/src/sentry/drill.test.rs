//! A real sentry over the guest's kernel, started exactly as the agent starts it, for the drills
//! a guest runs: as root, with the switcher kernel, the test binary run with `--ignored`. The
//! sentry under test is the binary `AGENTRUN_SENTRY_DRILL_BINARY` names.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::CStr;
use std::io::{Read as _, Write as _};
use std::os::fd::{AsFd as _, OwnedFd};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agentrun_agent_core::sentries::OwnSentry as _;
use agentrun_sentry_control::{Reply, Spawn};
use parking_lot::Mutex;
use rustix::mount::{MountFlags, MountPropagationFlags, UnmountFlags};

use super::args::TenantUser;
use super::link::{Leader, MemoryEnd};
use super::system::KernelHost;
use super::view::BindFlags;
use super::{AgentSentry, Booted, Running, SentryHost, SentrySettings, StartPlan, Unbound};
use crate::tenant::TENANT_TREE;

/// The variable that names the sentry's binary under test.
pub(super) const BINARY: &str = "AGENTRUN_SENTRY_DRILL_BINARY";

/// The sentry's binary under test.
pub(super) fn binary() -> PathBuf {
    std::env::var_os(BINARY)
        .map(PathBuf::from)
        .unwrap_or_else(|| panic!("{BINARY} names no sentry binary"))
}

/// The guest's path of the tenant path `path`.
pub(super) fn tenant(path: &str) -> String {
    format!("{TENANT_TREE}{path}")
}

/// The lines of the agent's mount table whose mount point starts with `place`.
pub(super) fn mounts_below(place: &str) -> usize {
    std::fs::read_to_string("/proc/self/mountinfo")
        .unwrap()
        .lines()
        .filter(|line| {
            line.split(' ')
                .nth(4)
                .is_some_and(|point| point.starts_with(place))
        })
        .count()
}

/// Mounts a tmpfs at `place`, made where it is missing.
pub(super) fn mount_tmpfs(place: &str) {
    std::fs::create_dir_all(place).unwrap();
    rustix::mount::mount("tmpfs", place, "tmpfs", MountFlags::empty(), None::<&CStr>)
        .unwrap_or_else(|error| panic!("cannot mount a tmpfs at {place}: {error}"));
}

/// Unmounts `place` strictly.
pub(super) fn unmount(place: &str) {
    rustix::mount::unmount(place, UnmountFlags::empty())
        .unwrap_or_else(|error| panic!("cannot unmount {place}: {error}"));
}

/// Makes the tenant tree: `/` bound there, not recursively, and private, so the agent's own
/// mounts under `/run` stay outside it as in a tenant's guest. A later drill reuses the bind.
fn tree() {
    std::fs::create_dir_all(TENANT_TREE).unwrap();
    let own = rustix::fs::stat(TENANT_TREE).unwrap();
    let parent = rustix::fs::stat(Path::new(TENANT_TREE).parent().unwrap()).unwrap();
    // A bind of the root over a root on the same device keeps its number: the table says too.
    let listed = std::fs::read_to_string("/proc/self/mountinfo")
        .unwrap()
        .lines()
        .any(|line| line.split(' ').nth(4) == Some(TENANT_TREE));
    let mounted = own.st_dev != parent.st_dev || listed;
    if !mounted {
        rustix::mount::mount_bind("/", TENANT_TREE).unwrap();
        rustix::mount::mount_change(TENANT_TREE, MountPropagationFlags::PRIVATE).unwrap();
    }
}

/// The real system under the sentry, which also keeps a copy of each start's control stream,
/// so a drill can write raw bytes on the agent's end of the connection.
struct DrillHost {
    real: KernelHost,
    controls: Arc<Mutex<Vec<UnixStream>>>,
}

impl SentryHost for DrillHost {
    fn start(&self, plan: &StartPlan) -> Result<Booted, String> {
        let booted = self.real.start(plan)?;
        match booted.control.try_clone() {
            Ok(kept) => {
                self.controls.lock().push(kept);
                Ok(booted)
            }
            Err(error) => {
                self.real.stop(booted.pid);
                self.real.clear(&booted.dir);
                Err(format!("cannot keep the control stream: {error}"))
            }
        }
    }

    fn ended(&self, pid: i32, most: Duration) -> Option<i32> {
        self.real.ended(pid, most)
    }

    fn stop(&self, pid: i32) {
        self.real.stop(pid);
    }

    fn clear(&self, dir: &Path) {
        self.real.clear(dir);
    }

    fn mountinfo(&self) -> Result<String, String> {
        self.real.mountinfo()
    }

    fn bind(&self, dir: &Path, name: &str, path: &str, flags: BindFlags) -> Result<(), String> {
        self.real.bind(dir, name, path, flags)
    }

    fn unbind(&self, dir: &Path, name: &str, strict: bool) -> Result<(), Unbound> {
        self.real.unbind(dir, name, strict)
    }
}

/// The agent's sentry over the real system.
pub(super) struct Drill {
    pub(super) sentry: AgentSentry,
    controls: Arc<Mutex<Vec<UnixStream>>>,
}

/// The agent's sentry of `binary`, over the tenant tree; with no tenant root, the first start
/// names its one user.
pub(super) fn drill(binary: PathBuf, tenant_root: bool) -> Drill {
    tree();
    let controls = Arc::new(Mutex::new(Vec::new()));
    let host = DrillHost {
        real: KernelHost {
            binary,
            tree: TENANT_TREE.into(),
        },
        controls: Arc::clone(&controls),
    };
    let settings = SentrySettings {
        barrier: false,
        closed: Default::default(),
        network_namespaces: None,
        userns: false,
        file_rules: true,
        tenant_root,
    };
    let sentry = AgentSentry::new(
        Box::new(host),
        settings,
        TENANT_TREE.into(),
        Arc::new(|_: &MemoryEnd| {}),
    );
    Drill { sentry, controls }
}

impl Drill {
    /// Starts the sentry as the agent does, off the runtime: the start blocks.
    pub(super) async fn start(&self, user: Option<TenantUser>) -> Arc<Running> {
        let sentry = self.sentry.clone();
        let started = tokio::task::spawn_blocking(move || sentry.ensure(user.as_ref()))
            .await
            .unwrap();
        match started {
            Ok(running) => {
                println!(
                    "drill: sentry {} started in {}",
                    running.pid,
                    running.dir.display()
                );
                running
            }
            Err(error) => panic!(
                "the sentry did not start: {}\nits log:\n{}",
                error.message,
                self.log()
            ),
        }
    }

    /// The sentry's log, as its ring holds it.
    pub(super) fn log(&self) -> String {
        self.sentry
            .log()
            .map(|log| String::from_utf8_lossy(&log.bytes).into_owned())
            .unwrap_or_default()
    }

    /// Writes `bytes` on the agent's end of the last start's connection.
    pub(super) fn write_raw(&self, bytes: &[u8]) {
        let controls = self.controls.lock();
        let mut control = controls.last().expect("no start kept its control stream");
        control.write_all(bytes).unwrap();
    }
}

/// Spawns in the sentry: the leader once the sentry answered `Spawned`.
pub(super) async fn spawn_inside(
    running: &Running,
    spawn: Spawn,
    fds: &[OwnedFd],
) -> Result<Arc<Leader>, String> {
    let (leader, reply) = {
        let borrowed: Vec<_> = fds.iter().map(|fd| fd.as_fd()).collect();
        running.link.spawn(spawn, &borrowed)?
    };
    match reply.await {
        Ok(Ok(Reply::Spawned { .. })) => Ok(leader),
        Ok(Ok(Reply::Failed { errno })) => Err(format!("the spawn failed: errno {errno}")),
        Ok(Ok(other)) => Err(format!(
            "the spawn was answered by a reply of kind {}",
            other.kind()
        )),
        Ok(Err(why)) => Err(why),
        Err(_) => Err("the spawn's reply was dropped".to_string()),
    }
}

/// A spawn of `argv` as `uid:gid` in a session of its own, from `/`.
pub(super) fn spawn_of(argv: &[&str], uid: u32, gid: u32, targets: Vec<i32>) -> Spawn {
    Spawn {
        argv: argv.iter().map(|arg| arg.as_bytes().to_vec()).collect(),
        cwd: "/".to_string(),
        uid,
        gid,
        targets,
        new_session: true,
        ..Spawn::default()
    }
}

/// Runs `argv` as root in the sentry: its standard output and its exit code.
pub(super) async fn run_inside(running: &Running, argv: &[&str]) -> (String, i64) {
    run_inside_as(running, 0, 0, argv).await
}

/// Runs `argv` as `uid:gid` in the sentry: its standard output and its exit code.
pub(super) async fn run_inside_as(
    running: &Running,
    uid: u32,
    gid: u32,
    argv: &[&str],
) -> (String, i64) {
    let (mut read, write) = std::io::pipe().unwrap();
    let sent = vec![OwnedFd::from(write)];
    let leader = spawn_inside(running, spawn_of(argv, uid, gid, vec![1]), &sent)
        .await
        .unwrap_or_else(|why| panic!("{argv:?} did not start: {why}"));
    drop(sent);
    // Read beside the wait, so an output above a pipe's buffer cannot hold the process.
    let output = tokio::task::spawn_blocking(move || {
        let mut out = Vec::new();
        let _ = read.read_to_end(&mut out);
        out
    });
    let code = leader.ended().await;
    let out = output.await.unwrap();
    (String::from_utf8_lossy(&out).into_owned(), code)
}

/// The sentry proper: the child of the waiting parent `waiting` that is not the network
/// namespace's broker.
pub(super) fn sentry_proper(waiting: i32) -> Option<i32> {
    let parent = format!("{waiting}");
    std::fs::read_dir("/proc")
        .ok()?
        .flatten()
        .find_map(|entry| {
            let pid = entry.file_name().to_str()?.parse::<i32>().ok()?;
            let status = std::fs::read_to_string(entry.path().join("status")).ok()?;
            let ppid = status.lines().find_map(|line| line.strip_prefix("PPid:"))?;
            if ppid.trim() != parent {
                return None;
            }
            let cmdline = std::fs::read(entry.path().join("cmdline")).ok()?;
            let broker = cmdline
                .split(|&byte| byte == 0)
                .any(|word| word == b"--netns-broker");
            (!broker).then_some(pid)
        })
}

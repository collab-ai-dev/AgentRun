//! The launcher's first program: the library entry of `--exec PROG ARGS...` with `--uid`,
//! `--gid` and `--cwd`, and the end wait of the thread that holds the sweep's timer. The binds
//! (`--bind`) are the host's launcher binds, which the first view reads when the kernel is made.
//!
//! The program is process 2 of the first PID namespace, a child of the sentry's own process 1
//! (not an init): orphans go to process 1. The first thread holds the sweep's timer and waits for
//! the program's end, sweeping old address spaces as their timer fires.

use std::sync::Arc;

use crate::fs::Attached;
use crate::kernel::{Kernel, KernelEvent, Listener};
use crate::lock::Lock;
use crate::platform::{Errno, Host, HostFd, POLLIN, PollEntry, SysResult};
use crate::spawn::SpawnRequest;
use crate::task::ExitStatus;

/// What `--exec` starts.
#[derive(Clone, Debug, Default)]
pub struct Launch {
    pub argv: Vec<Vec<u8>>,
    pub envp: Vec<Vec<u8>>,
    /// `--uid`, `--gid`: default 0.
    pub uid: u32,
    pub gid: u32,
    /// `--cwd`: default `/`.
    pub cwd: Vec<u8>,
    /// The descriptors that become the program's numbers (its standard streams).
    pub attached: Vec<Attached>,
}

/// The ends of processes the sentry's process 1 reaped, as a listener of the core's events
/// hears them; each end writes the wake eventfd.
#[derive(Debug)]
struct EndListener {
    ended: Lock<Vec<(i32, ExitStatus)>>,
    wake: HostFd,
    host: Arc<dyn Host>,
}

impl Listener for EndListener {
    fn event(&self, event: &KernelEvent) {
        if let KernelEvent::Exited { pid, status } = *event {
            self.ended.lock().push((pid, status));
            let _ = self.host.write(self.wake.raw(), &1u64.to_ne_bytes());
        }
    }
}

/// A started first program.
#[derive(Debug)]
pub struct Launched {
    pub pid: i32,
    listener: Arc<EndListener>,
    kernel: Arc<Kernel>,
}

impl Kernel {
    /// Starts the `--exec` program: the sweep's timer is made for the first thread, and the
    /// program is spawned with the identity and directory asked. The `--bind` options reach the
    /// first view before the kernel is made, through the host's launcher binds.
    pub fn launch(self: &Arc<Self>, launch: Launch) -> SysResult<Launched> {
        let host = Arc::clone(self.host());
        let raw = host.eventfd(0, false)?;
        let wake = HostFd::new(raw, Arc::clone(&host));
        let listener = Arc::new(EndListener {
            ended: Lock::new(Vec::new()),
            wake,
            host: Arc::clone(&host),
        });
        self.add_listener(Arc::clone(&listener) as Arc<dyn Listener>);
        if self.exec.sweep.timer() < 0 {
            // A sentry with no timer lists nothing: the spaces go at their threads' waits.
            let _ = self.exec.sweep.start(&*host);
        }
        let req = SpawnRequest {
            argv: launch.argv,
            envp: launch.envp,
            cwd: if launch.cwd.is_empty() {
                b"/".to_vec()
            } else {
                launch.cwd
            },
            uid: launch.uid,
            gid: launch.gid,
            attached: launch.attached,
            ..SpawnRequest::default()
        };
        let pid = self.spawn(req)?;
        Ok(Launched {
            pid,
            listener,
            kernel: Arc::clone(self),
        })
    }
}

impl Launched {
    /// The program's end, if it came.
    #[track_caller]
    pub fn status(&self) -> Option<ExitStatus> {
        self.listener
            .ended
            .lock()
            .iter()
            .find(|(p, _)| *p == self.pid)
            .map(|&(_, s)| s)
    }

    /// Waits for the program's end, running the sweep at each expiration of its timer. A poll
    /// error other than `EINTR` pauses 1 ms and polls again.
    pub fn wait(&self) -> ExitStatus {
        let host = Arc::clone(self.kernel.host());
        let wake = self.listener.wake.raw();
        loop {
            if let Some(s) = self.status() {
                return s;
            }
            let timer = self.kernel.exec.sweep.timer();
            let mut fds = vec![PollEntry {
                fd: wake,
                events: POLLIN,
                revents: 0,
            }];
            if timer >= 0 {
                fds.push(PollEntry {
                    fd: timer,
                    events: POLLIN,
                    revents: 0,
                });
            }
            match host.poll(&mut fds, None) {
                Ok(_) => {}
                Err(e) if e == Errno::EINTR => continue,
                Err(_) => {
                    let _ = host.poll(&mut [], Some(1_000_000));
                    continue;
                }
            }
            if fds.get(1).is_some_and(|t| t.revents & POLLIN != 0) {
                let mut count = [0u8; 8];
                let _ = host.read(timer, &mut count);
                let now = self.kernel.now_ns();
                self.kernel.exec.sweep.run(&self.kernel, now);
            }
            if fds[0].revents & POLLIN != 0 {
                let mut count = [0u8; 8];
                let _ = host.read(wake, &mut count);
            }
        }
    }
}

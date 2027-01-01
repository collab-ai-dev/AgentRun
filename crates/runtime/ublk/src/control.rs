//! The process's one control ring, driven by one `ublk-control` thread: a caller hands its
//! command over and waits for its answer, and the kernel runs each command on a worker of the
//! ring's io-wq.
//!
//! The commands' encodings ([`ControlClient`]) run over any [`ControlCall`], and the thread's
//! loop over any [`ControlRingOps`]: the kernel's control ring on Linux, a fake in tests.

use std::collections::{HashMap, VecDeque};
use std::io;
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::thread::JoinHandle;
use std::time::Duration;

use agentrun_ublk_sys::abi::{
    UBLK_DEVICE_INFO_LEN, UBLK_FEATURES_LEN, UBLK_PARAMS_LEN, UBLK_U_CMD_ADD_DEV,
    UBLK_U_CMD_DEL_DEV, UBLK_U_CMD_END_USER_RECOVERY, UBLK_U_CMD_GET_DEV_INFO,
    UBLK_U_CMD_GET_FEATURES, UBLK_U_CMD_GET_PARAMS, UBLK_U_CMD_SET_PARAMS, UBLK_U_CMD_START_DEV,
    UBLK_U_CMD_START_USER_RECOVERY, UBLK_U_CMD_STOP_DEV, UBLK_U_CMD_UPDATE_SIZE,
};
use agentrun_ublk_sys::{ControlCompletion, UblkControlCommand, UblkDeviceInfo, UblkParams};
use snafu::ResultExt;

use crate::error::{IoSnafu, Result};
use crate::lifecycle::ControlCommands;
use crate::wake::Wake;

/// The errno a command is answered with once the control thread is gone (`ESHUTDOWN`).
const ESHUTDOWN: i32 = 108;
/// The errno of an answer that broke the driver's contract (`EPROTO`).
const EPROTO: i32 = 71;
/// How long the thread rests before it enters again a ring that passingly refused, with no
/// completion to take.
const RING_REST: Duration = Duration::from_millis(1);
const WAKE: u64 = u64::MAX;

/// A command's answer: the kernel's result and the command's buffer as the kernel left it.
pub type Reply = (i32, Option<Vec<u8>>);

struct Request {
    op: u32,
    cmd: UblkControlCommand,
    buffer: Option<Vec<u8>>,
    reply: SyncSender<Reply>,
}

/// What carries one control command to the driver and brings its answer back.
pub trait ControlCall: Send + Sync {
    /// Runs command `op` (`UBLK_U_CMD_*`) of `cmd` with `buffer`; a failure is the errno.
    fn call(
        &self,
        op: u32,
        cmd: UblkControlCommand,
        buffer: Option<Vec<u8>>,
    ) -> std::result::Result<Reply, i32>;
}

/// The driver's control commands, encoded as the driver takes them, over a [`ControlCall`].
#[derive(Debug)]
pub struct ControlClient<T> {
    call: T,
}

impl<T: ControlCall> ControlClient<T> {
    /// The commands over `call`.
    pub fn over(call: T) -> Self {
        ControlClient { call }
    }

    fn call(
        &self,
        op: u32,
        cmd: UblkControlCommand,
        buffer: Option<Vec<u8>>,
    ) -> std::result::Result<Reply, i32> {
        self.call.call(op, cmd, buffer)
    }

    fn simple(&self, op: u32, dev_id: u32, data: u64) -> std::result::Result<(), i32> {
        let mut cmd = UblkControlCommand::for_device(dev_id);
        cmd.data = data;
        self.call(op, cmd, None).map(drop)
    }
}

impl<T: ControlCall> ControlCommands for ControlClient<T> {
    fn features(&self) -> std::result::Result<u64, i32> {
        let buffer = vec![0u8; usize::from(UBLK_FEATURES_LEN)];
        let (_, buffer) = self.call(
            UBLK_U_CMD_GET_FEATURES,
            UblkControlCommand::for_device(u32::MAX),
            Some(buffer),
        )?;
        buffer
            .and_then(|b| b.get(..8).and_then(|s| s.try_into().ok()))
            .map(u64::from_ne_bytes)
            .ok_or(EPROTO)
    }

    fn add(&self, info: &UblkDeviceInfo) -> std::result::Result<UblkDeviceInfo, i32> {
        let (_, buffer) = self.call(
            UBLK_U_CMD_ADD_DEV,
            UblkControlCommand::for_device(info.dev_id),
            Some(info.encode().to_vec()),
        )?;
        buffer
            .and_then(|b| UblkDeviceInfo::decode(&b))
            .ok_or(EPROTO)
    }

    fn info(&self, dev_id: u32) -> std::result::Result<UblkDeviceInfo, i32> {
        let (_, buffer) = self.call(
            UBLK_U_CMD_GET_DEV_INFO,
            UblkControlCommand::for_device(dev_id),
            Some(vec![0u8; UBLK_DEVICE_INFO_LEN]),
        )?;
        buffer
            .and_then(|b| UblkDeviceInfo::decode(&b))
            .ok_or(EPROTO)
    }

    fn set_params(&self, dev_id: u32, params: &UblkParams) -> std::result::Result<(), i32> {
        self.call(
            UBLK_U_CMD_SET_PARAMS,
            UblkControlCommand::for_device(dev_id),
            Some(params.encode().to_vec()),
        )
        .map(drop)
    }

    fn params(&self, dev_id: u32) -> std::result::Result<UblkParams, i32> {
        let asked = UblkParams {
            len: UBLK_PARAMS_LEN as u32,
            ..UblkParams::default()
        };
        let (_, buffer) = self.call(
            UBLK_U_CMD_GET_PARAMS,
            UblkControlCommand::for_device(dev_id),
            Some(asked.encode().to_vec()),
        )?;
        buffer.and_then(|b| UblkParams::decode(&b)).ok_or(EPROTO)
    }

    fn start(&self, dev_id: u32, pid: i32) -> std::result::Result<(), i32> {
        self.simple(UBLK_U_CMD_START_DEV, dev_id, pid as u64)
    }

    fn stop(&self, dev_id: u32) -> std::result::Result<(), i32> {
        self.simple(UBLK_U_CMD_STOP_DEV, dev_id, 0)
    }

    fn delete(&self, dev_id: u32) -> std::result::Result<(), i32> {
        self.simple(UBLK_U_CMD_DEL_DEV, dev_id, 0)
    }

    fn start_recovery(&self, dev_id: u32) -> std::result::Result<(), i32> {
        self.simple(UBLK_U_CMD_START_USER_RECOVERY, dev_id, 0)
    }

    fn end_recovery(&self, dev_id: u32, pid: i32) -> std::result::Result<(), i32> {
        self.simple(UBLK_U_CMD_END_USER_RECOVERY, dev_id, pid as u64)
    }

    fn update_size(&self, dev_id: u32, sectors: u64) -> std::result::Result<(), i32> {
        self.simple(UBLK_U_CMD_UPDATE_SIZE, dev_id, sectors)
    }
}

/// The control thread and the way to it.
#[derive(Debug)]
pub struct ThreadCall {
    requests: Option<Sender<Request>>,
    wake: Arc<Wake>,
    thread: Option<JoinHandle<()>>,
    lost: Arc<AtomicBool>,
}

impl ControlCall for ThreadCall {
    fn call(
        &self,
        op: u32,
        cmd: UblkControlCommand,
        buffer: Option<Vec<u8>>,
    ) -> std::result::Result<Reply, i32> {
        let (reply, answer) = mpsc::sync_channel(1);
        let sent = self.requests.as_ref().is_some_and(|tx| {
            tx.send(Request {
                op,
                cmd,
                buffer,
                reply,
            })
            .is_ok()
        });
        if !sent {
            return Err(ESHUTDOWN);
        }
        self.wake.notify();
        let (result, buffer) = answer.recv().map_err(|_| ESHUTDOWN)?;
        if result < 0 {
            return Err(-result);
        }
        Ok((result, buffer))
    }
}

impl Drop for ThreadCall {
    fn drop(&mut self) {
        self.requests = None;
        self.wake.notify();
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The process's control thread, carrying the driver's commands.
pub type ControlThread = ControlClient<ThreadCall>;

impl ControlClient<ThreadCall> {
    /// Starts the control thread over `ring`: a caller writes `notify` after handing a command
    /// over, and the thread's ring polls `poll` (one eventfd serves as both on Linux). `again`
    /// opens the ring that takes over, once, from one that can no longer be entered.
    pub fn start<R: ControlRingOps + Send + 'static>(
        ring: R,
        notify: Arc<OwnedFd>,
        poll: Arc<OwnedFd>,
        again: impl FnOnce() -> io::Result<R> + Send + 'static,
    ) -> Result<Self> {
        let (tx, rx) = mpsc::channel();
        let lost = Arc::new(AtomicBool::new(false));
        let ended = Arc::clone(&lost);
        let wake = Arc::new(Wake::new(notify, poll));
        let woken = Arc::clone(&wake);
        let thread = std::thread::Builder::new()
            .name("ublk-control".to_owned())
            .spawn(move || run(ring, again, rx, &woken, &ended))
            .context(IoSnafu {
                op: "spawn the ublk control thread",
            })?;
        Ok(ControlClient::over(ThreadCall {
            requests: Some(tx),
            wake,
            thread: Some(thread),
            lost,
        }))
    }

    /// Whether the thread ended because no ring carries its commands any more. This process
    /// starts, stops and takes back no device from then on; the next one does.
    pub fn is_lost(&self) -> bool {
        self.call.lost.load(Ordering::Acquire)
    }
}

/// What the control thread's loop needs of its ring.
pub trait ControlRingOps {
    /// Whether the ring takes one more command before it is submitted.
    fn has_room(&mut self) -> bool;
    /// Queues command `op` of `cmd` with `buffer`, answered later under `token`. The caller
    /// asked for the room.
    fn push(
        &mut self,
        op: u32,
        cmd: UblkControlCommand,
        buffer: Option<Vec<u8>>,
        token: u64,
    ) -> io::Result<()>;
    /// Queues a one-shot poll for readability of `fd`, answered under `token`.
    fn push_poll(&mut self, fd: &Arc<OwnedFd>, token: u64) -> io::Result<()>;
    /// Submits what is queued and waits for at least `want` completions.
    fn submit_and_wait(&mut self, want: usize) -> io::Result<usize>;
    /// The next completion, if one is ready.
    fn reap(&mut self) -> Option<ControlCompletion>;
}

/// The commands the control thread has: those in the ring by their tokens, and those that wait
/// for room in it, in order.
#[derive(Default)]
struct Carried {
    replies: HashMap<u64, SyncSender<Reply>>,
    waiting: VecDeque<Request>,
    next: u64,
}

/// The control thread: carries commands over `ring`, and over the one that `again` opens once
/// the first can no longer be entered. A second ring that breaks, or none, is the end: `lost`
/// is set, and every command from then on fails.
fn run<R: ControlRingOps>(
    mut ring: R,
    again: impl FnOnce() -> io::Result<R>,
    requests: Receiver<Request>,
    wake: &Wake,
    lost: &AtomicBool,
) {
    let mut carried = Carried::default();
    let mut again = Some(again);
    while let Err(error) = carry(&mut ring, &mut carried, &requests, wake) {
        tracing::error!(
            %error,
            in_flight = carried.replies.len(),
            "the ublk control ring cannot be entered; no command in it is answered"
        );
        let opened = again.take().map(|open| open());
        let Some(Ok(new)) = opened else {
            if let Some(Err(error)) = opened {
                tracing::error!(%error, "no other ublk control ring opens");
            }
            lost.store(true, Ordering::Release);
            carried.fail_in_flight();
            return;
        };
        ring = new;
        carried.fail_in_flight();
    }
}

impl Carried {
    /// Answers each command of a ring that answers nothing again: whether it ran is not known.
    fn fail_in_flight(&mut self) {
        for (_, reply) in self.replies.drain() {
            let _ = reply.send((-EPROTO, None));
        }
    }
}

/// Hands each command to the ring and answers each completion, until no caller is left. An error
/// says that the ring can no longer be entered.
fn carry<R: ControlRingOps>(
    ring: &mut R,
    carried: &mut Carried,
    requests: &Receiver<Request>,
    wake: &Wake,
) -> io::Result<()> {
    // A wake that the ring before this one took is not lost with it: the requests are looked at
    // from here on.
    wake.acknowledge();
    let mut closed = false;
    let mut polling = false;
    loop {
        loop {
            match requests.try_recv() {
                Ok(request) => carried.waiting.push_back(request),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    closed = true;
                    break;
                }
            }
        }
        if !polling {
            polling = ring.push_poll(wake.poll(), WAKE).is_ok();
        }
        // What the ring has no room for waits here: no caller sees a full ring.
        while !carried.waiting.is_empty() && ring.has_room() {
            let Some(request) = carried.waiting.pop_front() else {
                break;
            };
            let token = carried.next;
            carried.next = (carried.next + 1) % WAKE;
            match ring.push(request.op, request.cmd, request.buffer, token) {
                Ok(()) => {
                    carried.replies.insert(token, request.reply);
                }
                Err(e) => {
                    let errno = e.raw_os_error().unwrap_or(EPROTO);
                    let _ = request.reply.send((-errno, None));
                }
            }
        }
        if closed && carried.replies.is_empty() && carried.waiting.is_empty() {
            return Ok(());
        }
        // Commands that wait need the ring's room, which its submission gives, and no answer.
        let want = usize::from(carried.waiting.is_empty());
        let refused = match ring.submit_and_wait(want) {
            Ok(_) => false,
            Err(error) if passes(&error) => true,
            Err(error) => return Err(error),
        };
        let mut reaped = false;
        while let Some(done) = ring.reap() {
            reaped = true;
            if done.token == WAKE {
                wake.acknowledge();
                polling = false;
            } else if let Some(reply) = carried.replies.remove(&done.token) {
                let _ = reply.send((done.result, done.buffer));
            }
        }
        if refused && !reaped {
            std::thread::sleep(RING_REST);
        }
    }
}

/// Whether a ring that answered `error` to its entering takes the next one: the kernel was short
/// of memory, or completions wait to be taken.
fn passes(error: &io::Error) -> bool {
    matches!(
        error.kind(),
        io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock | io::ErrorKind::ResourceBusy
    )
}

#[cfg(test)]
#[path = "control.test.rs"]
pub(crate) mod tests;

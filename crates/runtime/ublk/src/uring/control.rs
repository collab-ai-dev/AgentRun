//! The process's one control ring, driven by one `ublk-control` thread: a caller hands its
//! command over and waits for its answer, and the kernel runs each command on a worker of the
//! ring's io-wq.

use std::collections::{HashMap, VecDeque};
use std::os::fd::OwnedFd;
use std::sync::Arc;
use std::sync::mpsc::{self, Receiver, Sender, SyncSender, TryRecvError};
use std::thread::JoinHandle;

use agentrun_ublk_sys::abi::{
    UBLK_DEVICE_INFO_LEN, UBLK_FEATURES_LEN, UBLK_PARAMS_LEN, UBLK_U_CMD_ADD_DEV,
    UBLK_U_CMD_DEL_DEV, UBLK_U_CMD_END_USER_RECOVERY, UBLK_U_CMD_GET_DEV_INFO,
    UBLK_U_CMD_GET_FEATURES, UBLK_U_CMD_GET_PARAMS, UBLK_U_CMD_SET_PARAMS, UBLK_U_CMD_START_DEV,
    UBLK_U_CMD_START_USER_RECOVERY, UBLK_U_CMD_STOP_DEV, UBLK_U_CMD_UPDATE_SIZE,
};
use agentrun_ublk_sys::{ControlRing, UblkControlCommand, UblkDeviceInfo, UblkParams};
use snafu::ResultExt;

use super::wake::{drain, eventfd, notify};
use crate::error::{IoSnafu, Result};
use crate::lifecycle::ControlCommands;

/// The control ring's depth.
pub const CONTROL_RING_ENTRIES: u32 = 4096;
/// The errno a command is answered with once the control thread is gone (`ESHUTDOWN`).
const ESHUTDOWN: i32 = 108;
/// The errno of an answer that broke the driver's contract (`EPROTO`).
const EPROTO: i32 = 71;
/// The errno of a command the full ring could not take (`EAGAIN`).
const EAGAIN: i32 = 11;
const WAKE: u64 = u64::MAX;

type Reply = (i32, Option<Vec<u8>>);

struct Request {
    op: u32,
    cmd: UblkControlCommand,
    buffer: Option<Vec<u8>>,
    reply: SyncSender<Reply>,
}

/// The control thread and the way to it.
#[derive(Debug)]
pub struct ControlThread {
    requests: Option<Sender<Request>>,
    wake: Arc<OwnedFd>,
    thread: Option<JoinHandle<()>>,
}

impl ControlThread {
    /// Opens the control ring and starts its thread. `max_workers` bounds the ring's io-wq
    /// workers (`remote.device_control_workers`; none leaves the kernel's bound).
    pub fn spawn(max_workers: Option<u32>) -> Result<Self> {
        let ring = ControlRing::open(CONTROL_RING_ENTRIES, max_workers).context(IoSnafu {
            op: "open the ublk control ring",
        })?;
        let wake = Arc::new(eventfd()?);
        let (tx, rx) = mpsc::channel();
        let thread_wake = Arc::clone(&wake);
        let thread = std::thread::Builder::new()
            .name("ublk-control".to_owned())
            .spawn(move || run(ring, rx, thread_wake))
            .context(IoSnafu {
                op: "spawn the ublk control thread",
            })?;
        Ok(ControlThread {
            requests: Some(tx),
            wake,
            thread: Some(thread),
        })
    }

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
        notify(&self.wake);
        let (result, buffer) = answer.recv().map_err(|_| ESHUTDOWN)?;
        if result < 0 {
            return Err(-result);
        }
        Ok((result, buffer))
    }

    fn simple(&self, op: u32, dev_id: u32, data: u64) -> std::result::Result<(), i32> {
        let mut cmd = UblkControlCommand::for_device(dev_id);
        cmd.data = data;
        self.call(op, cmd, None).map(drop)
    }
}

impl Drop for ControlThread {
    fn drop(&mut self) {
        self.requests = None;
        notify(&self.wake);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl ControlCommands for ControlThread {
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

/// The control thread: hands each command to the ring, answers each completion.
fn run(mut ring: ControlRing, requests: Receiver<Request>, wake: Arc<OwnedFd>) {
    let mut replies: HashMap<u64, SyncSender<Reply>> = HashMap::new();
    let mut waiting: VecDeque<Request> = VecDeque::new();
    let mut next: u64 = 0;
    let mut closed = false;
    let mut polling = ring.push_poll(&wake, WAKE).is_ok();
    loop {
        loop {
            match requests.try_recv() {
                Ok(request) => waiting.push_back(request),
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    closed = true;
                    break;
                }
            }
        }
        while let Some(request) = waiting.pop_front() {
            let token = next;
            next = (next + 1) % WAKE;
            match ring.push(request.op, request.cmd, request.buffer, token) {
                Ok(()) => {
                    replies.insert(token, request.reply);
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    // A full ring (4,096 commands in flight) answers the caller `EAGAIN`; the
                    // ring drains before the next request is handed over.
                    let _ = request.reply.send((-EAGAIN, None));
                    break;
                }
                Err(e) => {
                    let errno = e.raw_os_error().unwrap_or(EPROTO);
                    let _ = request.reply.send((-errno, None));
                }
            }
        }
        if closed && replies.is_empty() {
            return;
        }
        if !polling {
            polling = ring.push_poll(&wake, WAKE).is_ok();
        }
        if ring.submit_and_wait(1).is_err() {
            // A ring that cannot be entered answers nothing again: fail every waiter.
            for (_, reply) in replies.drain() {
                let _ = reply.send((-EPROTO, None));
            }
            return;
        }
        while let Some(done) = ring.reap() {
            if done.token == WAKE {
                drain(&wake);
                polling = false;
            } else if let Some(reply) = replies.remove(&done.token) {
                let _ = reply.send((done.result, done.buffer));
            }
        }
    }
}

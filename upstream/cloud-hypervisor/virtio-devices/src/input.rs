// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

//! A virtio-input pointer: a tablet or a mouse fed from a host socket.
//!
//! The device binds a datagram Unix socket at the configured path (a stale
//! socket left there is removed first). The host sends it whole 8-byte
//! `virtio_input_event`s (le16 type, le16 code, le32 value), one or more a
//! datagram; a datagram that is not a non-empty multiple of 8 bytes, or that
//! is longer than 512 events, is dropped whole. Each event fills one buffer
//! of the guest's event queue. While the guest has no free buffer the device
//! stops reading the socket, so further datagrams wait there and a sender
//! that does not wait finds the socket full. The status queue is drained.
//!
//! A tablet reports absolute axes (`ABS_X`, `ABS_Y`, each 0 to 32767), the
//! left, right and middle buttons and `BTN_TOUCH`, which macOS needs to place
//! its pointer; a mouse relative moves (`REL_X`, `REL_Y`), the same buttons
//! and a wheel (`REL_WHEEL`). The configuration space answers the selects
//! `ID_NAME`, `ID_SERIAL` (the device's ID), `ID_DEVIDS`, `PROP_BITS` (none),
//! `EV_BITS` and `ABS_INFO`.
//!
//! A snapshot holds the features and the configuration select; the
//! transport holds the queues. A restored device binds its socket again, at
//! the path its restored configuration names. Events in flight are not kept.

use std::collections::VecDeque;
use std::fs;
use std::io::{self, ErrorKind};
use std::os::fd::AsRawFd;
use std::os::unix::fs::FileTypeExt;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};
use std::result;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Barrier};

use anyhow::anyhow;
use event_monitor::event;
use log::{error, info, warn};
use seccompiler::SeccompAction;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use virtio_queue::{Queue, QueueT};
use vm_memory::{Bytes, GuestAddressSpace, GuestMemoryAtomic};
use vm_migration::{Migratable, MigratableError, Pausable, Snapshot, Snapshottable, Transportable};
use vm_virtio::AccessPlatform;
use vm_virtio::checked_descriptor::DescriptorChainExt;
use vmm_sys_util::eventfd::EventFd;

use super::{
    ActivateError, ActivateResult, EPOLL_HELPER_EVENT_LAST, EpollHelper, EpollHelperError,
    EpollHelperHandler, VIRTIO_F_ACCESS_PLATFORM, VIRTIO_F_VERSION_1, VirtioCommon, VirtioDevice,
    VirtioDeviceType,
};
use crate::device::ActivationContext;
use crate::seccomp_filters::Thread;
use crate::{GuestMemory, VirtioInterrupt, VirtioInterruptType};

const QUEUE_SIZE: u16 = 64;
const QUEUE_SIZES: &[u16] = &[QUEUE_SIZE, QUEUE_SIZE];
const EVENT_QUEUE: u16 = 0;
const STATUS_QUEUE: u16 = 1;

/// The size of one `virtio_input_event`.
pub const EVENT_SIZE: usize = 8;
/// The most events one datagram carries.
pub const MAX_EVENTS_PER_DATAGRAM: usize = 512;
/// The largest value of a tablet's absolute axes; the smallest is 0.
pub const ABS_MAX: u32 = 32767;

const EVENT_QUEUE_EVENT: u16 = EPOLL_HELPER_EVENT_LAST + 1;
const STATUS_QUEUE_EVENT: u16 = EPOLL_HELPER_EVENT_LAST + 2;
const SOCKET_EVENT: u16 = EPOLL_HELPER_EVENT_LAST + 3;

// Configuration selects.
const CFG_ID_NAME: u8 = 0x01;
const CFG_ID_SERIAL: u8 = 0x02;
const CFG_ID_DEVIDS: u8 = 0x03;
const CFG_PROP_BITS: u8 = 0x10;
const CFG_EV_BITS: u8 = 0x11;
const CFG_ABS_INFO: u8 = 0x12;

/// `select`, `subsel`, `size`, five reserved bytes, then 128 bytes of data.
const CONFIG_HEADER: usize = 8;
const CONFIG_DATA: usize = 128;
const CONFIG_SIZE: usize = CONFIG_HEADER + CONFIG_DATA;

// Linux input event types and codes.
const EV_KEY: u8 = 0x01;
const EV_REL: u8 = 0x02;
const EV_ABS: u8 = 0x03;
const BTN_LEFT: u16 = 0x110;
const BTN_RIGHT: u16 = 0x111;
const BTN_MIDDLE: u16 = 0x112;
const BTN_TOUCH: u16 = 0x14a;
const REL_X: u16 = 0x00;
const REL_Y: u16 = 0x01;
const REL_WHEEL: u16 = 0x08;
const ABS_X: u16 = 0x00;
const ABS_Y: u16 = 0x01;
const BUS_VIRTUAL: u16 = 0x06;

#[derive(Error, Debug)]
pub enum Error {
    #[error("Cannot bind the input socket {0:?}")]
    Bind(PathBuf, #[source] io::Error),
    #[error("{0:?} exists and is not a socket")]
    NotASocket(PathBuf),
    #[error("Cannot read the input socket")]
    Receive(#[source] io::Error),
    #[error("Failed adding used index")]
    QueueAddUsed(#[source] virtio_queue::Error),
    #[error("Failed signalling the guest")]
    Signal(#[source] io::Error),
}

/// What a pointer device reports.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputKind {
    /// Absolute axes, buttons and touch.
    Tablet,
    /// Relative moves, buttons and a wheel.
    Mouse,
}

impl InputKind {
    fn name(self) -> &'static [u8] {
        match self {
            InputKind::Tablet => b"Virtio Tablet",
            InputKind::Mouse => b"Virtio Mouse",
        }
    }

    fn product(self) -> u16 {
        match self {
            InputKind::Tablet => 0x0003,
            InputKind::Mouse => 0x0002,
        }
    }

    /// The codes of each event type the device reports.
    fn codes(self, event_type: u8) -> &'static [u16] {
        match (self, event_type) {
            (InputKind::Tablet, EV_KEY) => &[BTN_LEFT, BTN_RIGHT, BTN_MIDDLE, BTN_TOUCH],
            (InputKind::Tablet, EV_ABS) => &[ABS_X, ABS_Y],
            (InputKind::Mouse, EV_KEY) => &[BTN_LEFT, BTN_RIGHT, BTN_MIDDLE],
            (InputKind::Mouse, EV_REL) => &[REL_X, REL_Y, REL_WHEEL],
            _ => &[],
        }
    }
}

/// The data of the configuration select `select`/`subsel`; its length is
/// the `size` the guest reads.
fn config_data(kind: InputKind, serial: &str, select: u8, subsel: u8) -> Vec<u8> {
    let mut data = match (select, subsel) {
        (CFG_ID_NAME, 0) => kind.name().to_vec(),
        (CFG_ID_SERIAL, 0) => serial.as_bytes().to_vec(),
        (CFG_ID_DEVIDS, 0) => [BUS_VIRTUAL, 0x0627, kind.product(), 0x0001]
            .iter()
            .flat_map(|field| field.to_le_bytes())
            .collect(),
        (CFG_EV_BITS, event_type) => {
            let codes = kind.codes(event_type);
            let len = codes
                .iter()
                .max()
                .map_or(0, |code| usize::from(*code) / 8 + 1);
            let mut bitmap = vec![0u8; len];
            for code in codes {
                bitmap[usize::from(*code) / 8] |= 1 << (code % 8);
            }
            bitmap
        }
        (CFG_ABS_INFO, axis) if kind.codes(EV_ABS).contains(&u16::from(axis)) => {
            // min, max, fuzz, flat, res
            [0, ABS_MAX, 0, 0, 0]
                .iter()
                .flat_map(|field| field.to_le_bytes())
                .collect()
        }
        // No properties.
        (CFG_PROP_BITS, _) => Vec::new(),
        _ => Vec::new(),
    };
    data.truncate(CONFIG_DATA);
    data
}

/// The configuration space for `select`/`subsel`.
fn config_space(kind: InputKind, serial: &str, select: u8, subsel: u8) -> [u8; CONFIG_SIZE] {
    let data = config_data(kind, serial, select, subsel);
    let mut config = [0u8; CONFIG_SIZE];
    config[0] = select;
    config[1] = subsel;
    config[2] = data.len() as u8;
    config[CONFIG_HEADER..CONFIG_HEADER + data.len()].copy_from_slice(&data);
    config
}

/// The events of one datagram, or None for a datagram that is dropped.
fn datagram_events(datagram: &[u8]) -> Option<impl Iterator<Item = [u8; EVENT_SIZE]> + '_> {
    let whole = !datagram.is_empty()
        && datagram.len().is_multiple_of(EVENT_SIZE)
        && datagram.len() <= MAX_EVENTS_PER_DATAGRAM * EVENT_SIZE;
    whole.then(|| {
        datagram.chunks_exact(EVENT_SIZE).map(|event| {
            let mut bytes = [0u8; EVENT_SIZE];
            bytes.copy_from_slice(event);
            bytes
        })
    })
}

/// Binds the device's socket at `path`, removing a stale socket there.
fn bind(path: &Path) -> result::Result<UnixDatagram, Error> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_socket() => {
            fs::remove_file(path).map_err(|e| Error::Bind(path.to_path_buf(), e))?;
        }
        Ok(_) => return Err(Error::NotASocket(path.to_path_buf())),
        Err(e) if e.kind() == ErrorKind::NotFound => {}
        Err(e) => return Err(Error::Bind(path.to_path_buf(), e)),
    }
    let socket = UnixDatagram::bind(path).map_err(|e| Error::Bind(path.to_path_buf(), e))?;
    socket
        .set_nonblocking(true)
        .map_err(|e| Error::Bind(path.to_path_buf(), e))?;
    Ok(socket)
}

struct InputEpollHandler {
    mem: GuestMemoryAtomic<GuestMemory>,
    event_queue: Queue,
    event_queue_evt: EventFd,
    status_queue: Option<(Queue, EventFd)>,
    socket: UnixDatagram,
    /// Whether the epoll loop watches the socket: only while no event waits
    /// for a guest buffer.
    socket_watched: bool,
    pending: VecDeque<[u8; EVENT_SIZE]>,
    interrupt_cb: Arc<dyn VirtioInterrupt>,
    kill_evt: EventFd,
    pause_evt: EventFd,
    access_platform: Option<Arc<dyn AccessPlatform>>,
}

impl InputEpollHandler {
    /// Writes waiting events to the guest's free event buffers. True if a
    /// buffer was used.
    fn deliver(&mut self) -> result::Result<bool, Error> {
        let mut used = false;
        while let Some(event) = self.pending.front() {
            let Some(mut chain) = self.event_queue.pop_descriptor_chain(self.mem.memory()) else {
                break;
            };
            let written = match chain.next_checked(self.access_platform.as_deref()) {
                Ok(Some(desc)) if desc.is_write_only() && desc.len() as usize >= EVENT_SIZE => {
                    match chain.memory().write_slice(event, desc.addr()) {
                        Ok(()) => EVENT_SIZE as u32,
                        Err(e) => {
                            warn!("Cannot write an input event to the guest: {e}");
                            0
                        }
                    }
                }
                _ => {
                    warn!("Skipping an input event buffer that cannot hold an event");
                    0
                }
            };
            self.event_queue
                .add_used(chain.memory(), chain.head_index(), written)
                .map_err(Error::QueueAddUsed)?;
            used = true;
            if written > 0 {
                self.pending.pop_front();
            }
        }
        Ok(used)
    }

    /// Reads the socket's next datagram into the waiting events. False when
    /// no datagram waits.
    fn receive(&mut self) -> result::Result<bool, Error> {
        let mut datagram = [0u8; MAX_EVENTS_PER_DATAGRAM * EVENT_SIZE + 1];
        match self.socket.recv(&mut datagram) {
            Ok(len) => {
                match datagram_events(&datagram[..len]) {
                    Some(events) => self.pending.extend(events),
                    None => warn!("Dropping an input datagram of {len} bytes"),
                }
                Ok(true)
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(false),
            Err(e) if e.kind() == ErrorKind::Interrupted => Ok(true),
            Err(e) => Err(Error::Receive(e)),
        }
    }

    /// Moves events from the socket to the guest while it has buffers, then
    /// watches the socket only if no event waits for a buffer.
    fn pump(&mut self, helper: &mut EpollHelper) -> result::Result<(), EpollHelperError> {
        let mut used = self.deliver().map_err(handle_error)?;
        while self.pending.is_empty() && self.receive().map_err(handle_error)? {
            used |= self.deliver().map_err(handle_error)?;
        }
        if used {
            self.signal(EVENT_QUEUE).map_err(handle_error)?;
        }
        let watch = self.pending.is_empty();
        if watch != self.socket_watched {
            let fd = self.socket.as_raw_fd();
            if watch {
                helper.add_event(fd, SOCKET_EVENT)?;
            } else {
                helper.del_event_custom(fd, SOCKET_EVENT, epoll::Events::EPOLLIN)?;
            }
            self.socket_watched = watch;
        }
        Ok(())
    }

    /// Completes every status buffer: the device takes no status.
    fn drain_status(&mut self) -> result::Result<(), Error> {
        let Some((queue, _)) = self.status_queue.as_mut() else {
            return Ok(());
        };
        let mut used = false;
        while let Some(chain) = queue.pop_descriptor_chain(self.mem.memory()) {
            queue
                .add_used(chain.memory(), chain.head_index(), 0)
                .map_err(Error::QueueAddUsed)?;
            used = true;
        }
        if used {
            self.signal(STATUS_QUEUE)?;
        }
        Ok(())
    }

    fn signal(&self, queue: u16) -> result::Result<(), Error> {
        self.interrupt_cb
            .trigger(VirtioInterruptType::Queue(queue))
            .map_err(Error::Signal)
    }

    fn run(
        &mut self,
        paused: &AtomicBool,
        paused_sync: &Barrier,
    ) -> result::Result<(), EpollHelperError> {
        let mut helper = EpollHelper::new(&self.kill_evt, &self.pause_evt)?;
        helper.add_event(self.event_queue_evt.as_raw_fd(), EVENT_QUEUE_EVENT)?;
        if let Some((_, evt)) = &self.status_queue {
            helper.add_event(evt.as_raw_fd(), STATUS_QUEUE_EVENT)?;
        }
        helper.add_event(self.socket.as_raw_fd(), SOCKET_EVENT)?;
        // Kicks and datagrams that came before the thread ran wake it at
        // once: the queue events keep their count and the socket is
        // level-triggered.
        self.socket_watched = true;
        helper.run(paused, paused_sync, self)?;
        Ok(())
    }
}

fn handle_error(e: Error) -> EpollHelperError {
    EpollHelperError::HandleEvent(anyhow!(e))
}

impl EpollHelperHandler for InputEpollHandler {
    fn handle_event(
        &mut self,
        helper: &mut EpollHelper,
        event: &epoll::Event,
    ) -> result::Result<(), EpollHelperError> {
        let ev_type = event.data as u16;
        match ev_type {
            EVENT_QUEUE_EVENT => {
                self.event_queue_evt.read().map_err(|e| {
                    EpollHelperError::HandleEvent(anyhow!("Failed to get queue event: {e:?}"))
                })?;
                self.pump(helper)
            }
            STATUS_QUEUE_EVENT => {
                if let Some((_, evt)) = &self.status_queue {
                    evt.read().map_err(|e| {
                        EpollHelperError::HandleEvent(anyhow!("Failed to get queue event: {e:?}"))
                    })?;
                }
                self.drain_status().map_err(handle_error)
            }
            SOCKET_EVENT => self.pump(helper),
            _ => Err(EpollHelperError::HandleEvent(anyhow!(
                "Unexpected event: {ev_type}"
            ))),
        }
    }
}

/// A virtio-input pointer device.
pub struct Input {
    common: VirtioCommon,
    id: String,
    kind: InputKind,
    socket: UnixDatagram,
    select: u8,
    subsel: u8,
    seccomp_action: SeccompAction,
    exit_evt: EventFd,
}

#[derive(Deserialize, Serialize)]
pub struct InputState {
    pub avail_features: u64,
    pub acked_features: u64,
    pub select: u8,
    pub subsel: u8,
}

impl Input {
    /// Makes a pointer device of `kind` that takes its events from a
    /// datagram socket it binds at `socket`.
    pub fn new(
        id: String,
        kind: InputKind,
        socket: &Path,
        access_platform_enabled: bool,
        seccomp_action: SeccompAction,
        exit_evt: EventFd,
        state: Option<InputState>,
    ) -> result::Result<Input, Error> {
        let socket = bind(socket)?;
        let (avail_features, acked_features, select, subsel, paused) = if let Some(state) = state {
            info!("Restoring virtio-input {id}");
            (
                state.avail_features,
                state.acked_features,
                state.select,
                state.subsel,
                true,
            )
        } else {
            let mut avail_features = 1u64 << VIRTIO_F_VERSION_1;
            if access_platform_enabled {
                avail_features |= 1u64 << VIRTIO_F_ACCESS_PLATFORM;
            }
            (avail_features, 0, 0, 0, false)
        };

        Ok(Input {
            common: VirtioCommon {
                device_type: VirtioDeviceType::Input as u32,
                queue_sizes: QUEUE_SIZES.to_vec(),
                paused_sync: Some(Arc::new(Barrier::new(2))),
                avail_features,
                acked_features,
                min_queues: 1,
                paused: Arc::new(AtomicBool::new(paused)),
                ..Default::default()
            },
            id,
            kind,
            socket,
            select,
            subsel,
            seccomp_action,
            exit_evt,
        })
    }

    fn state(&self) -> InputState {
        InputState {
            avail_features: self.common.avail_features,
            acked_features: self.common.acked_features,
            select: self.select,
            subsel: self.subsel,
        }
    }
}

impl VirtioDevice for Input {
    fn device_type(&self) -> u32 {
        self.common.device_type
    }

    fn queue_max_sizes(&self) -> &[u16] {
        &self.common.queue_sizes
    }

    fn features(&self) -> u64 {
        self.common.avail_features
    }

    fn ack_features(&mut self, value: u64) {
        self.common.ack_features(value);
    }

    fn config_size(&self) -> Option<u64> {
        Some(CONFIG_SIZE as u64)
    }

    fn read_config(&self, offset: u64, data: &mut [u8]) {
        let config = config_space(self.kind, &self.id, self.select, self.subsel);
        self.read_config_from_slice(&config, offset, data);
    }

    fn write_config(&mut self, offset: u64, data: &[u8]) {
        for (position, byte) in (offset..).zip(data) {
            match position {
                0 => self.select = *byte,
                1 => self.subsel = *byte,
                _ => {}
            }
        }
    }

    fn activate(&mut self, context: ActivationContext) -> ActivateResult {
        let ActivationContext {
            mem,
            interrupt_cb,
            queues,
            device_status,
        } = context;
        self.common.activate(&queues, Arc::clone(&interrupt_cb))?;
        let (kill_evt, pause_evt) = self.common.dup_eventfds()?;

        let mut event_queue = None;
        let mut status_queue = None;
        for (index, queue, evt) in queues {
            match index {
                EVENT_QUEUE => event_queue = Some((queue, evt)),
                STATUS_QUEUE => status_queue = Some((queue, evt)),
                _ => {}
            }
        }
        let Some((event_queue, event_queue_evt)) = event_queue else {
            error!("virtio-input {}: no event queue", self.id);
            return Err(ActivateError::BadActivate);
        };
        let socket = self.socket.try_clone().map_err(|e| {
            error!("Failed cloning the input socket: {e}");
            ActivateError::BadActivate
        })?;

        let mut handler = InputEpollHandler {
            mem,
            event_queue,
            event_queue_evt,
            status_queue,
            socket,
            socket_watched: false,
            pending: VecDeque::new(),
            interrupt_cb: Arc::clone(&interrupt_cb),
            kill_evt,
            pause_evt,
            access_platform: self.common.access_platform(),
        };

        let paused = Arc::clone(&self.common.paused);
        let paused_sync = self.common.paused_sync.clone();
        self.common.spawn_worker(
            &self.id,
            &self.seccomp_action,
            Thread::VirtioInput,
            &self.exit_evt,
            Arc::clone(&device_status),
            Arc::clone(&interrupt_cb),
            move || handler.run(&paused, paused_sync.as_ref().unwrap()),
        )?;

        event!("virtio-device", "activated", "id", &self.id);
        Ok(())
    }

    fn reset(&mut self) {
        self.common.reset();
        event!("virtio-device", "reset", "id", &self.id);
    }

    fn set_access_platform(&mut self, access_platform: Arc<dyn AccessPlatform>) {
        self.common.set_access_platform(access_platform);
    }

    fn access_platform(&self) -> Option<Arc<dyn AccessPlatform>> {
        self.common.access_platform()
    }
}

impl Pausable for Input {
    fn pause(&mut self) -> result::Result<(), MigratableError> {
        self.common.pause()
    }

    fn resume(&mut self) -> result::Result<(), MigratableError> {
        self.common.resume()
    }
}

impl Snapshottable for Input {
    fn id(&self) -> String {
        self.id.clone()
    }

    fn snapshot(&mut self) -> result::Result<Snapshot, MigratableError> {
        Snapshot::new_from_state(&self.state())
    }
}

impl Transportable for Input {}
impl Migratable for Input {}

#[cfg(test)]
mod tests;

// Copyright © 2026 AgentRun contributors
//
// SPDX-License-Identifier: Apache-2.0
//

use std::fs::File;
use std::io;
use std::sync::Mutex;

use libc::EFD_NONBLOCK;
use virtio_bindings::virtio_ring::VRING_DESC_F_WRITE;
use vm_memory::{GuestAddress, GuestMemoryAtomic};
use vm_virtio::queue::testing::VirtQueue as GuestQ;
use vmm_sys_util::tempdir::TempDir;

use super::*;

const EV_SYN: u8 = 0x00;

fn config(kind: InputKind, select: u8, subsel: u8) -> (u8, Vec<u8>) {
    let space = config_space(kind, "pointer0", select, subsel);
    assert_eq!((space[0], space[1]), (select, subsel));
    let size = space[2];
    assert!(
        space[CONFIG_HEADER + usize::from(size)..]
            .iter()
            .all(|b| *b == 0)
    );
    (
        size,
        space[CONFIG_HEADER..CONFIG_HEADER + usize::from(size)].to_vec(),
    )
}

fn bits(bitmap: &[u8]) -> Vec<u16> {
    (0..bitmap.len() * 8)
        .filter(|bit| bitmap[bit / 8] & (1 << (bit % 8)) != 0)
        .map(|bit| bit as u16)
        .collect()
}

#[test]
fn the_identity_selects_are_answered() {
    assert_eq!(
        config(InputKind::Tablet, CFG_ID_NAME, 0).1,
        b"Virtio Tablet"
    );
    assert_eq!(config(InputKind::Mouse, CFG_ID_NAME, 0).1, b"Virtio Mouse");
    assert_eq!(config(InputKind::Tablet, CFG_ID_SERIAL, 0).1, b"pointer0");
    assert_eq!(
        config(InputKind::Tablet, CFG_ID_DEVIDS, 0).1,
        [6, 0, 0x27, 0x06, 3, 0, 1, 0]
    );
    assert_eq!(
        config(InputKind::Mouse, CFG_ID_DEVIDS, 0).1,
        [6, 0, 0x27, 0x06, 2, 0, 1, 0]
    );
    assert_eq!(config(InputKind::Tablet, CFG_PROP_BITS, 0).0, 0);
    assert_eq!(config(InputKind::Tablet, 0, 0).0, 0);
    assert_eq!(config(InputKind::Tablet, 0x7f, 0).0, 0);
}

#[test]
fn a_tablet_reports_absolute_axes_buttons_and_touch() {
    let kind = InputKind::Tablet;
    assert_eq!(
        bits(&config(kind, CFG_EV_BITS, EV_KEY).1),
        [
            BTN_LEFT,
            BTN_RIGHT,
            BTN_MIDDLE,
            BTN_TOOL_FINGER,
            BTN_TOUCH
        ]
    );
    assert_eq!(bits(&config(kind, CFG_EV_BITS, EV_ABS).1), [ABS_X, ABS_Y]);
    for event_type in [EV_SYN, EV_REL, 4, 0x11, 0x1f] {
        assert_eq!(config(kind, CFG_EV_BITS, event_type).0, 0, "{event_type}");
    }
    for axis in [ABS_X, ABS_Y] {
        let (size, info) = config(kind, CFG_ABS_INFO, axis as u8);
        assert_eq!(size, 20);
        let fields: Vec<u32> = info
            .chunks_exact(4)
            .map(|field| u32::from_le_bytes(field.try_into().unwrap()))
            .collect();
        assert_eq!(fields, [0, ABS_MAX, 0, 0, 0]);
    }
    assert_eq!(config(kind, CFG_ABS_INFO, 2).0, 0);
}

#[test]
fn a_mouse_reports_relative_moves_buttons_and_a_wheel() {
    let kind = InputKind::Mouse;
    assert_eq!(
        bits(&config(kind, CFG_EV_BITS, EV_KEY).1),
        [BTN_LEFT, BTN_RIGHT, BTN_MIDDLE]
    );
    assert_eq!(
        bits(&config(kind, CFG_EV_BITS, EV_REL).1),
        [REL_X, REL_Y, REL_WHEEL]
    );
    assert_eq!(config(kind, CFG_EV_BITS, EV_ABS).0, 0);
    assert_eq!(config(kind, CFG_ABS_INFO, 0).0, 0);
}

#[test]
fn datagrams_of_whole_events_are_taken() {
    let event = [1u8, 0, 0x10, 0x01, 1, 0, 0, 0];
    let events: Vec<_> = datagram_events(&event).unwrap().collect();
    assert_eq!(events, [event]);
    assert_eq!(datagram_events(&[0; 16]).unwrap().count(), 2);
    let largest = vec![0; MAX_EVENTS_PER_DATAGRAM * EVENT_SIZE];
    assert_eq!(
        datagram_events(&largest).unwrap().count(),
        MAX_EVENTS_PER_DATAGRAM
    );
    for len in [0, 1, 7, 9, 15, MAX_EVENTS_PER_DATAGRAM * EVENT_SIZE + 8] {
        assert!(datagram_events(&vec![0; len]).is_none(), "{len}");
    }
}

fn socket_dir() -> TempDir {
    TempDir::new_with_prefix("/tmp/virtio-input").unwrap()
}

fn device(path: &Path, kind: InputKind) -> Input {
    Input::new(
        "pointer0".to_string(),
        kind,
        path,
        false,
        SeccompAction::Allow,
        EventFd::new(EFD_NONBLOCK).unwrap(),
        None,
    )
    .unwrap()
}

#[test]
fn a_device_binds_where_nothing_is_and_leaves_what_is_there() {
    let dir = socket_dir();
    let path = dir.as_path().join("tablet.sock");
    let input = device(&path, InputKind::Tablet);
    let sender = UnixDatagram::unbound().unwrap();
    sender.send_to(&[0; 8], &path).unwrap();
    let mut buf = [0u8; 16];
    assert_eq!(input.socket.recv(&mut buf).unwrap(), 8);

    let file = dir.as_path().join("file");
    File::create(&file).unwrap();
    for taken in [&path, &file] {
        let error = Input::new(
            "pointer1".to_string(),
            InputKind::Mouse,
            taken,
            false,
            SeccompAction::Allow,
            EventFd::new(EFD_NONBLOCK).unwrap(),
            None,
        )
        .err();
        assert!(
            matches!(&error, Some(Error::Bind(_, e)) if e.kind() == ErrorKind::AddrInUse),
            "{error:?}"
        );
    }
    // The first device still has its socket.
    sender.send_to(&[0; 8], &path).unwrap();
    assert_eq!(input.socket.recv(&mut buf).unwrap(), 8);
    assert!(file.exists());
}

#[test]
fn the_guest_selects_through_the_config_space() {
    let dir = socket_dir();
    let mut input = device(&dir.as_path().join("s"), InputKind::Tablet);
    assert_eq!(input.config_size(), Some(136));

    input.write_config(0, &[CFG_EV_BITS, EV_ABS]);
    let mut header = [0u8; 3];
    input.read_config(0, &mut header);
    assert_eq!(header, [CFG_EV_BITS, EV_ABS, 1]);
    let mut bitmap = [0u8; 1];
    input.read_config(8, &mut bitmap);
    assert_eq!(bitmap, [0b11]);

    // One byte at a time, as Linux writes them.
    input.write_config(0, &[CFG_ID_NAME]);
    input.write_config(1, &[0]);
    let mut size = [0u8; 1];
    input.read_config(2, &mut size);
    assert_eq!(size, [13]);
    let mut name = [0u8; 13];
    input.read_config(8, &mut name);
    assert_eq!(&name, b"Virtio Tablet");

    // The configuration space is otherwise read-only.
    input.write_config(2, &[0xff]);
    input.write_config(8, &[0xff; 4]);
    input.read_config(2, &mut size);
    assert_eq!(size, [13]);
    let state = input.state();
    assert_eq!((state.select, state.subsel), (CFG_ID_NAME, 0));
}

struct CountingInterrupt(Mutex<Vec<VirtioInterruptType>>);

impl VirtioInterrupt for CountingInterrupt {
    fn trigger(&self, int_type: VirtioInterruptType) -> io::Result<()> {
        self.0.lock().unwrap().push(int_type);
        Ok(())
    }
    fn set_notifier(
        &self,
        _int_type: u32,
        _notifier: Option<EventFd>,
        _vm: &dyn hypervisor::Vm,
    ) -> io::Result<()> {
        Ok(())
    }
}

const BUFFERS: u64 = 0x10_0000;

/// Offers the guest's event buffers `first..first + count` (8 bytes each).
fn offer(queue: &GuestQ<'_, GuestMemory>, first: u16, count: u16) {
    for i in first..first + count {
        queue.dtable[usize::from(i)].set(
            BUFFERS + u64::from(i) * 8,
            8,
            VRING_DESC_F_WRITE as u16,
            0,
        );
        queue.avail.ring[usize::from(i)].set(i);
    }
    queue.avail.idx.set(first + count);
}

fn event(code: u16, value: u32) -> [u8; 8] {
    let mut event = [0u8; 8];
    event[..2].copy_from_slice(&u16::from(EV_ABS).to_le_bytes());
    event[2..4].copy_from_slice(&code.to_le_bytes());
    event[4..].copy_from_slice(&value.to_le_bytes());
    event
}

#[test]
fn events_reach_the_event_queue_while_the_guest_has_buffers() {
    let mem = GuestMemory::from_ranges(&[(GuestAddress(0), 4 << 20)]).unwrap();
    let guest = GuestQ::new(GuestAddress(0), &mem, 8);
    let dir = socket_dir();
    let path = dir.as_path().join("s");
    let input = device(&path, InputKind::Tablet);
    let interrupt = Arc::new(CountingInterrupt(Mutex::new(Vec::new())));
    let kill_evt = EventFd::new(EFD_NONBLOCK).unwrap();
    let pause_evt = EventFd::new(EFD_NONBLOCK).unwrap();
    let mut handler = InputEpollHandler {
        mem: GuestMemoryAtomic::new(mem.clone()),
        event_queue: guest.create_queue(),
        event_queue_evt: EventFd::new(EFD_NONBLOCK).unwrap(),
        status_queue: None,
        socket: input.socket.try_clone().unwrap(),
        socket_watched: false,
        pending: VecDeque::new(),
        interrupt_cb: Arc::clone(&interrupt) as Arc<dyn VirtioInterrupt>,
        kill_evt: kill_evt.try_clone().unwrap(),
        pause_evt: pause_evt.try_clone().unwrap(),
        access_platform: None,
    };
    let mut helper = EpollHelper::new(&kill_evt, &pause_evt).unwrap();
    helper
        .add_event(handler.socket.as_raw_fd(), SOCKET_EVENT)
        .unwrap();
    handler.socket_watched = true;

    let sender = UnixDatagram::unbound().unwrap();
    let send = |events: &[[u8; 8]]| {
        let datagram: Vec<u8> = events.iter().flatten().copied().collect();
        sender.send_to(&datagram, &path).unwrap();
    };
    // The used ring's element `i`: the head index and the length written.
    let used = |i: usize| {
        let mut elem = [0u8; 8];
        mem.read_slice(&mut elem, guest.used.ring[i].location)
            .unwrap();
        (
            u32::from_le_bytes(elem[..4].try_into().unwrap()),
            u32::from_le_bytes(elem[4..].try_into().unwrap()),
        )
    };
    let written = |i: u64| {
        let mut buf = [0u8; 8];
        mem.read_slice(&mut buf, GuestAddress(BUFFERS + i * 8))
            .unwrap();
        buf
    };

    // One buffer, a datagram of three events: one reaches the guest, the
    // rest wait, and the socket is no longer watched.
    offer(&guest, 0, 1);
    let events = [event(0, 100), event(1, 200), [0; 8]];
    send(&events);
    send(&[event(0, 300)]);
    // Not whole events: dropped.
    sender.send_to(&[1, 2, 3], &path).unwrap();
    send(&[event(1, 7)]);
    handler.pump(&mut helper).unwrap();
    assert_eq!(guest.used.idx.get(), 1);
    assert_eq!(used(0), (0, 8));
    assert_eq!(written(0), events[0]);
    assert_eq!(handler.pending.len(), 2);
    assert!(!handler.socket_watched);
    let triggers = interrupt.0.lock().unwrap().len();
    assert_eq!(triggers, 1);
    assert!(matches!(
        interrupt.0.lock().unwrap()[0],
        VirtioInterruptType::Queue(EVENT_QUEUE)
    ));

    // More buffers: the waiting events, then the next datagrams.
    offer(&guest, 1, 7);
    handler.pump(&mut helper).unwrap();
    assert_eq!(guest.used.idx.get(), 5);
    assert_eq!(written(1), events[1]);
    assert_eq!(written(2), events[2]);
    assert_eq!(written(3), event(0, 300));
    assert_eq!(written(4), event(1, 7));
    assert_eq!(used(4), (4, 8));
    assert_eq!(interrupt.0.lock().unwrap().len(), 2);
    assert!(handler.pending.is_empty());
    assert!(handler.socket_watched);
}

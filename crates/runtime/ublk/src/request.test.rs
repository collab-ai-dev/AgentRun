use parking_lot::Mutex;

use agentrun_ublk_sys::UblkIoDescriptor;
use agentrun_ublk_sys::abi::{UBLK_IO_F_FUA, UBLK_IO_OP_REPORT_ZONES};

use super::*;

fn desc(op: u8, start_sector: u64, nr_sectors: u32) -> UblkIoDescriptor {
    UblkIoDescriptor {
        op_flags: u32::from(op),
        nr_sectors,
        start_sector,
        addr: 0,
    }
}

const SIZE: u64 = 1 << 20;
const MAX_IO: u32 = 256 << 10;

#[test]
fn a_descriptor_maps_to_a_request() {
    let r = map_request(3, &desc(UBLK_IO_OP_READ, 8, 16), SIZE, MAX_IO).unwrap();
    assert_eq!(
        r,
        IoRequest {
            tag: 3,
            op: IoOp::Read,
            offset: 4096,
            length: 8192,
            fua: false,
        }
    );
    let mut write = desc(UBLK_IO_OP_WRITE, 0, 8);
    write.op_flags |= UBLK_IO_F_FUA;
    assert!(map_request(0, &write, SIZE, MAX_IO).unwrap().fua);
    let flush = map_request(0, &desc(UBLK_IO_OP_FLUSH, 0, 0), SIZE, MAX_IO).unwrap();
    assert_eq!(flush.op, IoOp::Flush);
    // The block layer leaves a flush's sector unset, all ones: it names no range.
    let unset = map_request(0, &desc(UBLK_IO_OP_FLUSH, u64::MAX, 0), SIZE, MAX_IO).unwrap();
    assert_eq!((unset.op, unset.offset, unset.length), (IoOp::Flush, 0, 0));
}

#[test]
fn a_request_out_of_bounds_is_refused() {
    let past = desc(UBLK_IO_OP_READ, SIZE / 512 - 1, 2);
    assert_eq!(map_request(0, &past, SIZE, MAX_IO), Err(errno::EINVAL));
    let large = desc(UBLK_IO_OP_READ, 0, 513);
    assert_eq!(map_request(0, &large, SIZE, MAX_IO), Err(errno::EINVAL));
    let huge = desc(UBLK_IO_OP_READ, u64::MAX / 256, 1);
    assert_eq!(map_request(0, &huge, SIZE, MAX_IO), Err(errno::EINVAL));
    let zones = desc(UBLK_IO_OP_REPORT_ZONES, 0, 1);
    assert_eq!(map_request(0, &zones, SIZE, MAX_IO), Err(errno::EOPNOTSUPP));
}

fn bytes() -> Vec<u8> {
    (0..SIZE).map(|i| (i % 251) as u8).collect()
}

#[test]
fn a_read_is_served_from_its_source() {
    let slot = BackendSlot::bound(Box::new(SourceBacking::new(bytes())));
    let request = map_request(0, &desc(UBLK_IO_OP_READ, 1, 2), SIZE, MAX_IO).unwrap();
    let mut buf = Vec::new();
    let answer = serve(&slot, &request, &mut buf);
    assert_eq!(answer, Answer::Done { bytes: 1024 });
    assert_eq!(answer.result(), 1024);
    assert_eq!(&buf[..1024], &bytes()[512..1536]);
}

#[test]
fn a_read_only_backing_refuses_writes_and_discards() {
    let slot = BackendSlot::bound(Box::new(SourceBacking::new(bytes())));
    let write = map_request(0, &desc(UBLK_IO_OP_WRITE, 0, 1), SIZE, MAX_IO).unwrap();
    let mut buf = vec![0u8; 512];
    assert_eq!(serve(&slot, &write, &mut buf).result(), -errno::EIO);
    let discard = map_request(0, &desc(UBLK_IO_OP_DISCARD, 0, 1), SIZE, MAX_IO).unwrap();
    assert_eq!(
        serve(&slot, &discard, &mut buf).result(),
        -errno::EOPNOTSUPP
    );
    let flush = map_request(0, &desc(UBLK_IO_OP_FLUSH, 0, 0), SIZE, MAX_IO).unwrap();
    assert_eq!(serve(&slot, &flush, &mut buf), Answer::Done { bytes: 0 });
}

#[test]
fn a_fenced_device_answers_errors() {
    let slot = BackendSlot::bound(Box::new(SourceBacking::new(bytes())));
    slot.fence();
    assert!(slot.is_fenced());
    let read = map_request(0, &desc(UBLK_IO_OP_READ, 0, 1), SIZE, MAX_IO).unwrap();
    assert_eq!(
        serve(&slot, &read, &mut Vec::new()),
        Answer::Failed { errno: errno::EIO }
    );
    slot.bind(Box::new(SourceBacking::new(bytes())));
    assert_eq!(
        serve(&slot, &read, &mut Vec::new()),
        Answer::Done { bytes: 512 }
    );
}

#[derive(Default)]
struct Writable {
    data: Mutex<Vec<u8>>,
    flushes: Mutex<u32>,
}

impl BlockBacking for Writable {
    fn size(&self) -> u64 {
        SIZE
    }

    fn read_at(&self, offset: u64, buf: &mut [u8]) -> Result<(), BoxError> {
        let data = self.data.lock();
        let at = offset as usize;
        buf.copy_from_slice(&data[at..at + buf.len()]);
        Ok(())
    }

    fn write_at(&self, offset: u64, data: &[u8]) -> Result<(), BoxError> {
        let mut held = self.data.lock();
        let at = offset as usize;
        held[at..at + data.len()].copy_from_slice(data);
        Ok(())
    }

    fn flush(&self) -> Result<(), BoxError> {
        *self.flushes.lock() += 1;
        Ok(())
    }
}

#[test]
fn a_write_with_fua_flushes() {
    let backing = Writable {
        data: Mutex::new(vec![0; SIZE as usize]),
        ..Writable::default()
    };
    let slot = BackendSlot::bound(Box::new(backing));
    let mut write = desc(UBLK_IO_OP_WRITE, 2, 1);
    write.op_flags |= UBLK_IO_F_FUA;
    let request = map_request(0, &write, SIZE, MAX_IO).unwrap();
    let mut buf = vec![7u8; 512];
    assert_eq!(
        serve(&slot, &request, &mut buf),
        Answer::Done { bytes: 512 }
    );
    let read = map_request(0, &desc(UBLK_IO_OP_READ, 2, 1), SIZE, MAX_IO).unwrap();
    let mut out = Vec::new();
    serve(&slot, &read, &mut out);
    assert!(out[..512].iter().all(|&b| b == 7));
}

struct Panics;

impl BlockBacking for Panics {
    fn size(&self) -> u64 {
        SIZE
    }

    fn read_at(&self, _: u64, _: &mut [u8]) -> Result<(), BoxError> {
        panic!("a backing that panics");
    }
}

#[test]
fn a_panicking_read_is_answered_eio() {
    let slot = BackendSlot::bound(Box::new(Panics));
    let read = map_request(0, &desc(UBLK_IO_OP_READ, 0, 1), SIZE, MAX_IO).unwrap();
    let answer = serve(&slot, &read, &mut Vec::new());
    assert_eq!(answer, Answer::Panicked);
    assert_eq!(answer.result(), -errno::EIO);
}

#[test]
fn a_read_of_more_than_half_the_largest_transfer_is_large() {
    let max = 256 << 10;
    assert!(!is_large_read(&desc(UBLK_IO_OP_READ, 0, 256), max));
    assert!(is_large_read(&desc(UBLK_IO_OP_READ, 0, 257), max));
    assert!(is_large_read(&desc(UBLK_IO_OP_READ, 0, 512), max));
    assert!(!is_large_read(&desc(UBLK_IO_OP_WRITE, 0, 512), max));
}

#[test]
fn large_last_keeps_each_group_of_a_queue_in_its_order() {
    let mut items = vec![
        (7, 1, true),
        (7, 2, false),
        (7, 3, true),
        (7, 4, false),
        (7, 5, false),
    ];
    let order = |items: &[(u32, i32, bool)]| items.iter().map(|(_, n, _)| *n).collect::<Vec<_>>();
    large_last(&mut items, |item| item.0, |item| item.2);
    assert_eq!(order(&items), vec![2, 4, 5, 1, 3]);
    // Another queue's reads keep their places: its large read, which may be a guest's fault of
    // an image, waits for no small read of the first.
    let mut items = vec![
        (7, 1, true),
        (3, 2, true),
        (7, 3, false),
        (3, 4, false),
        (9, 5, true),
        (7, 6, false),
    ];
    large_last(&mut items, |item| item.0, |item| item.2);
    assert_eq!(order(&items), vec![3, 4, 6, 2, 5, 1]);
}

#[test]
fn a_hand_off_answers_once_finished_dropped_or_inspected() {
    let answers = std::sync::Arc::new(Mutex::new(Vec::new()));
    let noted = std::sync::Arc::clone(&answers);
    let done = Detached::new(move |buf, read| noted.lock().push((buf.len(), read.is_ok())));
    let seen = std::sync::Arc::new(Mutex::new(None));
    let looked = std::sync::Arc::clone(&seen);
    let done = done.inspect(move |read| *looked.lock() = Some(read.is_ok()));
    let buf = done.buffer(512);
    done.finish(buf, Ok(()));
    assert_eq!(*answers.lock(), vec![(512, true)]);
    assert_eq!(*seen.lock(), Some(true));

    let noted = std::sync::Arc::clone(&answers);
    drop(Detached::new(move |buf, read| {
        noted.lock().push((buf.len(), read.is_ok()))
    }));
    assert_eq!(answers.lock().last(), Some(&(0, false)));
}

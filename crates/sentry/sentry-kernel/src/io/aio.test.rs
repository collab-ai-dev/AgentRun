use super::*;
use crate::fs::FileKind;
use crate::io::file::{O_PATH, O_RDONLY, O_RDWR, O_WRONLY};
use crate::testhost::io::{
    Object, call, file_bytes, install_real, io_world, object, peek, poke, regular_file,
};

const CTXP: u64 = 0x10_0000;
const LIST: u64 = 0x11_0000;
const IOCBS: u64 = 0x12_0000;
const BUFS: u64 = 0x20_0000;
const EVENTS: u64 = 0x30_0000;

fn setup(ctx: &mut ThreadContext, nr: u32) -> u64 {
    poke(ctx, CTXP, &0u64.to_ne_bytes());
    call(ctx, nr::IO_SETUP, &[u64::from(nr), CTXP]).unwrap_or_else(|e| panic!("io_setup: {e}"));
    let b = peek(ctx, CTXP, 8);
    u64::from_ne_bytes(b.try_into().unwrap_or([0; 8]))
}

/// The 64 bytes of a request.
fn iocb(data: u64, opcode: u16, fd: i32, buf: u64, nbytes: u64, offset: i64) -> [u8; 64] {
    let mut b = [0u8; 64];
    b[..8].copy_from_slice(&data.to_ne_bytes());
    b[8..12].copy_from_slice(&0xdead_beefu32.to_ne_bytes());
    b[16..18].copy_from_slice(&opcode.to_ne_bytes());
    b[20..24].copy_from_slice(&(fd as u32).to_ne_bytes());
    b[24..32].copy_from_slice(&buf.to_ne_bytes());
    b[32..40].copy_from_slice(&nbytes.to_ne_bytes());
    b[40..48].copy_from_slice(&offset.to_ne_bytes());
    b
}

/// Writes requests and their pointer list; answers the list's address.
fn requests(ctx: &ThreadContext, all: &[[u8; 64]]) -> u64 {
    for (i, r) in all.iter().enumerate() {
        let at = IOCBS + (i as u64) * 64;
        poke(ctx, at, r);
        poke(ctx, LIST + (i as u64) * 8, &at.to_ne_bytes());
    }
    LIST
}

fn events(ctx: &ThreadContext, n: usize) -> Vec<Event> {
    let b = peek(ctx, EVENTS, n * EVENT_SIZE);
    b.chunks_exact(EVENT_SIZE)
        .map(|e| {
            let w = |i: usize| u64::from_ne_bytes(e[i..i + 8].try_into().unwrap_or([0; 8]));
            Event {
                data: w(0),
                obj: w(8),
                res: w(16) as i64,
            }
        })
        .collect()
}

fn zero_timeout(ctx: &ThreadContext) -> u64 {
    const TS: u64 = 0x40_0000;
    poke(ctx, TS, &[0u8; 16]);
    TS
}

#[test]
fn setup_checks_in_order_and_holds_the_sum_of_capacities() {
    let (_world, mut ctx) = io_world();
    // A context number already at ctxp, or no capacity: EINVAL.
    poke(&ctx, CTXP, &7u64.to_ne_bytes());
    assert_eq!(call(&mut ctx, nr::IO_SETUP, &[1, CTXP]), Err(Errno::EINVAL));
    poke(&ctx, CTXP, &0u64.to_ne_bytes());
    assert_eq!(call(&mut ctx, nr::IO_SETUP, &[0, CTXP]), Err(Errno::EINVAL));
    // The count is 32 bits: the high half is not read.
    assert_eq!(
        call(&mut ctx, nr::IO_SETUP, &[1 << 32, CTXP]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::IO_SETUP, &[4_194_305, CTXP]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::IO_SETUP, &[65_537, CTXP]),
        Err(Errno::EAGAIN)
    );
    // ctxp unreadable.
    let top = agentrun_aspace_sys::abi::USER_TOP;
    assert_eq!(call(&mut ctx, nr::IO_SETUP, &[1, top]), Err(Errno::EFAULT));
    // A context is a read-only page of the address map.
    let id = setup(&mut ctx, 60_000);
    assert_ne!(id, 0);
    {
        let map = ctx.process.mm.map.get();
        let m = map.lock();
        let r = m.find(id).unwrap_or_else(|| panic!("no page at {id:#x}"));
        assert_eq!((r.start, r.end, r.prot), (id, id + 4096, PROT_READ));
        assert!(m.aio.contains_key(&id));
    }
    // The sum of every context's capacity stays within 65,536.
    poke(&ctx, CTXP, &0u64.to_ne_bytes());
    assert_eq!(
        call(&mut ctx, nr::IO_SETUP, &[6_000, CTXP]),
        Err(Errno::EAGAIN)
    );
    let small = setup(&mut ctx, 5_536);
    assert_ne!(small, id);
    // io_destroy gives the capacity back.
    assert_eq!(call(&mut ctx, nr::IO_DESTROY, &[id]), Ok(0));
    assert_eq!(call(&mut ctx, nr::IO_DESTROY, &[id]), Err(Errno::EINVAL));
    assert!(ctx.process.mm.map.get().lock().find(id).is_none());
    let again = setup(&mut ctx, 60_000);
    assert_ne!(again, 0);
    assert_eq!(call(&mut ctx, nr::IO_DESTROY, &[again]), Ok(0));
    assert_eq!(ctx.kernel.io.aio.0.load(Ordering::SeqCst), 5_536);
}

#[test]
fn a_read_request_completes_inside_submit() {
    let (_world, mut ctx) = io_world();
    let id = setup(&mut ctx, 8);
    let f = install_real(
        &mut ctx,
        regular_file(b"hello world"),
        FileKind::Regular,
        O_RDWR,
    );
    let list = requests(
        &ctx,
        &[
            iocb(11, IOCB_CMD_PREAD, f, BUFS, 5, 6),
            iocb(12, IOCB_CMD_PWRITE, f, BUFS + 100, 3, 0),
        ],
    );
    poke(&ctx, BUFS + 100, b"HEY");
    assert_eq!(call(&mut ctx, nr::IO_SUBMIT, &[id, 2, list]), Ok(2));
    assert_eq!(peek(&ctx, BUFS, 5), b"world");
    let raw = lookup_fd(&mut ctx, f).unwrap().raw().unwrap();
    assert_eq!(file_bytes(raw), b"HEYlo world");
    // The key of each request is written 0.
    assert_eq!(peek(&ctx, IOCBS + 8, 4), [0u8; 4]);
    // Both events wait; at most `nr` are taken, oldest first.
    let ts = zero_timeout(&ctx);
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 0, 1, EVENTS, ts]),
        Ok(1)
    );
    assert_eq!(
        events(&ctx, 1),
        [Event {
            data: 11,
            obj: IOCBS,
            res: 5
        }]
    );
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 1, 4, EVENTS, ts]),
        Ok(1)
    );
    assert_eq!(
        events(&ctx, 1),
        [Event {
            data: 12,
            obj: IOCBS + 64,
            res: 3
        }]
    );
    // None left: one look answers 0.
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 0, 4, EVENTS, ts]),
        Ok(0)
    );
}

#[test]
fn a_failed_io_is_the_events_result_and_a_failed_check_the_calls() {
    let (_world, mut ctx) = io_world();
    let id = setup(&mut ctx, 8);
    let ro = install_real(&mut ctx, regular_file(b"abc"), FileKind::Regular, O_RDONLY);
    let wo = install_real(&mut ctx, regular_file(b"abc"), FileKind::Regular, O_WRONLY);
    // The access mode is the call's EBADF: no event.
    let list = requests(&ctx, &[iocb(1, IOCB_CMD_PREAD, wo, BUFS, 3, 0)]);
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]),
        Err(Errno::EBADF)
    );
    // The first request passes, the second fails its check: the count done.
    let list = requests(
        &ctx,
        &[
            iocb(1, IOCB_CMD_PREAD, ro, BUFS, 3, 0),
            iocb(2, IOCB_CMD_PREAD, ro, BUFS, 3, -1),
        ],
    );
    assert_eq!(call(&mut ctx, nr::IO_SUBMIT, &[id, 2, list]), Ok(1));
    let ts = zero_timeout(&ctx);
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 0, 8, EVENTS, ts]),
        Ok(1)
    );
    // POLL, NOOP and unknown codes; the reserved field; a negative size.
    for code in [5u16, 6, 4, 99] {
        let list = requests(&ctx, &[iocb(1, code, ro, BUFS, 0, 0)]);
        assert_eq!(
            call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]),
            Err(Errno::EINVAL)
        );
    }
    let mut r = iocb(1, IOCB_CMD_PREAD, ro, BUFS, 3, 0);
    r[48] = 1;
    let list = requests(&ctx, &[r]);
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]),
        Err(Errno::EINVAL)
    );
    let list = requests(&ctx, &[iocb(1, IOCB_CMD_PREAD, ro, BUFS, u64::MAX, 0)]);
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]),
        Err(Errno::EINVAL)
    );
    // A flag past the three `RWF_` ones.
    let mut r = iocb(1, IOCB_CMD_PREAD, ro, BUFS, 3, 0);
    r[12..16].copy_from_slice(&8u32.to_ne_bytes());
    let list = requests(&ctx, &[r]);
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]),
        Err(Errno::EOPNOTSUPP)
    );
    // A bad descriptor, an O_PATH one.
    let list = requests(&ctx, &[iocb(1, IOCB_CMD_PREAD, 999, BUFS, 3, 0)]);
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]),
        Err(Errno::EBADF)
    );
    let p = install_real(&mut ctx, regular_file(b""), FileKind::Regular, O_PATH);
    let list = requests(&ctx, &[iocb(1, IOCB_CMD_PREAD, p, BUFS, 3, 0)]);
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]),
        Err(Errno::EBADF)
    );
    // The buffer past user space.
    let top = agentrun_aspace_sys::abi::USER_TOP;
    let list = requests(&ctx, &[iocb(1, IOCB_CMD_PREAD, ro, top, 3, 0)]);
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]),
        Err(Errno::EFAULT)
    );
    // The list itself, a negative count, an unknown context.
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id, 1, top]),
        Err(Errno::EFAULT)
    );
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id, u64::MAX, list]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id + 4096, 1, list]),
        Err(Errno::EINVAL)
    );
    // Nothing failed took a place.
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 0, 8, EVENTS, ts]),
        Ok(0)
    );
}

#[test]
fn a_full_context_answers_eagain_and_the_count_is_cut_to_the_capacity() {
    let (_world, mut ctx) = io_world();
    let id = setup(&mut ctx, 2);
    let f = install_real(&mut ctx, regular_file(b"abc"), FileKind::Regular, O_RDWR);
    let list = requests(
        &ctx,
        &[
            iocb(1, IOCB_CMD_PREAD, f, BUFS, 1, 0),
            iocb(2, IOCB_CMD_PREAD, f, BUFS, 1, 1),
            iocb(3, IOCB_CMD_PREAD, f, BUFS, 1, 2),
        ],
    );
    // Three asked of a capacity of two: cut to two.
    assert_eq!(call(&mut ctx, nr::IO_SUBMIT, &[id, 3, list]), Ok(2));
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]),
        Err(Errno::EAGAIN)
    );
    let ts = zero_timeout(&ctx);
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 0, 1, EVENTS, ts]),
        Ok(1)
    );
    assert_eq!(call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]), Ok(1));
}

#[test]
fn a_vectored_request_and_an_eventfd_signal() {
    let (_world, mut ctx) = io_world();
    let id = setup(&mut ctx, 4);
    let f = install_real(
        &mut ctx,
        regular_file(b"0123456789"),
        FileKind::Regular,
        O_RDWR,
    );
    let efd = call(&mut ctx, nr::EVENTFD2, &[0, 0]).unwrap() as i32;
    // Two vectors of 3 and 2 bytes.
    const IOV: u64 = 0x50_0000;
    let mut v = Vec::new();
    v.extend_from_slice(&BUFS.to_ne_bytes());
    v.extend_from_slice(&3u64.to_ne_bytes());
    v.extend_from_slice(&(BUFS + 10).to_ne_bytes());
    v.extend_from_slice(&2u64.to_ne_bytes());
    poke(&ctx, IOV, &v);
    let mut r = iocb(9, IOCB_CMD_PREADV, f, IOV, 2, 4);
    r[56..60].copy_from_slice(&IOCB_FLAG_RESFD.to_ne_bytes());
    r[60..64].copy_from_slice(&(efd as u32).to_ne_bytes());
    let list = requests(&ctx, &[r]);
    assert_eq!(call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]), Ok(1));
    assert_eq!(peek(&ctx, BUFS, 3), b"456");
    assert_eq!(peek(&ctx, BUFS + 10, 2), b"78");
    let raw = lookup_fd(&mut ctx, efd).unwrap().raw().unwrap();
    match object(raw) {
        Some(Object::Counter(c)) => assert_eq!(c.lock().unwrap().count, 1),
        other => panic!("no eventfd: {other:?}"),
    }
    // A resfd that is no eventfd.
    let mut r = iocb(9, IOCB_CMD_PREAD, f, BUFS, 1, 0);
    r[56..60].copy_from_slice(&IOCB_FLAG_RESFD.to_ne_bytes());
    r[60..64].copy_from_slice(&(f as u32).to_ne_bytes());
    let list = requests(&ctx, &[r]);
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]),
        Err(Errno::EINVAL)
    );
    r[60..64].copy_from_slice(&999u32.to_ne_bytes());
    let list = requests(&ctx, &[r]);
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]),
        Err(Errno::EBADF)
    );
}

#[test]
fn sync_requests_take_no_buffer() {
    let (_world, mut ctx) = io_world();
    let id = setup(&mut ctx, 4);
    let f = install_real(&mut ctx, regular_file(b"abc"), FileKind::Regular, O_RDWR);
    let list = requests(&ctx, &[iocb(1, IOCB_CMD_FSYNC, f, BUFS, 0, 0)]);
    assert_eq!(
        call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]),
        Err(Errno::EINVAL)
    );
    let list = requests(
        &ctx,
        &[
            iocb(1, IOCB_CMD_FSYNC, f, 0, 0, 0),
            iocb(2, IOCB_CMD_FDSYNC, f, 0, 0, 0),
        ],
    );
    assert_eq!(call(&mut ctx, nr::IO_SUBMIT, &[id, 2, list]), Ok(2));
    let ts = zero_timeout(&ctx);
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 2, 2, EVENTS, ts]),
        Ok(2)
    );
    assert!(events(&ctx, 2).iter().all(|e| e.res == 0));
}

#[test]
fn an_io_priority_is_checked_as_ioprio_set_checks_it() {
    let (_world, ctx) = io_world();
    // Root holds the capability for the real-time class.
    assert_eq!(check_ioprio(&ctx, 1 << 13), Ok(()));
    assert_eq!(check_ioprio(&ctx, (2 << 13) | 7), Ok(()));
    assert_eq!(check_ioprio(&ctx, 3 << 13), Ok(()));
    assert_eq!(check_ioprio(&ctx, 0), Ok(()));
    assert_eq!(check_ioprio(&ctx, 1), Err(Errno::EINVAL));
    assert_eq!(check_ioprio(&ctx, 4 << 13), Err(Errno::EINVAL));
    assert_eq!(check_ioprio(&ctx, -1), Err(Errno::EINVAL));
}

#[test]
fn getevents_checks_and_gives_events_back_on_a_fault() {
    let (world, mut ctx) = io_world();
    let id = setup(&mut ctx, 4);
    let ts = zero_timeout(&ctx);
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 2, 1, EVENTS, ts]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, u64::MAX, 1, EVENTS, ts]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[7, 0, 1, EVENTS, ts]),
        Err(Errno::EINVAL)
    );
    // A bad timespec.
    const BAD: u64 = 0x41_0000;
    let mut b = [0u8; 16];
    b[8..].copy_from_slice(&1_000_000_000i64.to_ne_bytes());
    poke(&ctx, BAD, &b);
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 0, 1, EVENTS, BAD]),
        Err(Errno::EINVAL)
    );
    let f = install_real(&mut ctx, regular_file(b"abc"), FileKind::Regular, O_RDWR);
    let list = requests(&ctx, &[iocb(5, IOCB_CMD_PREAD, f, BUFS, 1, 0)]);
    assert_eq!(call(&mut ctx, nr::IO_SUBMIT, &[id, 1, list]), Ok(1));
    let space = world.space_of(&ctx);
    space.fault_at(EVENTS + 8);
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 1, 1, EVENTS, ts]),
        Err(Errno::EFAULT)
    );
    const GOOD: u64 = 0x31_0000;
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 1, 1, GOOD, ts]),
        Ok(1)
    );
    assert_eq!(peek(&ctx, GOOD, 8), 5u64.to_ne_bytes());
}

#[test]
fn a_wait_ends_at_its_deadline_with_no_event() {
    let (_world, mut ctx) = io_world();
    let id = setup(&mut ctx, 4);
    const TS: u64 = 0x42_0000;
    let mut b = [0u8; 16];
    b[8..].copy_from_slice(&2_000_000i64.to_ne_bytes());
    poke(&ctx, TS, &b);
    let start = std::time::Instant::now();
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 1, 1, EVENTS, TS]),
        Ok(0)
    );
    assert!(start.elapsed() >= std::time::Duration::from_millis(2));
    // A thread interrupted with no event: EINTR, and io_pgetevents ERESTARTNOHAND.
    ctx.thread.interrupted.store(true, Ordering::SeqCst);
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 1, 1, EVENTS, 0]),
        Err(Errno::EINTR)
    );
    assert_eq!(
        call(&mut ctx, nr::IO_PGETEVENTS, &[id, 1, 1, EVENTS, 0, 0]),
        Err(Errno::ERESTARTNOHAND)
    );
    ctx.thread.interrupted.store(false, Ordering::SeqCst);
    // A context that a destroy ended answers EINVAL to its lookup.
    assert_eq!(call(&mut ctx, nr::IO_DESTROY, &[id]), Ok(0));
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 1, 1, EVENTS, TS]),
        Err(Errno::EINVAL)
    );
}

#[test]
fn pgetevents_reads_its_signal_argument_first() {
    let (_world, mut ctx) = io_world();
    let id = setup(&mut ctx, 4);
    let ts = zero_timeout(&ctx);
    let top = agentrun_aspace_sys::abi::USER_TOP;
    // The signal argument faults before the counts are checked.
    assert_eq!(
        call(&mut ctx, nr::IO_PGETEVENTS, &[id, 2, 1, EVENTS, ts, top]),
        Err(Errno::EFAULT)
    );
    assert_eq!(
        call(
            &mut ctx,
            nr::IO_PGETEVENTS,
            &[id, 0, 1, EVENTS, ts, u64::MAX - 4]
        ),
        Err(Errno::EFAULT)
    );
    const SIG: u64 = 0x43_0000;
    const SET: u64 = 0x44_0000;
    poke(&ctx, SET, &0u64.to_ne_bytes());
    // A size other than 8, after the checks of io_getevents.
    let mut s = Vec::new();
    s.extend_from_slice(&SET.to_ne_bytes());
    s.extend_from_slice(&16u64.to_ne_bytes());
    poke(&ctx, SIG, &s);
    assert_eq!(
        call(&mut ctx, nr::IO_PGETEVENTS, &[id, 2, 1, EVENTS, ts, SIG]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::IO_PGETEVENTS, &[id, 0, 1, EVENTS, ts, SIG]),
        Err(Errno::EINVAL)
    );
    // A null set swaps nothing, whatever its size.
    poke(&ctx, SIG, &0u64.to_ne_bytes());
    assert_eq!(
        call(&mut ctx, nr::IO_PGETEVENTS, &[id, 0, 1, EVENTS, ts, SIG]),
        Ok(0)
    );
    poke(&ctx, SIG, &SET.to_ne_bytes());
    poke(&ctx, SIG + 8, &8u64.to_ne_bytes());
    assert_eq!(
        call(&mut ctx, nr::IO_PGETEVENTS, &[id, 0, 1, EVENTS, ts, SIG]),
        Ok(0)
    );
}

#[test]
fn cancel_finds_nothing_in_flight() {
    let (_world, mut ctx) = io_world();
    let id = setup(&mut ctx, 4);
    const KEYED: u64 = 0x45_0000;
    poke(&ctx, KEYED, &[0u8; 64]);
    assert_eq!(
        call(&mut ctx, nr::IO_CANCEL, &[id, KEYED, EVENTS]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::IO_CANCEL, &[id, u64::MAX - 4, EVENTS]),
        Err(Errno::EFAULT)
    );
    // The key is read before the context is looked up.
    poke(&ctx, KEYED + 8, &1u32.to_ne_bytes());
    assert_eq!(
        call(&mut ctx, nr::IO_CANCEL, &[7, KEYED, EVENTS]),
        Err(Errno::EINVAL)
    );
    let top = agentrun_aspace_sys::abi::USER_TOP;
    assert_eq!(
        call(&mut ctx, nr::IO_CANCEL, &[7, top, EVENTS]),
        Err(Errno::EFAULT)
    );
}

#[test]
fn the_context_lives_with_its_page() {
    let (_world, mut ctx) = io_world();
    let id = setup(&mut ctx, 4);
    // mremap may not grow the page; a move takes the context along.
    assert_eq!(
        call(&mut ctx, nr::MREMAP, &[id, 4096, 8192, 1, 0]),
        Err(Errno::EFAULT)
    );
    const DEST: u64 = 0x6000_0000;
    assert_eq!(
        call(&mut ctx, nr::MREMAP, &[id, 4096, 4096, 3, DEST]),
        Ok(DEST)
    );
    let ts = zero_timeout(&ctx);
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[id, 0, 1, EVENTS, ts]),
        Err(Errno::EINVAL)
    );
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[DEST, 0, 1, EVENTS, ts]),
        Ok(0)
    );
    // A fork's child has no context.
    let child = ctx.process.mm.map.get().lock().fork_copy();
    assert!(child.aio.is_empty());
    // Unmapped, the page names no context; the capacity stays until the address space ends.
    assert_eq!(call(&mut ctx, nr::MUNMAP, &[DEST, 4096]), Ok(0));
    assert_eq!(
        call(&mut ctx, nr::IO_GETEVENTS, &[DEST, 0, 1, EVENTS, ts]),
        Err(Errno::EINVAL)
    );
    assert_eq!(ctx.kernel.io.aio.0.load(Ordering::SeqCst), 4);
    let old = ctx
        .process
        .mm
        .map
        .replace(Arc::new(Lock::new(AddressMap::default())));
    drop(old);
    assert_eq!(ctx.kernel.io.aio.0.load(Ordering::SeqCst), 0);
}

#[test]
fn a_fatal_signal_ends_a_list_of_requests_between_two() {
    let (_world, mut ctx) = io_world();
    let id = setup(&mut ctx, 8);
    let f = install_real(
        &mut ctx,
        regular_file(b"hello world"),
        FileKind::Regular,
        O_RDWR,
    );
    let list = requests(
        &ctx,
        &[
            iocb(1, IOCB_CMD_PWRITE, f, BUFS, 1, 0),
            iocb(2, IOCB_CMD_PWRITE, f, BUFS + 1, 1, 1),
            iocb(3, IOCB_CMD_PWRITE, f, BUFS + 2, 1, 2),
        ],
    );
    poke(&ctx, BUFS, b"XYZ");
    let _ = ctx.process.signals.pending.push(
        crate::signals::SigInfo::kernel(crate::signals::SIGKILL),
        u64::MAX,
        false,
    );
    // The first request always runs; the signal ends the list after it.
    assert_eq!(call(&mut ctx, nr::IO_SUBMIT, &[id, 3, list]), Ok(1));
    let raw = lookup_fd(&mut ctx, f).unwrap().raw().unwrap();
    assert_eq!(file_bytes(raw), b"Xello world");
}

use std::sync::Arc;

use super::*;
use crate::context::ThreadContext;
use crate::fs::{FileId, FileKind, OpenFileInit};
use crate::io::fcntl::{F_GETLK, F_OFD_SETLK, F_RDLCK, F_SETLK, F_SETLKW, F_UNLCK, F_WRLCK};
use crate::io::file::{O_RDONLY, O_RDWR, install};
use crate::platform::HostFd;
use crate::sys::nr;
use crate::testhost::World;
use crate::testhost::io::{call, peek, poke, regular_file};

const ARG: u64 = 0xA0_0000;

fn req(owner: u64, start: u64, end: u64, write: Option<bool>) -> Request {
    Request {
        key: LockKey::Inode(1, 2),
        owner,
        start,
        end,
        write,
        pid: owner as i32,
        real: None,
    }
}

#[test]
fn ranges_of_two_owners_exclude_and_one_owners_join_and_split() {
    let world = World::new();
    let host = world.kernel.host();
    let t = LockTable::default();
    assert!(!t.made());
    assert_eq!(t.set(&**host, &req(1, 0, 9, Some(false))), Ok(()));
    // Readers share; a writer conflicts with any.
    assert_eq!(t.set(&**host, &req(2, 5, 14, Some(false))), Ok(()));
    assert_eq!(
        t.set(&**host, &req(3, 9, 9, Some(true))),
        Err(Refused::Busy(1))
    );
    assert_eq!(t.set(&**host, &req(3, 15, 20, Some(true))), Ok(()));
    let found = t.test(&LockKey::Inode(1, 2), 4, 0, OFFSET_MAX, false);
    assert_eq!(found.map(|r| (r.owner, r.start, r.end)), Some((3, 15, 20)));
    // Owner 1 grows by a touching range: one range; an unlock in the middle splits it.
    assert_eq!(t.set(&**host, &req(1, 10, 12, Some(false))), Ok(()));
    assert_eq!(t.held_by(1), 1);
    assert_eq!(t.set(&**host, &req(1, 4, 5, None)), Ok(()));
    assert_eq!(t.held_by(1), 2);
    // An owner's end frees every range.
    t.release_owner(&**host, 1);
    assert_eq!(t.held_by(1), 0);
    t.release_on(&**host, &LockKey::Inode(1, 2), 2);
    t.release_on(&**host, &LockKey::Inode(1, 2), 3);
    assert_eq!(t.test(&LockKey::Inode(1, 2), 9, 0, OFFSET_MAX, true), None);
}

#[test]
fn one_owner_holds_at_most_a_quarter_of_a_shard() {
    let world = World::new();
    let host = world.kernel.host();
    let t = LockTable::default();
    for i in 0..OWNER_RANGES as u64 {
        assert_eq!(t.set(&**host, &req(1, i * 2, i * 2, Some(true))), Ok(()));
    }
    assert_eq!(
        t.set(&**host, &req(1, u64::MAX / 4, u64::MAX / 4, Some(true))),
        Err(Refused::Errno(Errno::ENOLCK))
    );
    // Another owner still locks.
    assert_eq!(t.set(&**host, &req(2, 1, 1, Some(true))), Ok(()));
}

#[test]
fn a_walk_of_the_wait_graph_finds_a_deadlock() {
    let t = LockTable::default();
    assert_eq!(t.wait_for(1, 2), Ok(()));
    assert_eq!(t.wait_for(2, 3), Ok(()));
    assert_eq!(t.wait_for(3, 1), Err(Errno::EDEADLK));
    t.done_waiting(2);
    assert_eq!(t.wait_for(3, 1), Ok(()));
}

/// Installs one open file of the registry file `raw`, as an open of it would make it, with the
/// same device and inode in every process.
fn install_file(ctx: &mut ThreadContext, raw: i32, status: u32) -> i32 {
    let host = Arc::clone(ctx.kernel.host());
    let file = crate::fs::OpenFile::new(OpenFileInit {
        kind: FileKind::Regular,
        status,
        real: Some(HostFd::new(raw, host)),
        path: None,
        mount: 0,
        id: FileId {
            kind: crate::fs::types::S_IFREG,
            dev: 9,
            ino: 99,
        },
        object: None,
    });
    install(ctx, &file, false).unwrap_or_else(|e| panic!("{e}"))
}

fn flock(kind: i16, start: i64, len: i64) -> [u8; 32] {
    let mut b = [0u8; 32];
    b[0..2].copy_from_slice(&kind.to_ne_bytes());
    b[8..16].copy_from_slice(&start.to_ne_bytes());
    b[16..24].copy_from_slice(&len.to_ne_bytes());
    b
}

fn fcntl(ctx: &mut ThreadContext, fd: i32, cmd: u32, lock: [u8; 32]) -> SysResult<u64> {
    poke(ctx, ARG, &lock);
    call(ctx, nr::FCNTL, &[fd as u64, u64::from(cmd), ARG])
}

#[test]
fn posix_locks_exclude_two_processes_and_a_close_releases_them() {
    let world = World::new();
    let mut a = world.context();
    let mut b = world.context();
    let raw = regular_file(b"0123456789");
    let fa = install_file(&mut a, raw, O_RDWR);
    let fb = install_file(&mut b, regular_file(b""), O_RDWR);
    assert_eq!(fcntl(&mut a, fa, F_SETLK, flock(F_WRLCK, 2, 4)), Ok(0));
    assert_eq!(
        fcntl(&mut b, fb, F_SETLK, flock(F_RDLCK, 0, 3)),
        Err(Errno::EAGAIN)
    );
    // F_GETLK names the holder by its process ID.
    assert_eq!(fcntl(&mut b, fb, F_GETLK, flock(F_RDLCK, 0, 0)), Ok(0));
    let got = peek(&b, ARG, 32);
    assert_eq!(i16::from_ne_bytes([got[0], got[1]]), F_WRLCK);
    assert_eq!(
        i64::from_ne_bytes(got[8..16].try_into().unwrap_or([0; 8])),
        2
    );
    assert_eq!(
        i64::from_ne_bytes(got[16..24].try_into().unwrap_or([0; 8])),
        4
    );
    assert_eq!(
        i32::from_ne_bytes([got[24], got[25], got[26], got[27]]),
        a.process.id()
    );
    // The holder's own look sees nothing in its way.
    assert_eq!(fcntl(&mut a, fa, F_GETLK, flock(F_WRLCK, 0, 0)), Ok(0));
    assert_eq!(peek(&a, ARG, 2), F_UNLCK.to_ne_bytes());
    // A close of any descriptor of the file by the holder releases its locks.
    let dup = call(&mut a, nr::DUP, &[fa as u64]).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(call(&mut a, nr::CLOSE, &[dup]), Ok(0));
    assert_eq!(fcntl(&mut b, fb, F_SETLK, flock(F_WRLCK, 0, 0)), Ok(0));
    // A read lock needs a descriptor open for reading.
    let ro = install_file(&mut a, raw, O_RDONLY);
    assert_eq!(
        fcntl(&mut a, ro, F_SETLK, flock(F_WRLCK, 0, 1)),
        Err(Errno::EBADF)
    );
    // The end of b's table frees its locks.
    crate::fs::end_thread_files(&mut b);
    assert_eq!(fcntl(&mut a, fa, F_SETLK, flock(F_WRLCK, 0, 0)), Ok(0));
    assert!(
        world
            .kernel
            .io
            .locks
            .held_by(crate::fs::fd::table(&mut a).owner())
            > 0
    );
}

#[test]
fn a_blocking_lock_waits_for_the_unlock() {
    let world = World::new();
    let mut a = world.context();
    let mut b = world.context();
    let raw = regular_file(b"x");
    let fa = install_file(&mut a, raw, O_RDWR);
    let fb = install_file(&mut b, raw, O_RDWR);
    assert_eq!(fcntl(&mut a, fa, F_SETLK, flock(F_WRLCK, 0, 0)), Ok(0));
    let thread = Arc::clone(&b.thread);
    let waiter = std::thread::spawn(move || fcntl(&mut b, fb, F_SETLKW, flock(F_WRLCK, 0, 0)));
    while !thread.waiting() {
        // A wait that ended before it slept fails here instead of hanging the test.
        assert!(!waiter.is_finished(), "the waiter answered before it slept");
        std::thread::yield_now();
    }
    assert_eq!(fcntl(&mut a, fa, F_SETLK, flock(F_UNLCK, 0, 0)), Ok(0));
    assert_eq!(waiter.join().ok(), Some(Ok(0)));
    // Now a waits on b: a lock that would deadlock is refused at once.
    let owner_b = world
        .kernel
        .io
        .locks
        .test(&LockKey::Inode(9, 99), 0, 0, OFFSET_MAX, true)
        .map(|r| r.owner)
        .unwrap_or_else(|| panic!("b holds no lock"));
    let owner_a = crate::fs::fd::table(&mut a).owner();
    assert_eq!(world.kernel.io.locks.wait_for(owner_b, owner_a), Ok(()));
    assert_eq!(
        fcntl(&mut a, fa, F_SETLKW, flock(F_WRLCK, 0, 0)),
        Err(Errno::EDEADLK)
    );
}

#[test]
fn ofd_locks_belong_to_the_open_file_and_end_at_its_last_drop() {
    let world = World::new();
    let mut a = world.context();
    let raw = regular_file(b"x");
    let f1 = install_file(&mut a, raw, O_RDWR);
    let f2 = install_file(&mut a, raw, O_RDWR);
    assert_eq!(fcntl(&mut a, f1, F_OFD_SETLK, flock(F_WRLCK, 0, 0)), Ok(0));
    // Another open file of the same table is another owner.
    assert_eq!(
        fcntl(&mut a, f2, F_OFD_SETLK, flock(F_WRLCK, 0, 0)),
        Err(Errno::EAGAIN)
    );
    assert_eq!(fcntl(&mut a, f2, F_GETLK, flock(F_RDLCK, 0, 0)), Ok(0));
    let got = peek(&a, ARG, 32);
    assert_eq!(i32::from_ne_bytes([got[24], got[25], got[26], got[27]]), -1);
    // A pid in an OFD request: EINVAL.
    let mut with_pid = flock(F_WRLCK, 0, 0);
    with_pid[24] = 1;
    assert_eq!(fcntl(&mut a, f2, F_OFD_SETLK, with_pid), Err(Errno::EINVAL));
    assert_eq!(call(&mut a, nr::CLOSE, &[f1 as u64]), Ok(0));
    assert_eq!(fcntl(&mut a, f2, F_OFD_SETLK, flock(F_WRLCK, 0, 0)), Ok(0));
    assert!(a.thread.alive());
}

#[test]
fn an_unshare_that_finds_the_other_user_gone_ends_the_old_table_and_its_locks() {
    use crate::task::{Thread, ThreadInit};
    let world = World::new();
    let mut a = world.context();
    let mut b = world.context();
    let raw = regular_file(b"0123456789");
    let fa = install_file(&mut a, raw, O_RDWR);
    let fb = install_file(&mut b, raw, O_RDWR);
    assert_eq!(fcntl(&mut a, fa, F_SETLK, flock(F_WRLCK, 0, 0)), Ok(0));
    // A second thread of a's process shares a's table.
    let second = Thread::new(ThreadInit {
        id: 77,
        process: Arc::downgrade(&a.process),
        start_ns: 0,
        creds: a.thread.creds.get(),
        fs: a.thread.fs.for_clone(true, true),
    });
    let mut other = ThreadContext::new(
        Arc::clone(&world.kernel),
        second,
        Arc::clone(&a.process),
        Arc::clone(&a.space),
    );
    let old_owner = crate::fs::fd::table(&mut a).owner();
    // An unshare looks: the table is shared, so it copies. The other thread ends before the
    // copy takes the table's place, which leaves the unsharing thread its last user.
    assert!(crate::fs::fd::table_shared(&mut a));
    let copy = Arc::new(crate::fs::fd::table(&mut a).copy());
    crate::fs::end_thread_files(&mut other);
    let old = crate::fs::fd::replace_table(&mut a, copy);
    // The old table ended though a reference to it remains, and its POSIX locks with it.
    assert!(old.is_empty());
    assert_eq!(world.kernel.io.locks.held_by(old_owner), 0);
    assert_eq!(fcntl(&mut b, fb, F_SETLK, flock(F_WRLCK, 0, 0)), Ok(0));
    // The copy keeps the file: a's number still names it.
    assert_eq!(
        fcntl(&mut a, fa, F_SETLK, flock(F_WRLCK, 0, 0)),
        Err(Errno::EAGAIN)
    );
}

#[test]
fn an_unshare_whose_other_users_end_midway_ends_the_old_table_only_with_the_last() {
    use crate::task::{Thread, ThreadInit};
    let world = World::new();
    let mut a = world.context();
    let mut b = world.context();
    let raw = regular_file(b"0123456789");
    let fa = install_file(&mut a, raw, O_RDWR);
    let fb = install_file(&mut b, raw, O_RDWR);
    assert_eq!(fcntl(&mut a, fa, F_SETLK, flock(F_WRLCK, 0, 0)), Ok(0));
    // Two more threads of a's process share a's table.
    let sharer = |id: i32, a: &ThreadContext| {
        let t = Thread::new(ThreadInit {
            id,
            process: Arc::downgrade(&a.process),
            start_ns: 0,
            creds: a.thread.creds.get(),
            fs: a.thread.fs.for_clone(true, true),
        });
        ThreadContext::new(
            Arc::clone(&world.kernel),
            t,
            Arc::clone(&a.process),
            Arc::clone(&a.space),
        )
    };
    let mut second = sharer(77, &a);
    let mut third = sharer(78, &a);
    let old_owner = crate::fs::fd::table(&mut a).owner();
    // An unshare copies; one other user ends before the copy takes the table's place, one
    // after: the replace leaves the old table to the user still on it.
    assert!(crate::fs::fd::table_shared(&mut a));
    let copy = Arc::new(crate::fs::fd::table(&mut a).copy());
    crate::fs::end_thread_files(&mut second);
    let old = crate::fs::fd::replace_table(&mut a, copy);
    assert!(!old.is_empty());
    assert_eq!(world.kernel.io.locks.held_by(old_owner), 1);
    assert_eq!(
        fcntl(&mut b, fb, F_SETLK, flock(F_WRLCK, 0, 0)),
        Err(Errno::EAGAIN)
    );
    // The third user's number still names the file, through the old table.
    assert!(crate::fs::fd::file(&mut third, fa).is_ok());
    // The last user ends: the old table ends, and its locks with it.
    crate::fs::end_thread_files(&mut third);
    assert!(old.is_empty());
    assert_eq!(world.kernel.io.locks.held_by(old_owner), 0);
    assert_eq!(fcntl(&mut b, fb, F_SETLK, flock(F_WRLCK, 0, 0)), Ok(0));
    drop(old);
}

#[test]
fn the_answers_of_f_getlk_and_f_getown_ex_land_at_the_threads_return() {
    use crate::io::fcntl::F_GETOWN_EX;
    use crate::testhost::SpaceLog;
    let world = World::new();
    let mut a = world.context();
    let mut b = world.context();
    let raw = regular_file(b"0123456789");
    let fa = install_file(&mut a, raw, O_RDWR);
    let fb = install_file(&mut b, raw, O_RDWR);
    assert_eq!(fcntl(&mut b, fb, F_SETLK, flock(F_WRLCK, 2, 4)), Ok(0));
    let space = world.space_of(&a);
    space
        .defers
        .store(true, std::sync::atomic::Ordering::SeqCst);
    let written_now = |from: usize| {
        space.log()[from..]
            .iter()
            .any(|e| matches!(e, SpaceLog::Write(at, _) if *at == ARG))
    };
    poke(&a, ARG, &flock(F_WRLCK, 0, 0));
    let from = space.log().len();
    assert_eq!(
        call(&mut a, nr::FCNTL, &[fa as u64, u64::from(F_GETLK), ARG]),
        Ok(0)
    );
    assert!(space.log()[from..].contains(&SpaceLog::Deferred(ARG, 32)));
    assert!(!written_now(from));
    // The conflict is there when the thread next runs.
    assert_eq!(peek(&a, ARG, 2), F_WRLCK.to_ne_bytes());
    let from = space.log().len();
    assert_eq!(
        call(&mut a, nr::FCNTL, &[fa as u64, u64::from(F_GETOWN_EX), ARG]),
        Ok(0)
    );
    assert!(space.log()[from..].contains(&SpaceLog::Deferred(ARG, 8)));
    assert!(!written_now(from));
}

#[test]
fn a_lock_reaches_the_guest_and_an_unlock_frees_what_no_other_sentry_owner_holds() {
    let world = World::new();
    let mut a = world.context();
    let mut b = world.context();
    let raw = regular_file(b"0123456789");
    let fa = install_file(&mut a, raw, O_RDWR);
    let fb = install_file(&mut b, raw, O_RDWR);
    // Two owners read the same bytes; the guest kernel takes each range as well.
    assert_eq!(fcntl(&mut a, fa, F_SETLK, flock(F_RDLCK, 0, 10)), Ok(0));
    assert_eq!(fcntl(&mut b, fb, F_SETLK, flock(F_RDLCK, 4, 6)), Ok(0));
    // A lock the owner holds already asks nothing.
    assert_eq!(fcntl(&mut a, fa, F_SETLK, flock(F_RDLCK, 2, 2)), Ok(0));
    // So does an unlock of nothing.
    assert_eq!(fcntl(&mut b, fb, F_SETLK, flock(F_UNLCK, 20, 4)), Ok(0));
    // a frees all it holds: only the bytes b holds stay locked in the guest.
    assert_eq!(fcntl(&mut a, fa, F_SETLK, flock(F_UNLCK, 0, 0)), Ok(0));
    assert_eq!(
        world.host.io.asked_locks(),
        vec![
            (raw, Some(false), 0, 9),
            (raw, Some(false), 4, 9),
            (raw, None, 0, 3),
            (raw, None, 10, OFFSET_MAX),
        ]
    );
}

#[test]
fn a_holder_outside_the_sentry_refuses_a_lock_and_f_getlk_names_it_with_pid_zero() {
    let world = World::new();
    let mut a = world.context();
    let raw = regular_file(b"0123456789");
    let fa = install_file(&mut a, raw, O_RDWR);
    world.host.io.hold_outside(raw, true, 2, 5);
    // The table is free, so only the guest's holder refuses the lock, and the table keeps none.
    assert_eq!(
        fcntl(&mut a, fa, F_SETLK, flock(F_WRLCK, 0, 10)),
        Err(Errno::EAGAIN)
    );
    let owner = crate::fs::fd::table(&mut a).owner();
    assert_eq!(world.kernel.io.locks.held_by(owner), 0);
    // F_GETLK answers the holder outside the sentry, whose process means nothing here.
    assert_eq!(fcntl(&mut a, fa, F_GETLK, flock(F_WRLCK, 0, 0)), Ok(0));
    let got = peek(&a, ARG, 32);
    assert_eq!(i16::from_ne_bytes([got[0], got[1]]), F_WRLCK);
    assert_eq!(
        i64::from_ne_bytes(got[8..16].try_into().unwrap_or([0; 8])),
        2
    );
    assert_eq!(
        i64::from_ne_bytes(got[16..24].try_into().unwrap_or([0; 8])),
        4
    );
    assert_eq!(i32::from_ne_bytes([got[24], got[25], got[26], got[27]]), 0);
    // The bytes it does not hold are still free.
    assert_eq!(fcntl(&mut a, fa, F_SETLK, flock(F_WRLCK, 6, 4)), Ok(0));
    assert_eq!(world.kernel.io.locks.held_by(owner), 1);
}

#[test]
fn a_blocking_lock_asks_the_guest_again_while_a_holder_outside_keeps_the_bytes() {
    let world = World::new();
    let mut a = world.context();
    let raw = regular_file(b"x");
    let fa = install_file(&mut a, raw, O_RDWR);
    world.host.io.hold_outside(raw, true, 0, OFFSET_MAX);
    let thread = Arc::clone(&a.thread);
    let waiter = std::thread::spawn(move || fcntl(&mut a, fa, F_SETLKW, flock(F_WRLCK, 0, 0)));
    // Nothing of the sentry wakes it, so it asks again after each pause.
    while world.host.io.asked_locks().len() < 3 {
        assert!(
            !waiter.is_finished(),
            "the waiter answered while it was held"
        );
        std::thread::yield_now();
    }
    assert!(thread.alive());
    world.host.io.drop_outside(raw);
    assert_eq!(waiter.join().ok(), Some(Ok(0)));
}

#[test]
fn with_no_guest_record_locks_the_table_alone_answers() {
    let world = World::without_guest_record_locks();
    let mut a = world.context();
    let mut b = world.context();
    let raw = regular_file(b"0123456789");
    let fa = install_file(&mut a, raw, O_RDWR);
    let fb = install_file(&mut b, raw, O_RDWR);
    world.host.io.hold_outside(raw, true, 0, 9);
    // A holder outside the sentry takes no part: no lock and no look asks the guest.
    assert_eq!(fcntl(&mut a, fa, F_SETLK, flock(F_WRLCK, 0, 10)), Ok(0));
    assert_eq!(fcntl(&mut a, fa, F_GETLK, flock(F_WRLCK, 0, 0)), Ok(0));
    assert_eq!(peek(&a, ARG, 2), F_UNLCK.to_ne_bytes());
    assert!(world.host.io.asked_locks().is_empty());
    // The table still makes the two tenants exclude each other.
    assert_eq!(
        fcntl(&mut b, fb, F_SETLK, flock(F_RDLCK, 0, 10)),
        Err(Errno::EAGAIN)
    );
    assert_eq!(fcntl(&mut a, fa, F_SETLK, flock(F_UNLCK, 0, 0)), Ok(0));
    assert_eq!(fcntl(&mut b, fb, F_SETLK, flock(F_RDLCK, 0, 10)), Ok(0));
    assert!(world.host.io.asked_locks().is_empty());
}

#[test]
fn a_filesystem_that_holds_no_record_lock_still_excludes_the_tenants() {
    let world = World::new();
    let mut a = world.context();
    let mut b = world.context();
    let raw = regular_file(b"x");
    let fa = install_file(&mut a, raw, O_RDWR);
    let fb = install_file(&mut b, raw, O_RDWR);
    world
        .host
        .io
        .no_record_locks
        .store(true, std::sync::atomic::Ordering::Relaxed);
    // The guest holds nothing of it, so the table's own lock is the whole answer.
    assert_eq!(fcntl(&mut a, fa, F_SETLK, flock(F_WRLCK, 0, 0)), Ok(0));
    assert_eq!(
        fcntl(&mut b, fb, F_SETLK, flock(F_RDLCK, 0, 0)),
        Err(Errno::EAGAIN)
    );
    assert_eq!(fcntl(&mut b, fb, F_GETLK, flock(F_RDLCK, 0, 0)), Ok(0));
    let got = peek(&b, ARG, 32);
    assert_eq!(i16::from_ne_bytes([got[0], got[1]]), F_WRLCK);
    assert_eq!(
        i32::from_ne_bytes([got[24], got[25], got[26], got[27]]),
        a.process.id()
    );
}

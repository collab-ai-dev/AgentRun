use std::collections::BTreeMap;
use std::sync::Arc;

use super::*;
use crate::fs::types::{O_CREAT, O_PATH, O_RDWR};
use crate::sys::nr;
use crate::task::rlimit::{RLIMIT_NOFILE, Rlimits};
use crate::testhost::HostLog;
use crate::testhost::fs::{Caller, FsLog};

/// A small deterministic generator.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }
}

fn pipe() -> Arc<OpenFile> {
    OpenFile::new(OpenFileInit {
        kind: FileKind::Pipe,
        status: 0,
        real: None,
        path: None,
        mount: 0,
        id: FileId::default(),
        object: None,
    })
}

fn first_free(model: &BTreeMap<i32, usize>, from: i32) -> i32 {
    let mut n = from;
    while model.contains_key(&n) {
        n += 1;
    }
    n
}

fn check(t: &FdTable, model: &BTreeMap<i32, usize>, files: &[Arc<OpenFile>]) {
    assert_eq!(t.numbers(), model.keys().copied().collect::<Vec<_>>());
    for (&n, &i) in model {
        let f = t.get(n).unwrap_or_else(|| panic!("{n} is taken"));
        assert!(Arc::ptr_eq(&f, &files[i]), "{n} holds its file");
    }
    let mark = t.taken_below();
    assert!(
        (0..mark).all(|n| model.contains_key(&n)),
        "all taken below {mark}"
    );
    let (len, cap) = t.dense_shape();
    let last_dense = model
        .keys()
        .rfind(|&&n| n < DENSE)
        .map_or(0, |&n| n as usize + 1);
    assert_eq!(
        len, last_dense,
        "the dense array ends at its last taken slot"
    );
    let _ = cap;
}

#[test]
fn random_steps_keep_the_lowest_free_number() {
    let t = FdTable::default();
    let mut model: BTreeMap<i32, usize> = BTreeMap::new();
    let mut files = Vec::new();
    let mut rng = Rng(0x9e37_79b9_7f4a_7c15);
    for _ in 0..6000 {
        match rng.below(10) {
            0..=4 => {
                let min = if rng.below(4) == 0 {
                    rng.below(80) as i32
                } else {
                    0
                };
                let f = pipe();
                files.push(Arc::clone(&f));
                let (n, _) = t
                    .insert(f, min, false, u64::MAX)
                    .unwrap_or_else(|e| panic!("{e}"));
                assert_eq!(n, first_free(&model, min));
                model.insert(n, files.len() - 1);
            }
            5..=7 => {
                let n = rng.below(120) as i32;
                let had = model.remove(&n).is_some();
                assert_eq!(t.remove(n).is_some(), had);
            }
            _ => {
                let n = rng.below(120) as i32;
                let f = pipe();
                files.push(Arc::clone(&f));
                let before = t.stripe(n);
                let old = t.set(n, f, false).unwrap();
                assert_eq!(old.is_some(), model.contains_key(&n));
                // A replace counts a change; an insert into a free number counts none.
                assert_eq!(t.stripe(n) != before, old.is_some());
                model.insert(n, files.len() - 1);
            }
        }
        check(&t, &model, &files);
    }
}

#[test]
fn steps_around_4096_keep_fdsize_and_the_shrink() {
    let t = FdTable::default();
    let mut model: BTreeMap<i32, usize> = BTreeMap::new();
    let mut files = Vec::new();
    let mut rng = Rng(42);
    for _ in 0..8000 {
        let n = 3900 + rng.below(400) as i32;
        if rng.below(3) == 0 {
            model.remove(&n);
            t.remove(n);
            let (len, cap) = t.dense_shape();
            assert!(cap <= 64 || len * 4 >= cap, "shrunk: len {len} cap {cap}");
        } else {
            let f = pipe();
            files.push(Arc::clone(&f));
            t.set(n, f, false).unwrap();
            model.insert(n, files.len() - 1);
        }
        let want = match model.keys().last() {
            Some(&last) if last >= 64 => (last as u32 + 1).next_power_of_two().max(256),
            _ => 64,
        };
        assert_eq!(t.fd_size(), want);
        check(&t, &model, &files);
    }
    assert_eq!(FdTable::default().fd_size(), 64);
}

#[test]
fn an_install_at_the_limit_answers_emfile() {
    let t = FdTable::default();
    for n in 0..3 {
        assert_eq!(t.insert(pipe(), 0, false, 3).map(|x| x.0), Ok(n));
    }
    assert_eq!(
        t.insert(pipe(), 0, false, 3).map(|x| x.0),
        Err(Errno::EMFILE)
    );
    t.remove(1);
    assert_eq!(t.insert(pipe(), 0, false, 3).map(|x| x.0), Ok(1));
    assert!(t.insert(pipe(), NR_OPEN_MAX, false, u64::MAX).is_err());
}

#[test]
fn a_held_number_is_nobody_elses_until_it_goes_back() {
    let t = FdTable::default();
    for n in 0..3 {
        t.set(n, pipe(), false).unwrap();
    }
    assert_eq!(t.hold(5), Ok(3));
    assert!(t.get(3).is_none(), "it names no file");
    assert!(t.remove(3).is_none());
    assert_eq!(t.set(3, pipe(), false).map(|_| ()), Err(Errno::EBUSY));
    assert_eq!(t.insert(pipe(), 0, false, 5).map(|x| x.0), Ok(4));
    assert!(!t.has_free(0, 5));
    assert_eq!(t.hold(5), Err(Errno::EMFILE));
    // A copy holds nothing: it gives the number out.
    let copy = t.copy();
    assert_eq!(copy.insert(pipe(), 0, false, 5).map(|x| x.0), Ok(3));
    // Back, it is the lowest again; filled, it is a number as any other.
    t.let_go(3);
    assert_eq!(t.hold(5), Ok(3));
    t.fill(3, pipe(), true);
    assert_eq!(t.cloexec(3), Ok(true));
    assert_eq!(t.insert(pipe(), 0, false, 9).map(|x| x.0), Ok(5));
}

#[test]
fn threads_that_hold_fill_and_open_share_no_number_and_leave_no_hole() {
    let t = FdTable::default();
    let mut taken: Vec<i32> = std::thread::scope(|scope| {
        let work = |me| {
            let t = &t;
            scope.spawn(move || {
                let mut mine = Vec::new();
                for step in 0..200 {
                    let n = t.hold(u64::MAX).unwrap();
                    match (step + me) % 3 {
                        0 => t.let_go(n),
                        1 => {
                            t.fill(n, pipe(), false);
                            mine.push(n);
                        }
                        _ => {
                            mine.push(t.insert(pipe(), 0, false, u64::MAX).unwrap().0);
                            t.fill(n, pipe(), false);
                            mine.push(n);
                        }
                    }
                }
                mine
            })
        };
        let threads: Vec<_> = (0..4).map(work).collect();
        threads
            .into_iter()
            .flat_map(|thread| thread.join().unwrap())
            .collect()
    });
    let count = taken.len();
    taken.sort_unstable();
    taken.dedup();
    assert_eq!(taken.len(), count, "no number was given twice");
    assert_eq!(t.numbers(), taken);
    let hole = (0..).find(|n| !taken.contains(n)).unwrap();
    assert_eq!(t.insert(pipe(), 0, false, u64::MAX).map(|x| x.0), Ok(hole));
}

#[test]
fn a_copy_shares_the_files_with_fresh_counts_and_owner() {
    let t = FdTable::default();
    let f = pipe();
    t.set(3, Arc::clone(&f), true).unwrap();
    t.set(3, Arc::clone(&f), true).unwrap();
    let c = t.copy();
    assert_ne!(c.owner(), t.owner());
    assert_eq!(c.stripe(3), 0);
    assert!(Arc::ptr_eq(&c.get(3).unwrap_or_else(|| panic!("3")), &f));
    assert_eq!(c.cloexec(3), Ok(true));
    let ended = c.take_cloexec();
    assert_eq!(ended.len(), 1);
    assert!(t.get(3).is_some());
}

#[test]
fn the_cache_follows_each_change() {
    let mut c = Caller::new(|_, _| {});
    let (a, b) = (pipe(), pipe());
    let n = install(&mut c.ctx, Arc::clone(&a), 0, false).unwrap_or_else(|e| panic!("{e}"));
    assert!(Arc::ptr_eq(
        &file(&mut c.ctx, n).unwrap_or_else(|e| panic!("{e}")),
        &a
    ));
    // A dup2 onto the number replaces the file; the cached slot sees the changed count.
    let t = table(&mut c.ctx);
    drop(t.set(n, Arc::clone(&b), false));
    assert!(Arc::ptr_eq(
        &file(&mut c.ctx, n).unwrap_or_else(|e| panic!("{e}")),
        &b
    ));
    drop(t.remove(n));
    assert_eq!(file(&mut c.ctx, n).map(|_| ()), Err(Errno::EBADF));
    // A free number taken by another file shows that file.
    drop(t.set(n, Arc::clone(&a), false));
    assert!(Arc::ptr_eq(
        &file(&mut c.ctx, n).unwrap_or_else(|e| panic!("{e}")),
        &a
    ));
}

fn real(c: &mut Caller, path: &[u8]) -> (i32, i32) {
    let n = c.open(path, O_RDWR, 0).unwrap_or_else(|e| panic!("{e}"));
    let raw = file(&mut c.ctx, n)
        .unwrap_or_else(|e| panic!("{e}"))
        .raw()
        .unwrap_or_else(|| panic!("a real file"));
    (n, raw)
}

fn closed(c: &Caller, raw: i32) -> bool {
    c.host().log().contains(&HostLog::Close(raw))
}

#[test]
fn the_last_owner_answers_what_its_close_answers() {
    let mut c = Caller::new(|fs, dev| fs.file(dev, b"f", b"x", 0o644));
    let (n, raw) = real(&mut c, b"/f");
    c.fs().script_close_answer(raw, Errno::EIO);
    assert_eq!(c.call(nr::CLOSE, &[n as u64]), Err(Errno::EIO));
    assert!(closed(&c, raw));
    assert!(!c.fs().log().contains(&FsLog::Flush(raw)));
    // The number went whatever the answer.
    assert_eq!(c.call(nr::CLOSE, &[n as u64]), Err(Errno::EBADF));
}

#[test]
fn a_closer_that_is_not_the_last_owner_makes_its_own_flush() {
    let mut c = Caller::new(|fs, dev| {
        fs.file(dev, b"f", b"x", 0o644);
        fs.flushes(dev, Some(Errno::EIO));
    });
    let (n, raw) = real(&mut c, b"/f");
    let m = c
        .call(nr::DUP, &[n as u64])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::CLOSE, &[n as u64]), Err(Errno::EIO));
    assert!(c.fs().log().contains(&FsLog::Flush(raw)));
    assert!(!closed(&c, raw));
    // The last close asks the filesystem nothing else: the guest's close flushes.
    c.fs().clear_log();
    assert_eq!(c.call(nr::CLOSE, &[m]), Ok(0));
    assert!(closed(&c, raw));
    assert!(!c.fs().log().contains(&FsLog::Flush(raw)));
}

#[test]
fn the_last_owner_of_a_held_number_makes_its_own_flush() {
    let mut c = Caller::new(|fs, dev| {
        fs.file(dev, b"f", b"x", 0o644);
        fs.flushes(dev, None);
    });
    let (n, raw) = real(&mut c, b"/f");
    let f = file(&mut c.ctx, n).unwrap_or_else(|e| panic!("{e}"));
    let fd = f.real.clone().unwrap_or_else(|| panic!("real"));
    drop(f);
    c.ctx.fs.hold(&fd);
    drop(fd);
    assert_eq!(c.call(nr::CLOSE, &[n as u64]), Ok(0));
    let log = c.fs().log();
    assert!(log.contains(&FsLog::Flush(raw)));
    assert!(log.contains(&FsLog::Retire(raw)));
    assert!(!closed(&c, raw));
    crate::fs::drop_held(&mut c.ctx);
    assert!(closed(&c, raw));
}

#[test]
fn a_file_another_thread_took_is_flushed_by_the_closer() {
    let mut c = Caller::new(|fs, dev| {
        fs.file(dev, b"f", b"x", 0o644);
        fs.flushes(dev, None);
    });
    let (n, raw) = real(&mut c, b"/f");
    // Another thread's cache took the file before the close.
    let taken = file(&mut c.ctx, n).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::CLOSE, &[n as u64]), Ok(0));
    assert!(c.fs().log().contains(&FsLog::Flush(raw)));
    assert!(!closed(&c, raw));
    drop(taken);
    assert!(closed(&c, raw));
}

#[test]
fn a_path_file_closes_with_no_question() {
    let mut c = Caller::new(|fs, dev| {
        fs.file(dev, b"f", b"x", 0o644);
        fs.flushes(dev, Some(Errno::EIO));
    });
    let n = c.open(b"/f", O_PATH, 0).unwrap_or_else(|e| panic!("{e}"));
    let m = c
        .call(nr::DUP, &[n as u64])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.call(nr::CLOSE, &[n as u64]), Ok(0));
    assert_eq!(c.call(nr::CLOSE, &[m]), Ok(0));
    assert!(!c.fs().log().iter().any(|e| matches!(e, FsLog::Flush(_))));
}

#[test]
fn dup_rules() {
    let mut c = Caller::new(|fs, dev| fs.file(dev, b"f", b"x", 0o644));
    let n = c
        .open(b"/f", O_RDWR | O_CREAT, 0o644)
        .unwrap_or_else(|e| panic!("{e}")) as u64;
    assert_eq!(n, 0);
    assert_eq!(c.call(nr::DUP, &[n]), Ok(1));
    assert_eq!(c.call(nr::DUP, &[99]), Err(Errno::EBADF));
    // dup2 onto itself checks the number.
    assert_eq!(c.call(nr::DUP2, &[n, n]), Ok(n));
    assert_eq!(c.call(nr::DUP2, &[7, 7]), Err(Errno::EBADF));
    assert_eq!(c.call(nr::DUP2, &[n, 10]), Ok(10));
    assert_eq!(
        c.call(nr::DUP2, &[n, u64::from(u32::MAX)]),
        Err(Errno::EBADF)
    );
    // dup3: the same number, or a flag other than O_CLOEXEC, EINVAL.
    assert_eq!(c.call(nr::DUP3, &[n, n, 0]), Err(Errno::EINVAL));
    assert_eq!(c.call(nr::DUP3, &[n, 11, 1]), Err(Errno::EINVAL));
    assert_eq!(c.call(nr::DUP3, &[n, 11, u64::from(O_CLOEXEC)]), Ok(11));
    let t = table(&mut c.ctx);
    assert_eq!(t.cloexec(11), Ok(true));
    assert_eq!(t.cloexec(10), Ok(false));
    // The soft limit bounds dup and dup2.
    let mut limits = Rlimits::default();
    let _ = limits.set(RLIMIT_NOFILE, 12, 12);
    c.ctx.process.publish_limits(&limits);
    assert_eq!(c.call(nr::DUP2, &[n, 12]), Err(Errno::EBADF));
    assert_eq!(c.call(nr::DUP, &[n]), Ok(2));
    for want in 3..10 {
        assert_eq!(c.call(nr::DUP, &[n]), Ok(want));
    }
    assert_eq!(c.call(nr::DUP, &[n]), Err(Errno::EMFILE));
}

#[test]
fn close_range_rules() {
    let mut c = Caller::new(|fs, dev| fs.file(dev, b"f", b"x", 0o644));
    let n = c.open(b"/f", O_RDWR, 0).unwrap_or_else(|e| panic!("{e}")) as u64;
    for _ in 0..5 {
        c.call(nr::DUP, &[n]).unwrap_or_else(|e| panic!("{e}"));
    }
    assert_eq!(c.call(nr::CLOSE_RANGE, &[3, 1, 0]), Err(Errno::EINVAL));
    assert_eq!(c.call(nr::CLOSE_RANGE, &[0, 1, 1]), Err(Errno::EINVAL));
    assert_eq!(c.call(nr::CLOSE_RANGE, &[4, u64::from(u32::MAX), 4]), Ok(0));
    let t = table(&mut c.ctx);
    assert_eq!(t.cloexec(5), Ok(true));
    assert_eq!(t.cloexec(3), Ok(false));
    assert_eq!(c.call(nr::CLOSE_RANGE, &[2, u64::from(u32::MAX), 0]), Ok(0));
    assert_eq!(t.numbers(), [0, 1]);
    // Unshare first: a table no one else holds stays.
    let before = Arc::as_ptr(&t);
    drop(t);
    assert_eq!(c.call(nr::CLOSE_RANGE, &[1, 1, 2]), Ok(0));
    let t = table(&mut c.ctx);
    assert_eq!(Arc::as_ptr(&t), before);
    assert_eq!(t.numbers(), [0]);
}

#[test]
fn close_range_unshares_a_shared_table() {
    let mut c = Caller::new(|_, _| {});
    let n = install(&mut c.ctx, pipe(), 0, false).unwrap_or_else(|e| panic!("{e}"));
    let shared = table(&mut c.ctx);
    assert!(!table_shared(&mut c.ctx));
    let other = c.ctx.thread.fs.for_clone(true, true);
    assert!(table_shared(&mut c.ctx));
    assert!(Arc::ptr_eq(&other.files.get(), &shared));
    assert_eq!(c.call(nr::CLOSE_RANGE, &[0, 10, 2]), Ok(0));
    let mine = table(&mut c.ctx);
    assert!(!Arc::ptr_eq(&mine, &shared));
    assert!(mine.is_empty());
    assert_eq!(other.files.get().numbers(), [n]);
}

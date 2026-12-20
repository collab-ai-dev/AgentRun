use std::sync::Arc;
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use super::*;
use crate::context::ThreadContext;
use crate::platform::Errno;
use crate::serve::serve;
use crate::sys::nr;
use crate::testhost::{TestSpace, World};

const WORD: u64 = 0x10_0000;
const WORD2: u64 = 0x10_0100;
const PRIVATE: u64 = FUTEX_PRIVATE_FLAG as u64;

fn sys(ctx: &mut ThreadContext, nr: u32, args: &[u64]) -> i64 {
    let mut a = [0u64; 6];
    a[..args.len()].copy_from_slice(args);
    ctx.regs.set_args(a);
    serve(ctx, u64::from(nr));
    ctx.regs.rax as i64
}

fn err(e: Errno) -> i64 {
    -i64::from(e.0)
}

fn futex(ctx: &mut ThreadContext, args: &[u64]) -> i64 {
    sys(ctx, nr::FUTEX, args)
}

/// `n` contexts of distinct processes that share the first one's address space.
fn sharing(world: &World, n: usize) -> (Vec<ThreadContext>, Arc<TestSpace>) {
    let first = world.context();
    let space = Arc::clone(&first.space);
    let test_space = world.space_of(&first);
    let mut v = vec![first];
    for _ in 1..n {
        let c = world.context();
        v.push(ThreadContext::new(
            Arc::clone(&world.kernel),
            Arc::clone(&c.thread),
            Arc::clone(&c.process),
            Arc::clone(&space),
        ));
    }
    (v, test_space)
}

fn queued(world: &World, key: &Key) -> usize {
    let t = world.kernel.futex.table();
    t.shard(key).queues.lock().get(key).map_or(0, |q| q.len())
}

fn wait_for(cond: impl Fn() -> bool) {
    let start = Instant::now();
    while !cond() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out");
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn a_wake_of_zero_or_a_negative_count_wakes_one() {
    let world = World::new();
    let (ctxs, space) = sharing(&world, 4);
    let key = key_of(&*ctxs[0].space, WORD, true).unwrap();
    let mut waiters = Vec::new();
    let mut ctxs = ctxs.into_iter();
    let mut waker = ctxs.next().unwrap();
    for mut c in ctxs {
        waiters.push(std::thread::spawn(move || {
            futex(&mut c, &[WORD, u64::from(FUTEX_WAIT) | PRIVATE, 0])
        }));
    }
    wait_for(|| queued(&world, &key) == 3);
    assert_eq!(space.futex_count(WORD), 3, "counted before the compare");
    assert_eq!(
        futex(&mut waker, &[WORD, u64::from(FUTEX_WAKE) | PRIVATE, 0]),
        1
    );
    assert_eq!(
        futex(
            &mut waker,
            &[WORD, u64::from(FUTEX_WAKE) | PRIVATE, u64::MAX]
        ),
        1,
        "-1 does not wake all"
    );
    assert_eq!(
        futex(&mut waker, &[WORD, u64::from(FUTEX_WAKE) | PRIVATE, 5]),
        1
    );
    for w in waiters {
        assert_eq!(w.join().unwrap(), 0);
    }
    assert_eq!(space.futex_count(WORD), 0);
    assert!(
        world
            .space_of(&waker)
            .published()
            .contains_key(&u64::from(nr::FUTEX)),
        "the uncontended wake is the switcher's"
    );
}

#[test]
fn a_wait_compares_its_word_and_checks_its_arguments() {
    let world = World::new();
    let mut ctx = world.context();
    let space = world.space_of(&ctx);
    space.poke(WORD, &5u32.to_ne_bytes());
    assert_eq!(
        futex(&mut ctx, &[WORD, u64::from(FUTEX_WAIT) | PRIVATE, 4]),
        err(Errno::EAGAIN)
    );
    assert_eq!(
        space.futex_count(WORD),
        0,
        "a failed compare lowers the count"
    );
    assert_eq!(
        futex(&mut ctx, &[WORD + 1, u64::from(FUTEX_WAIT) | PRIVATE, 5]),
        err(Errno::EINVAL)
    );
    assert_eq!(
        futex(&mut ctx, &[WORD, u64::from(FUTEX_WAIT_BITSET), 5, 0, 0, 0]),
        err(Errno::EINVAL)
    );
    assert_eq!(
        futex(&mut ctx, &[WORD, u64::from(FUTEX_WAKE_BITSET), 1, 0, 0, 0]),
        err(Errno::EINVAL)
    );
    // The realtime flag serves only WAIT_BITSET and LOCK_PI2; WAIT checks its timeout first.
    let rt = u64::from(FUTEX_CLOCK_REALTIME);
    assert_eq!(
        futex(&mut ctx, &[WORD, u64::from(FUTEX_WAKE) | rt, 1]),
        err(Errno::ENOSYS)
    );
    let mut bad = [0u8; 16];
    bad[8..16].copy_from_slice(&(-1i64).to_ne_bytes());
    space.poke(WORD2, &bad);
    assert_eq!(
        futex(&mut ctx, &[WORD, u64::from(FUTEX_WAIT) | rt, 5, WORD2]),
        err(Errno::EINVAL)
    );
    space.poke(WORD2, &[0u8; 16]);
    assert_eq!(
        futex(&mut ctx, &[WORD, u64::from(FUTEX_WAIT) | rt, 5, WORD2]),
        err(Errno::ENOSYS)
    );
    for op in [FUTEX_FD, FUTEX_WAIT_REQUEUE_PI, FUTEX_CMP_REQUEUE_PI, 99] {
        assert_eq!(
            futex(&mut ctx, &[WORD, u64::from(op), 0]),
            err(Errno::ENOSYS)
        );
    }
}

#[test]
fn a_timed_wait_of_zero_sleeps_the_slack_once_and_times_out() {
    let world = World::new();
    let mut ctx = world.context();
    // A slack no load outlasts between the deadline and the look: the sleep itself is 1 ns.
    ctx.thread.set_timer_slack(3_600_000_000_000);
    world.space_of(&ctx).poke(WORD2, &[0u8; 16]);
    let parks = world.host.parks.load(Ordering::SeqCst);
    assert_eq!(
        futex(&mut ctx, &[WORD, u64::from(FUTEX_WAIT) | PRIVATE, 0, WORD2]),
        err(Errno::ETIMEDOUT)
    );
    assert_eq!(world.host.parks.load(Ordering::SeqCst), parks + 1);
}

#[test]
fn an_interrupted_wait_answers_its_restart_code() {
    let world = World::new();
    let mut ctx = world.context();
    ctx.thread.interrupted.store(true, Ordering::SeqCst);
    assert_eq!(
        futex(&mut ctx, &[WORD, u64::from(FUTEX_WAIT) | PRIVATE, 0]),
        err(Errno::ERESTARTSYS)
    );
    let mut t = [0u8; 16];
    t[0..8].copy_from_slice(&10i64.to_ne_bytes());
    world.space_of(&ctx).poke(WORD2, &t);
    ctx.thread.interrupted.store(true, Ordering::SeqCst);
    assert_eq!(
        futex(&mut ctx, &[WORD, u64::from(FUTEX_WAIT) | PRIVATE, 0, WORD2]),
        err(Errno::ERESTART_RESTARTBLOCK)
    );
    assert!(ctx.signals.restart.is_some());
    assert_eq!(world.space_of(&ctx).futex_count(WORD), 0);
}

#[test]
fn requeue_refuses_a_negative_count_and_compares_under_the_locks() {
    let world = World::new();
    let (ctxs, space) = sharing(&world, 9);
    let mut ctxs = ctxs.into_iter();
    let mut main = ctxs.next().unwrap();
    assert_eq!(
        futex(
            &mut main,
            &[WORD, u64::from(FUTEX_REQUEUE) | PRIVATE, u64::MAX, 1, WORD2]
        ),
        err(Errno::EINVAL)
    );
    assert_eq!(
        futex(
            &mut main,
            &[WORD, u64::from(FUTEX_CMP_REQUEUE) | PRIVATE, 1, 1, WORD2, 3]
        ),
        err(Errno::EAGAIN)
    );
    let from = key_of(&*main.space, WORD, true).unwrap();
    let to = key_of(&*main.space, WORD2, true).unwrap();
    let mut waiters = Vec::new();
    for mut c in ctxs {
        waiters.push(std::thread::spawn(move || {
            futex(&mut c, &[WORD, u64::from(FUTEX_WAIT) | PRIVATE, 0])
        }));
    }
    wait_for(|| queued(&world, &from) == 8);
    // Wake 2, move 4: 6 answered; 2 stay on the first word, 4 wait on the second.
    assert_eq!(
        futex(
            &mut main,
            &[WORD, u64::from(FUTEX_CMP_REQUEUE) | PRIVATE, 2, 4, WORD2, 0]
        ),
        6
    );
    assert_eq!(queued(&world, &from), 2);
    assert_eq!(queued(&world, &to), 4);
    assert_eq!(space.futex_count(WORD), 2);
    assert_eq!(space.futex_count(WORD2), 4);
    // A requeued waiter wakes on its new word.
    assert_eq!(
        futex(&mut main, &[WORD2, u64::from(FUTEX_WAKE) | PRIVATE, 4]),
        4
    );
    assert_eq!(
        futex(&mut main, &[WORD, u64::from(FUTEX_WAKE) | PRIVATE, 4]),
        2
    );
    for w in waiters {
        assert_eq!(w.join().unwrap(), 0);
    }
    assert_eq!(space.futex_count(WORD) + space.futex_count(WORD2), 0);
}

#[test]
fn no_wake_is_lost_under_many_threads() {
    let world = World::new();
    let threads = 8;
    let rounds = 200;
    let (ctxs, space) = sharing(&world, threads + 1);
    let mut ctxs = ctxs.into_iter();
    let mut main = ctxs.next().unwrap();
    // Each worker takes a token: decrement the word when positive, else wait on it.
    let mut workers = Vec::new();
    for mut c in ctxs {
        let space = Arc::clone(&space);
        workers.push(std::thread::spawn(move || {
            let mut taken = 0;
            while taken < rounds {
                let w = space.word(WORD);
                if w > 0 {
                    let old = c
                        .space
                        .futex_atomic(
                            WORD,
                            AtomicOp::CompareExchange {
                                expected: w,
                                new: w - 1,
                            },
                        )
                        .unwrap();
                    if old == w {
                        taken += 1;
                    }
                    continue;
                }
                futex(&mut c, &[WORD, u64::from(FUTEX_WAIT) | PRIVATE, 0]);
            }
        }));
    }
    for _ in 0..threads * rounds {
        main.space.futex_atomic(WORD, AtomicOp::Add(1)).unwrap();
        futex(&mut main, &[WORD, u64::from(FUTEX_WAKE) | PRIVATE, 1]);
    }
    for w in workers {
        w.join().unwrap();
    }
    assert_eq!(space.word(WORD), 0);
    assert_eq!(space.futex_count(WORD), 0);
}

#[test]
fn wake_op_sign_extends_its_arguments() {
    let world = World::new();
    let (ctxs, space) = sharing(&world, 2);
    let mut ctxs = ctxs.into_iter();
    let mut main = ctxs.next().unwrap();
    let mut other = ctxs.next().unwrap();
    space.poke(WORD2, &5u32.to_ne_bytes());
    let key = key_of(&*main.space, WORD2, true).unwrap();
    let waiter =
        std::thread::spawn(move || futex(&mut other, &[WORD2, u64::from(FUTEX_WAIT) | PRIVATE, 5]));
    wait_for(|| queued(&world, &key) == 1);
    // ADD -1 to the second word; compare its old value greater than -2: wake on it.
    let encoded: u32 = (1 << 28) | (4 << 24) | (0xfff << 12) | 0xffe;
    assert_eq!(
        futex(
            &mut main,
            &[
                WORD,
                u64::from(FUTEX_WAKE_OP) | PRIVATE,
                1,
                1,
                WORD2,
                u64::from(encoded)
            ]
        ),
        1
    );
    assert_eq!(waiter.join().unwrap(), 0);
    assert_eq!(space.word(WORD2), 4);
    // The shift flag makes 1 << oparg.
    let shift: u32 = (1 << 31) | (2 << 28) | (3 << 12);
    futex(
        &mut main,
        &[
            WORD,
            u64::from(FUTEX_WAKE_OP) | PRIVATE,
            1,
            1,
            WORD2,
            u64::from(shift),
        ],
    );
    assert_eq!(space.word(WORD2), 4 | 8);
    // An unknown operation changes nothing; an unknown comparison answers after the change.
    let bad_op: u32 = 6 << 28;
    assert_eq!(
        futex(
            &mut main,
            &[
                WORD,
                u64::from(FUTEX_WAKE_OP) | PRIVATE,
                1,
                1,
                WORD2,
                u64::from(bad_op)
            ]
        ),
        err(Errno::ENOSYS)
    );
    assert_eq!(space.word(WORD2), 12);
    let bad_cmp: u32 = (1 << 28) | (9 << 24) | (1 << 12);
    assert_eq!(
        futex(
            &mut main,
            &[
                WORD,
                u64::from(FUTEX_WAKE_OP) | PRIVATE,
                1,
                1,
                WORD2,
                u64::from(bad_cmp)
            ]
        ),
        err(Errno::ENOSYS)
    );
    assert_eq!(space.word(WORD2), 13);
}

#[test]
fn pi_locks_hand_over_and_a_word_takes_one_kind_of_call() {
    let world = World::new();
    let (ctxs, space) = sharing(&world, 3);
    let mut ctxs = ctxs.into_iter();
    let mut a = ctxs.next().unwrap();
    let mut b = ctxs.next().unwrap();
    let mut c = ctxs.next().unwrap();
    let a_tid = a.thread.id() as u32;
    let b_tid = b.thread.id() as u32;
    let lock = u64::from(FUTEX_LOCK_PI) | PRIVATE;
    let unlock = u64::from(FUTEX_UNLOCK_PI) | PRIVATE;
    assert_eq!(futex(&mut a, &[WORD, lock]), 0);
    assert_eq!(space.word(WORD), a_tid);
    assert_eq!(futex(&mut a, &[WORD, lock]), err(Errno::EDEADLK));
    assert_eq!(
        futex(&mut c, &[WORD, u64::from(FUTEX_TRYLOCK_PI) | PRIVATE]),
        err(Errno::EAGAIN)
    );
    assert_eq!(futex(&mut c, &[WORD, unlock]), err(Errno::EPERM));
    let key = key_of(&*a.space, WORD, true).unwrap();
    let waiter = std::thread::spawn(move || {
        let r = futex(&mut b, &[WORD, lock]);
        (r, b)
    });
    wait_for(|| {
        let t = world.kernel.futex.table();
        t.pi_shard(&key)
            .queues
            .lock()
            .get(&key)
            .is_some_and(|q| q.len() == 1)
    });
    assert_eq!(space.word(WORD), a_tid | FUTEX_WAITERS);
    // The PI waiter counts in the waiter table: the switcher passes a plain wake on.
    assert_eq!(space.futex_count(WORD), 1);
    // An ordinary wake of a word a PI waiter waits for answers EINVAL, by bitset too, and so
    // does a requeue from it, to itself or to another word.
    assert_eq!(
        futex(&mut c, &[WORD, u64::from(FUTEX_WAKE) | PRIVATE, 1]),
        err(Errno::EINVAL)
    );
    assert_eq!(
        futex(
            &mut c,
            &[
                WORD,
                u64::from(FUTEX_WAKE_BITSET) | PRIVATE,
                1,
                0,
                0,
                u64::from(FUTEX_BITSET_MATCH_ANY)
            ]
        ),
        err(Errno::EINVAL)
    );
    assert_eq!(
        futex(
            &mut c,
            &[WORD, u64::from(FUTEX_WAKE_BITSET) | PRIVATE, 1, 0, 0, 2]
        ),
        err(Errno::EINVAL)
    );
    // A requeue that wakes nobody reaches the requeue part alone.
    for to in [WORD, WORD2] {
        assert_eq!(
            futex(
                &mut c,
                &[WORD, u64::from(FUTEX_REQUEUE) | PRIVATE, 0, 1, to]
            ),
            err(Errno::EINVAL)
        );
    }
    assert_eq!(
        futex(
            &mut c,
            &[WORD, u64::from(FUTEX_REQUEUE) | PRIVATE, 1, 1, WORD]
        ),
        err(Errno::EINVAL)
    );
    assert_eq!(
        futex(
            &mut c,
            &[WORD, u64::from(FUTEX_REQUEUE) | PRIVATE, 1, 1, WORD2]
        ),
        err(Errno::EINVAL)
    );
    assert_eq!(futex(&mut a, &[WORD, unlock]), 0);
    let (r, mut b) = waiter.join().unwrap();
    assert_eq!(r, 0);
    assert_eq!(space.word(WORD) & FUTEX_TID_MASK, b_tid);
    assert_eq!(
        space.futex_count(WORD),
        0,
        "the handed waiter left the count"
    );
    assert_eq!(futex(&mut b, &[WORD, unlock]), 0);
    assert_eq!(space.word(WORD), 0);
    // An owner that does not exist answers ESRCH.
    space.poke(WORD2, &3_999_000u32.to_ne_bytes());
    assert_eq!(futex(&mut c, &[WORD2, lock]), err(Errno::ESRCH));
}

#[test]
fn the_robust_walk_follows_past_a_pi_lock_and_releases_the_child_tid() {
    let world = World::new();
    let ctx = world.context();
    let space = world.space_of(&ctx);
    let tid: u32 = 77;
    let head = 0x20_0000u64;
    let e1 = 0x20_1000u64;
    let e2 = 0x20_2000u64;
    let offset = 16i64;
    let put = |at: u64, v: u64| space.poke(at, &v.to_ne_bytes());
    put(head, e1);
    put(head + 8, offset as u64);
    put(head + 16, 0);
    put(e1, e2 | 1);
    space.poke(e1 + 16, &(tid | FUTEX_WAITERS).to_ne_bytes());
    put(e2, head);
    space.poke(e2 + 16, &tid.to_ne_bytes());
    // Another owner's word is left alone.
    ctx.thread.futex.robust_list.store(head, Ordering::SeqCst);
    ctx.thread
        .futex
        .clear_child_tid
        .store(0x20_3000, Ordering::SeqCst);
    space.poke(0x20_3000, &55u32.to_ne_bytes());
    thread_exit(&world.kernel, &ctx.thread, &ctx.space, tid);
    assert_eq!(space.word(e1 + 16), FUTEX_OWNER_DIED | FUTEX_WAITERS);
    assert_eq!(space.word(e2 + 16), FUTEX_OWNER_DIED);
    assert_eq!(space.word(0x20_3000), 0);
    assert_eq!(ctx.thread.futex.robust_list.load(Ordering::SeqCst), 0);
}

#[test]
fn set_and_get_robust_list() {
    let world = World::new();
    let mut ctx = world.context();
    assert_eq!(
        sys(&mut ctx, nr::SET_ROBUST_LIST, &[0x5000, 23]),
        err(Errno::EINVAL)
    );
    assert_eq!(sys(&mut ctx, nr::SET_ROBUST_LIST, &[0x5000, 24]), 0);
    assert_eq!(sys(&mut ctx, nr::GET_ROBUST_LIST, &[0, WORD, WORD + 8]), 0);
    let space = world.space_of(&ctx);
    assert_eq!(space.word(WORD), 0x5000);
    assert_eq!(space.word(WORD + 8), 24);
    assert_eq!(
        sys(&mut ctx, nr::GET_ROBUST_LIST, &[3_999_000, WORD, WORD + 8]),
        err(Errno::ESRCH)
    );
}

#[test]
fn one_word_in_eight_spaces_falls_on_at_least_six_shards() {
    let mut shards = std::collections::HashSet::new();
    for space in 1..=8usize {
        shards.insert(Key::Private { space, addr: WORD }.shard());
    }
    assert!(shards.len() >= 6, "{} shards", shards.len());
    assert!(Key::Private { space: 1, addr: 0 }.shard() < SHARDS);
    assert_ne!(
        Key::Private {
            space: 1,
            addr: WORD
        },
        Key::PrivateShared {
            space: 1,
            addr: WORD
        }
    );
}

#[test]
fn a_shared_word_keys_on_its_mappings_object() {
    use crate::mm::record::{Backing, Mapping};
    let world = World::new();
    let a = world.context();
    let b = world.context();
    let shared = |start: u64, offset: u64| {
        let mut m = Mapping::anon(start, start + 0x2000, 3);
        m.shared = true;
        m.backing = Backing::Shared { object: 77 };
        m.offset = offset;
        m
    };
    // One object, mapped at two places by two processes.
    assert!(a.process.mm.map.get().lock().insert(shared(0x40_0000, 0)));
    assert!(
        b.process
            .mm
            .map
            .get()
            .lock()
            .insert(shared(0x80_0000, 0x1000))
    );
    let ka = key_for(&a, 0x40_1010, false).unwrap();
    let kb = key_for(&b, 0x80_0010, false).unwrap();
    assert_eq!(ka, kb);
    assert_eq!(
        ka,
        Key::Anon {
            object: 77,
            offset: 0x1010
        }
    );
    // A private operation, or an address no shared mapping holds, keys on the space.
    assert!(matches!(
        key_for(&a, 0x40_1010, true).unwrap(),
        Key::Private { .. }
    ));
    assert!(matches!(
        key_for(&a, 0x90_0000, false).unwrap(),
        Key::PrivateShared { .. }
    ));
    assert_eq!(key_for(&a, 0x40_1011, false), Err(Errno::EINVAL));
}

fn unlock_pi(ctx: &mut ThreadContext, word: u64) -> i64 {
    futex(ctx, &[word, u64::from(FUTEX_UNLOCK_PI) | PRIVATE])
}

#[test]
fn a_word_marked_for_a_pi_waiter_refuses_a_plain_call_from_the_first_mark() {
    let lock = u64::from(FUTEX_LOCK_PI) | PRIVATE;
    for round in 0..200 {
        let world = World::new();
        let (ctxs, space) = sharing(&world, 2);
        let mut ctxs = ctxs.into_iter();
        let mut owner = ctxs.next().unwrap();
        let mut locker = ctxs.next().unwrap();
        // The owner takes the lock with no call: its thread id in the word.
        space.poke(WORD, &(owner.thread.id() as u32).to_ne_bytes());
        let waiter = std::thread::spawn(move || {
            let r = futex(&mut locker, &[WORD, lock]);
            (r, locker)
        });
        // Spin, not sleep: the plain wake comes right after the mark shows.
        let start = Instant::now();
        while space.word(WORD) & FUTEX_WAITERS == 0 {
            assert!(start.elapsed() < Duration::from_secs(10), "timed out");
            std::hint::spin_loop();
        }
        assert_eq!(
            futex(&mut owner, &[WORD, u64::from(FUTEX_WAKE) | PRIVATE, 1]),
            err(Errno::EINVAL),
            "round {round}: the mark was there, the waiter was not"
        );
        assert_eq!(unlock_pi(&mut owner, WORD), 0);
        let (r, mut locker) = waiter.join().unwrap();
        assert_eq!(r, 0);
        assert_eq!(unlock_pi(&mut locker, WORD), 0);
        assert_eq!(space.word(WORD), 0);
        assert_eq!(
            world.kernel.futex.table().pi_waiters.load(Ordering::SeqCst),
            0
        );
    }
}

#[test]
fn a_shared_call_of_a_word_a_pi_waiter_holds_answers_as_a_private_one() {
    // A shared PI waiter: every plain shared call of its word is refused.
    {
        let world = World::new();
        let (ctxs, space) = sharing(&world, 3);
        let mut ctxs = ctxs.into_iter();
        let mut owner = ctxs.next().unwrap();
        let mut locker = ctxs.next().unwrap();
        let mut caller = ctxs.next().unwrap();
        let owner_tid = owner.thread.id() as u32;
        space.poke(WORD, &owner_tid.to_ne_bytes());
        let waiter =
            std::thread::spawn(move || futex(&mut locker, &[WORD, u64::from(FUTEX_LOCK_PI)]));
        wait_for(|| space.word(WORD) == owner_tid | FUTEX_WAITERS);
        assert_eq!(
            futex(&mut caller, &[WORD, u64::from(FUTEX_WAKE), 1]),
            err(Errno::EINVAL)
        );
        assert_eq!(
            futex(
                &mut caller,
                &[WORD, u64::from(FUTEX_WAKE_BITSET), 1, 0, 0, 2]
            ),
            err(Errno::EINVAL)
        );
        assert_eq!(
            futex(&mut caller, &[WORD, u64::from(FUTEX_REQUEUE), 0, 1, WORD]),
            err(Errno::EINVAL)
        );
        assert_eq!(futex(&mut owner, &[WORD, u64::from(FUTEX_UNLOCK_PI)]), 0);
        assert_eq!(waiter.join().unwrap(), 0);
    }
    let world = World::new();
    let (ctxs, space) = sharing(&world, 3);
    let mut ctxs = ctxs.into_iter();
    let mut owner = ctxs.next().unwrap();
    let mut locker = ctxs.next().unwrap();
    let mut caller = ctxs.next().unwrap();
    let lock = u64::from(FUTEX_LOCK_PI) | PRIVATE;
    assert_eq!(futex(&mut owner, &[WORD, lock]), 0);
    let waiter = std::thread::spawn(move || futex(&mut locker, &[WORD, lock]));
    wait_for(|| space.word(WORD) & FUTEX_WAITERS != 0);
    // A shared wake keys the word apart from the private PI waiter: it wakes nobody.
    assert_eq!(futex(&mut caller, &[WORD, u64::from(FUTEX_WAKE), 1]), 0);
    assert_eq!(unlock_pi(&mut owner, WORD), 0);
    assert_eq!(waiter.join().unwrap(), 0);
}

#[test]
fn a_waiter_looks_for_its_wake_only_with_more_than_one_cpu() {
    let world = World::new();
    assert_eq!(world.kernel.futex.wait_spin_ns(&*world.host), WAIT_SPIN_NS);
    let pinned = World::new();
    let host: &dyn Host = &*pinned.host;
    host.sched_setaffinity(host.gettid(), &[1])
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(pinned.kernel.futex.wait_spin_ns(host), 0);
}

#[test]
fn the_look_ends_at_a_wake_an_interrupt_or_its_time() {
    let world = World::new();
    let ctx = world.context();
    let key = key_of(&*ctx.space, WORD, true).unwrap();
    let waiter = Waiter::new(
        Arc::clone(&ctx.thread),
        key,
        FUTEX_BITSET_MATCH_ANY,
        None,
        0,
    );
    let parks = world.host.parks.load(Ordering::SeqCst);
    let start = Instant::now();
    assert!(!look_for_wake(&ctx, &waiter, 50_000));
    assert!(start.elapsed() >= Duration::from_micros(50));
    assert_eq!(world.host.parks.load(Ordering::SeqCst), parks);
    // A wake 5 ms in ends a look of 10 s.
    let late = Arc::clone(&waiter);
    let waker = std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(5));
        late.woken.store(true, Ordering::SeqCst);
    });
    assert!(look_for_wake(&ctx, &waiter, 10_000_000_000));
    waker.join().unwrap();
    // An interrupt ends it at once.
    let unwoken = Waiter::new(
        Arc::clone(&ctx.thread),
        key,
        FUTEX_BITSET_MATCH_ANY,
        None,
        0,
    );
    ctx.thread.interrupted.store(true, Ordering::SeqCst);
    let start = Instant::now();
    assert!(!look_for_wake(&ctx, &unwoken, 10_000_000_000));
    assert!(start.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_wake_takes_the_thread_of_a_sleeping_waiter_and_not_of_a_looking_one() {
    let world = World::new();
    let ctx = world.context();
    let key = key_of(&*ctx.space, WORD, true).unwrap();
    let table = world.kernel.futex.table();
    for park in [false, true] {
        let waiter = Waiter::new(
            Arc::clone(&ctx.thread),
            key,
            FUTEX_BITSET_MATCH_ANY,
            None,
            0,
        );
        if park {
            waiter.park();
        }
        let mut queues = table.shard(&key).queues.lock();
        queues
            .entry(key)
            .or_default()
            .push_back(Arc::clone(&waiter));
        let mut out = Vec::new();
        let woken =
            table::take_waiters(&mut queues, &key, 1, FUTEX_BITSET_MATCH_ANY, true, &mut out);
        assert_eq!(woken, 1);
        assert!(waiter.woken.load(Ordering::SeqCst));
        assert!(!queues.contains_key(&key));
        assert_eq!(out.len(), usize::from(park));
    }
}

#[test]
fn a_wake_during_the_look_makes_no_call() {
    const ROUNDS: usize = 10_000;
    let world = World::new();
    let (ctxs, _space) = sharing(&world, 2);
    let mut ctxs = ctxs.into_iter();
    let mut a = ctxs.next().unwrap();
    let mut b = ctxs.next().unwrap();
    let key = key_of(&*a.space, WORD, true).unwrap();
    // The default look, as a host with more than one CPU has it.
    assert_eq!(world.kernel.futex.wait_spin_ns(&*world.host), WAIT_SPIN_NS);
    // A round whose waiter never parked had its wake land in the look (or before it): it must
    // make no call. A round whose look ended first, as on a loaded host where the two threads
    // did not run at once, says nothing and is tried again.
    let begun = Instant::now();
    let mut caught = 0;
    let mut rounds = 0;
    while caught == 0 && rounds < ROUNDS && begun.elapsed() < Duration::from_secs(30) {
        rounds += 1;
        let (parks, unparks) = (
            world.host.parks.load(Ordering::SeqCst),
            world.host.unparks.load(Ordering::SeqCst),
        );
        let waiter = std::thread::spawn(move || {
            let r = futex(&mut a, &[WORD, u64::from(FUTEX_WAIT) | PRIVATE, 0]);
            (r, a)
        });
        // Spin, not sleep, until the waiter is queued: the wake must come inside its look.
        let start = Instant::now();
        let queued_waiter = loop {
            let front = world
                .kernel
                .futex
                .table()
                .shard(&key)
                .queues
                .lock()
                .get(&key)
                .and_then(|q| q.front().cloned());
            if let Some(w) = front {
                break w;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "timed out");
            std::hint::spin_loop();
        };
        assert_eq!(
            futex(&mut b, &[WORD, u64::from(FUTEX_WAKE) | PRIVATE, 1]),
            1
        );
        let (r, back) = waiter.join().unwrap();
        assert_eq!(r, 0);
        a = back;
        if queued_waiter.parked.load(Ordering::SeqCst) {
            continue;
        }
        caught += 1;
        assert_eq!(
            (
                world.host.parks.load(Ordering::SeqCst),
                world.host.unparks.load(Ordering::SeqCst)
            ),
            (parks, unparks),
            "round {rounds}: a wake within the look made a call"
        );
    }
    assert!(
        caught > 0,
        "no wake came within the look in {rounds} rounds"
    );
}

#[cfg(target_arch = "x86_64")]
#[test]
fn each_shard_lies_on_lines_of_its_own() {
    use crossbeam_utils::CachePadded;
    assert_eq!(std::mem::align_of::<CachePadded<table::Shard>>(), 128);
    assert_eq!(std::mem::size_of::<CachePadded<table::Shard>>() % 128, 0);
}

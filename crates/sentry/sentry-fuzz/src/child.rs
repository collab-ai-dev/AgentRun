//! A child of the fuzzer ([`FuzzChild`]): its pool, targets and signals, its three started
//! threads, and the draws of each of its four threads. It never returns: the last thread to end
//! its draws ends the child.

use std::sync::atomic::{AtomicU32, Ordering};

use crate::mix::{
    Bases, CallMix, ChildRng, DRAWS, Draw, ITIMER_PROF, PAGE, PATH_PAGES, THREADS, TIMER_SIGNALS,
};
use crate::sys::{self, ThreadStart};
use crate::tally::Tally;

/// A child of the fuzzer.
#[derive(Debug)]
pub struct FuzzChild {
    seed: u64,
    tally: &'static Tally,
}

impl FuzzChild {
    pub fn new(seed: u64, tally: &'static Tally) -> FuzzChild {
        FuzzChild { seed, tally }
    }

    /// Runs the child: never returns.
    pub fn run(self) -> ! {
        sys::close_standard();
        let Ok(pool) = sys::map_pool() else {
            sys::exit_group(1);
        };
        let mut draws = ChildRng::new(self.seed);
        let words = sys::pool_words(pool);
        draws.pool(words);
        write_paths(words);
        let mut bases = Bases {
            pool,
            ..Bases::default()
        };
        let signals = draws.signals(&bases);
        bases.targets = targets();
        let (pid, pidfd) = sys::pid_and_pidfd();
        bases.pid = pid;
        bases.pidfd = pidfd;
        if signals.ignore {
            sys::ignore_signals(&TIMER_SIGNALS);
        }
        if let Some(s) = signals.prof_timer {
            sys::write_pool(s.addr, s.data());
            sys::syscall6(38, [ITIMER_PROF, s.addr, 0, 0, 0, 0]);
        }
        let done: &'static AtomicU32 = Box::leak(Box::new(AtomicU32::new(0)));
        for plan in draws.threads(&bases) {
            let start: &'static ThreadStart = Box::leak(Box::new(ThreadStart {
                seed: plan.seed,
                bases,
                tally: self.tally,
                done,
            }));
            let started = match sys::map_stack() {
                Ok(top) => !crate::tally::is_error(sys::start_thread(&plan, top, entry, start)),
                Err(_) => false,
            };
            if !started {
                done.fetch_add(1, Ordering::SeqCst);
            }
        }
        let first = ThreadStart {
            seed: draws.first_seed(),
            bases,
            tally: self.tally,
            done,
        };
        draw_all(&first)
    }
}

/// The strings at the start of the first six pages, each with its NUL.
fn write_paths(words: &mut [u64]) {
    for (page, path) in PATH_PAGES.iter().enumerate() {
        let first = page * (PAGE as usize / 8);
        let mut bytes = path.to_vec();
        bytes.push(0);
        for (i, chunk) in bytes.chunks(8).enumerate() {
            let mut w = [0u8; 8];
            w[..chunk.len()].copy_from_slice(chunk);
            if let Some(slot) = words.get_mut(first + i) {
                *slot = u64::from_le_bytes(w);
            }
        }
    }
}

/// The ten target descriptors, in bucket 7's order.
fn targets() -> [i64; 10] {
    let status = sys::open(c"/proc/self/status", libc::O_RDONLY);
    let null = sys::open(c"/dev/null", libc::O_RDWR);
    let tmp = sys::open(c"/tmp", libc::O_RDONLY | libc::O_DIRECTORY);
    let (pipe_r, pipe_w) = sys::pair(true);
    let (sock_a, sock_b) = sys::pair(false);
    let (event, udp, epoll) = sys::eventfd_udp_epoll();
    [
        status, null, tmp, pipe_r, pipe_w, sock_a, sock_b, event, udp, epoll,
    ]
}

/// A started thread's entry.
extern "C" fn entry(raw: u64) -> ! {
    draw_all(sys::thread_start(raw))
}

/// The draws of one thread; then the thread ends, and the last one ends the child.
fn draw_all(start: &ThreadStart) -> ! {
    let mut mix = CallMix::new(start.seed, start.bases, sys::gettid());
    for _ in 0..DRAWS {
        if let Draw::Call(call) = mix.next_draw() {
            if let Some(s) = call.slot {
                sys::write_pool(s.addr, s.data());
            }
            let r = sys::syscall6(u64::from(call.nr), call.args);
            start.tally.record(call.nr, r);
        }
    }
    if start.done.fetch_add(1, Ordering::SeqCst) + 1 >= THREADS as u32 {
        sys::exit_group(0);
    }
    sys::exit_thread(0)
}

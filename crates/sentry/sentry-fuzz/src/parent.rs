//! The parent: one child at a time until the time runs out, each killed at 2 s and reaped within
//! 20 s, or the run fails.

use std::io::Write;
use std::time::{Duration, Instant};

use crate::child::FuzzChild;
use crate::cli::Args;
use crate::mix::ParentRng;
use crate::sys::{self, Found};
use crate::tally::{self, Ends};

/// A child's time before its kill.
pub const CHILD_TIME: Duration = Duration::from_secs(2);
/// A killed child's time to be reaped.
pub const REAP_TIME: Duration = Duration::from_secs(20);
/// The pause between two looks at a child.
const LOOK_PAUSE: Duration = Duration::from_millis(1);

/// Runs the fuzzer; answers its status: 0 after its time, 1 when a child outlived its kill or a
/// fork or the tally's mapping failed.
pub fn run(args: &Args) -> i32 {
    let mut out = std::io::stdout().lock();
    let tally = match sys::map_tally() {
        Ok(t) => t,
        Err(errno) => {
            let _ = writeln!(out, "fuzz: the tally cannot be mapped: errno {errno}");
            return 1;
        }
    };
    let mut seeds = ParentRng::new(args.seed);
    let mut ends = Ends::default();
    let deadline = Instant::now() + Duration::from_secs(args.seconds);
    while Instant::now() < deadline {
        let child_seed = seeds.child_seed();
        let pid = sys::fork();
        if pid == 0 {
            FuzzChild::new(child_seed, tally).run();
        }
        if pid < 0 {
            let _ = writeln!(out, "fuzz: fork failed: errno {}", -pid);
            return 1;
        }
        let pid = pid as i32;
        match watch(pid) {
            Found::Ended | Found::Gone => ends.finished += 1,
            stop => {
                ends.timed_out += 1;
                if stop == Found::Running && all_asleep(pid) {
                    ends.asleep += 1;
                }
                sys::kill(pid);
                if !reaped(pid) {
                    let _ = writeln!(
                        out,
                        "fuzz: seed {:#x}: the child outlived its kill",
                        args.seed
                    );
                    let _ = out.flush();
                    std::thread::sleep(Duration::from_secs(args.hold_seconds));
                    return 1;
                }
            }
        }
    }
    for line in tally.never_ok_lines() {
        let _ = writeln!(out, "{line}");
    }
    let _ = writeln!(out, "{}", tally::summary(&ends, tally));
    0
}

/// Watches a child for its time: its end, a stop (killed at once), or its time out.
fn watch(pid: i32) -> Found {
    let until = Instant::now() + CHILD_TIME;
    loop {
        match sys::look(pid) {
            Found::Running if Instant::now() < until => std::thread::sleep(LOOK_PAUSE),
            found => return found,
        }
    }
}

/// Whether a killed child is reaped within its time.
fn reaped(pid: i32) -> bool {
    let until = Instant::now() + REAP_TIME;
    while Instant::now() < until {
        match sys::look(pid) {
            Found::Ended | Found::Gone => return true,
            _ => std::thread::sleep(LOOK_PAUSE),
        }
    }
    false
}

/// Whether every thread of the child sleeps (state `S` or `I` of each task).
fn all_asleep(pid: i32) -> bool {
    let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
        return false;
    };
    let mut any = false;
    for task in tasks.flatten() {
        let Ok(stat) = std::fs::read(task.path().join("stat")) else {
            return false;
        };
        if !crate::run::asleep(&stat) {
            return false;
        }
        any = true;
    }
    any
}

#![allow(clippy::unwrap_used, clippy::expect_used)]
//! The orphan collector against real processes. A program of its own and no libtest one: the
//! kernel gives an orphan to the original thread of the process that takes it, and libtest runs
//! no test on that thread.

/// Orphans are a Linux agent's to reap: it is PID 1 of its guest.
#[cfg(not(target_os = "linux"))]
fn main() {}

#[cfg(target_os = "linux")]
fn main() {
    linux::the_original_thread_reaps_orphans_and_no_child_of_another();
    println!("test the_original_thread_reaps_orphans_and_no_child_of_another ... ok");
}

#[cfg(target_os = "linux")]
mod linux {
    use std::io::{BufRead as _, BufReader};
    use std::process::{Command, Stdio};
    use std::time::Duration;

    /// The state letter of a process, none once it was reaped.
    fn state(pid: u32) -> Option<char> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        stat.rsplit(") ").next()?.chars().next()
    }

    pub fn the_original_thread_reaps_orphans_and_no_child_of_another() {
        // As PID 1 does, this process takes the orphans of its descendants.
        let me = rustix::process::getpid();
        rustix::process::set_child_subreaper(Some(me)).unwrap();
        let (send, facts) = std::sync::mpsc::channel();
        let (finish, finished) = std::sync::mpsc::channel::<()>();
        // The thread that starts the children lives on, as a birth thread does.
        let births = std::thread::spawn(move || {
            // An own child that ended and is not reaped: its output may still drain.
            let mut own = Command::new("/bin/true").spawn().unwrap();
            // A parent that leaves two behind: one ends well, one by a real-time signal.
            let script = "(sleep 0.3) & echo $!; sh -c 'sleep 0.3; kill -40 $$' & echo $!";
            let mut parent = Command::new("/bin/sh")
                .args(["-c", script])
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            let lines = BufReader::new(parent.stdout.take().unwrap()).lines();
            let orphans: Vec<u32> = lines.take(2).map(|l| l.unwrap().parse().unwrap()).collect();
            assert!(parent.wait().unwrap().success());
            send.send((own.id(), orphans)).unwrap();
            let _ = finished.recv();
            assert!(own.wait().unwrap().success(), "it is its owner's to reap");
        });
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .unwrap();
        runtime.block_on(async move {
            let looks = async move {
                let (own, orphans) = facts.recv().unwrap();
                assert_eq!(orphans.len(), 2);
                let until = tokio::time::Instant::now() + Duration::from_secs(10);
                while orphans.iter().any(|pid| state(*pid).is_some()) {
                    assert!(
                        tokio::time::Instant::now() < until,
                        "an orphan is not reaped"
                    );
                    tokio::time::sleep(Duration::from_millis(20)).await;
                }
                assert_eq!(state(own), Some('Z'), "the own child waits for its owner");
            };
            tokio::select! {
                () = agentrun_linux_agent::reaper::collect_orphans(None) => panic!("it runs on"),
                () = looks => {}
            }
        });
        finish.send(()).unwrap();
        births.join().unwrap();
    }
}

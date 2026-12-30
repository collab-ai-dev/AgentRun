#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::mpsc::channel;
use std::time::{Duration, Instant};

use agentrun_identity::{BackendId, BackendKind};

use super::Haste;
use crate::testing::sandbox;

/// Longer than any wait that is cut short takes, on a loaded host too.
const LONG: Duration = Duration::from_secs(20);

#[test]
fn a_wait_answers_what_its_work_does() {
    let haste = Haste::default();
    let id = sandbox();
    assert_eq!(haste.unless_cut(&id, || 7), Some(7));
    // A kill of another sandbox is none of its business.
    haste.kill_begins(sandbox());
    assert_eq!(haste.unless_cut(&id, || 8), Some(8));
}

#[test]
fn a_kill_cuts_a_wait_short_and_the_work_ends_by_itself() {
    let haste = Haste::default();
    let id = sandbox();
    let (go, gate) = channel::<()>();
    let (tell, ended) = channel::<()>();
    let began = Instant::now();
    std::thread::scope(|scope| {
        let waits = scope.spawn(|| {
            haste.unless_cut(&id, move || {
                let _ = gate.recv_timeout(LONG);
                let _ = tell.send(());
            })
        });
        std::thread::sleep(Duration::from_millis(30));
        haste.kill_begins(id);
        assert_eq!(waits.join().unwrap(), None);
    });
    assert!(began.elapsed() < LONG);
    // Nothing starts while the kill lasts, and two kills are two.
    haste.kill_begins(id);
    haste.kill_ends(&id);
    assert_eq!(haste.unless_cut(&id, || 1), None);
    haste.kill_ends(&id);
    assert_eq!(haste.unless_cut(&id, || 1), Some(1));
    go.send(()).unwrap();
    ended.recv_timeout(LONG).unwrap();
}

#[test]
fn rounds_end_with_their_own_vmm_only() {
    let haste = Haste::default();
    let id = sandbox();
    let vmm = |sequence| BackendId::new(BackendKind::Firecracker, 1, sequence).unwrap();
    let own = vmm(1);
    // The exit of a VMM that no rounds stand on is not kept.
    haste.exited(&id, own);
    let rounds = haste.rounds(id, own);
    assert!(!haste.cuts(&id));
    haste.exited(&id, vmm(2));
    assert!(!haste.cuts(&id));
    haste.exited(&id, own);
    assert!(haste.cuts(&id));
    drop(rounds);
    assert!(!haste.cuts(&id));
}

#[test]
#[should_panic(expected = "the work's own words")]
fn a_panic_of_the_work_is_its_callers() {
    let _ = Haste::default().unless_cut(&sandbox(), || panic!("the work's own words"));
}

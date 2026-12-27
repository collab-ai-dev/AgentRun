#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::{BackendId, BackendKind, SandboxId};
use agentrun_net::{Halved, HubTables, Ipam, Remnant};
use agentrun_node::StandingSlot;

use super::SlotBook;
use crate::native::testkit::{FakeKernel, settings};

fn sandbox(n: u8) -> SandboxId {
    let ids = [
        "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6",
        "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v8-n9x8y7w6",
        "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v9-n9x8y7w6",
    ];
    SandboxId::parse(ids[usize::from(n)]).unwrap()
}

fn book(dir: &std::path::Path, low: u32, high: u32, inline: u32) -> (SlotBook, FakeKernel) {
    let settings = settings(dir, low, high, inline);
    let kernel = FakeKernel::default();
    let book = SlotBook::new(
        settings.names.clone(),
        HubTables::new(settings.hub.clone()),
        Arc::new(kernel.clone()),
        Ipam::new(&settings.ipam).unwrap(),
        settings.slots.clone(),
    )
    .unwrap();
    (book, kernel)
}

/// Runs refill steps until none has work left now.
fn refill(book: &SlotBook) {
    for _ in 0..256 {
        if !book.work_once().is_zero() {
            return;
        }
    }
}

fn vmm(sequence: u64) -> BackendId {
    BackendId::new(BackendKind::Firecracker, 1, sequence).unwrap()
}

/// A descriptor standing for a copy of a TAP queue a VMM held.
fn copy() -> std::os::fd::OwnedFd {
    std::os::fd::OwnedFd::from(tempfile::tempfile().unwrap())
}

/// The book of the next process over the same record and kernel, keeping one slot ready.
fn next_book(dir: &std::path::Path, kernel: &FakeKernel) -> SlotBook {
    let settings = settings(dir, 1, 4, 1);
    SlotBook::new(
        settings.names.clone(),
        HubTables::new(settings.hub.clone()),
        Arc::new(kernel.clone()),
        Ipam::new(&settings.ipam).unwrap(),
        settings.slots.clone(),
    )
    .unwrap()
}

#[test]
fn refill_workers_stock_the_low_watermark_and_a_claim_takes_a_ready_slot() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 2, 4, 1);
    refill(&book);
    assert_eq!(book.ready(), 2);
    assert_eq!(kernel.state.lock().made, 2);
    assert_eq!(
        kernel.state.lock().hub,
        vec!["a slot's build", "a slot's build"]
    );

    let claimed = book
        .claim(sandbox(0), 1, Instant::now() + Duration::from_secs(1))
        .unwrap();
    assert_eq!(book.ready(), 1);
    assert_eq!(book.held(), 1);
    assert!(kernel.state.lock().taps.contains(claimed.tap.as_str()));
    // The same run claims the same slot again.
    let again = book.claim(sandbox(0), 1, Instant::now()).unwrap();
    assert_eq!(again, claimed);
    assert_eq!(book.held(), 1);
}

#[test]
fn a_claim_with_no_ready_slot_builds_the_runs_own_under_an_inline_permit() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    let claimed = book
        .claim(sandbox(1), 7, Instant::now() + Duration::from_secs(1))
        .unwrap();
    let names = agentrun_net::HostNames::new(agentrun_identity::NodeId::parse("node1").unwrap());
    assert_eq!(claimed.tap, names.sandbox_tap(&sandbox(1), 7));
    assert_eq!(kernel.state.lock().made, 1);
}

#[test]
fn a_claim_with_no_slot_and_no_permit_is_refused_at_its_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 0, 4, 0);
    let started = Instant::now();
    let error = book
        .claim(sandbox(0), 1, started + Duration::from_millis(50))
        .unwrap_err();
    assert!(started.elapsed() >= Duration::from_millis(50));
    assert!(error.to_string().contains("no ready slot"), "{error}");
}

#[test]
fn a_waiting_claim_takes_the_slot_a_refill_stocks() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 0, 4, 0);
    let book = Arc::new(book);
    let claiming = {
        let book = Arc::clone(&book);
        std::thread::spawn(move || {
            book.claim(sandbox(0), 1, Instant::now() + Duration::from_secs(5))
        })
    };
    // The claim found none: the stock's target went up by one, and a refill builds it.
    let until = Instant::now() + Duration::from_secs(5);
    while !claiming.is_finished() && Instant::now() < until {
        book.work_once();
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(claiming.join().unwrap().is_ok());
    assert_eq!(book.held(), 1);
}

#[test]
fn a_released_slot_is_recycled_once_its_retirement_is_confirmed() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 1, 4, 1);
    refill(&book);
    let claimed = book.claim(sandbox(0), 1, Instant::now()).unwrap();
    book.opened(&sandbox(0), (1, 0x8000_0001));
    book.retiring((1, 0x8000_0001));
    assert_eq!(book.release(&sandbox(0), 1), Some(claimed.generation));
    assert_eq!(
        book.returning().0,
        1,
        "released, waiting for the confirmation"
    );
    // Not ready: the refill builds the low watermark again instead.
    refill(&book);
    assert_eq!(book.returning().0, 1);
    book.retired((1, 0x8000_0001));
    refill(&book);
    assert_eq!(book.returning().0, 0);
    assert!(kernel.state.lock().hub.contains(&"a slot's recycle"));
    // The recycled slot is stocked under a new generation; the old one waits for the sweep.
    assert_eq!(book.sweeping(), 1);
    assert!(kernel.state.lock().taps.contains(claimed.tap.as_str()));
}

#[test]
fn a_release_with_no_admission_is_ready_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 0, 4, 1);
    book.claim(sandbox(0), 1, Instant::now()).unwrap();
    book.release(&sandbox(0), 1).unwrap();
    refill(&book);
    assert_eq!(book.returning().0, 0);
    assert_eq!(book.ready(), 1, "recycled into the stock");
}

#[test]
fn a_release_of_an_ended_run_leaves_the_slot_of_the_run_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 0, 4, 2);
    book.claim(sandbox(0), 1, Instant::now()).unwrap();
    // The next run claims before the earlier one's release is looked at: the claim itself
    // gives the earlier slot back.
    let next = book.claim(sandbox(0), 2, Instant::now()).unwrap();
    assert_eq!(book.release(&sandbox(0), 1), None);
    assert_eq!(book.holders(), vec![(sandbox(0), 2)]);
    let other = book.claim(sandbox(1), 1, Instant::now()).unwrap();
    assert_ne!(other.tap, next.tap, "no other sandbox gets the slot");
    // A release that names a later run takes what an earlier one left.
    assert_eq!(book.release(&sandbox(0), 3), Some(next.generation));
}

#[test]
fn a_failed_recycle_destroys_the_slot_and_retires_both_generations() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    let claimed = book.claim(sandbox(0), 1, Instant::now()).unwrap();
    book.release(&sandbox(0), 1).unwrap();
    kernel.state.lock().fail_hub = Some("a slot's recycle");
    refill(&book);
    assert!(!kernel.state.lock().taps.contains(claimed.tap.as_str()));
    assert_eq!(book.sweeping(), 2);
}

#[test]
fn a_new_run_of_a_sandbox_gives_its_earlier_runs_slot_back() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 0, 4, 2);
    book.claim(sandbox(0), 1, Instant::now()).unwrap();
    let second = book.claim(sandbox(0), 2, Instant::now()).unwrap();
    assert_eq!(book.held(), 1);
    assert_eq!(book.claimed(&sandbox(0)).unwrap(), (2, second));
    assert_eq!(book.returning().0, 1);
}

#[test]
fn a_failed_build_retires_its_generation_and_backs_off() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 1, 4, 1);
    kernel.state.lock().fail_taps = 1;
    assert!(!book.work_once().is_zero(), "the worker backs off");
    assert_eq!(book.ready(), 0);
    assert_eq!(book.sweeping(), 1);
    refill(&book);
    assert_eq!(book.ready(), 1);
}

#[test]
fn a_sweep_pass_is_due_for_aged_generations_and_a_failed_one_puts_them_back() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    kernel.state.lock().fail_taps = 1;
    book.work_once();
    let _ = book.claim(sandbox(0), 1, Instant::now());
    // One generation waits, not long enough and not 64 of them: no pass is due.
    assert!(book.sweep_due().is_none());
    // A spent pool makes a pass due at once.
    {
        let mut inner = book.book.lock();
        inner.pool_spent = true;
    }
    let generations = book.sweep_due().unwrap();
    assert_eq!(generations.len(), 1);
    book.pass_ended(&Halved {
        done: Vec::new(),
        alone: Vec::new(),
        again: generations.clone(),
    });
    assert_eq!(book.sweeping(), 1, "a failed pass puts them back");
    book.book.lock().pool_spent = true;
    assert!(book.sweep_due().is_none(), "and not for the next moment");
    std::thread::sleep(agentrun_net::SWEEP_RETRY);
    let generations = book.sweep_due().unwrap();
    book.pass_ended(&Halved {
        done: generations,
        alone: Vec::new(),
        again: Vec::new(),
    });
    assert_eq!(book.sweeping(), 0);
}

#[test]
fn the_stop_records_every_slot_and_the_next_start_takes_them_over() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 2, 4, 1);
    refill(&book);
    let held = book.claim(sandbox(0), 3, Instant::now()).unwrap();
    // A third slot, for a record that does not hold together below.
    assert_eq!(book.record().unwrap(), 2);

    let settings = settings(dir.path(), 2, 4, 1);
    let next = SlotBook::new(
        settings.names.clone(),
        HubTables::new(settings.hub.clone()),
        Arc::new(kernel.clone()),
        Ipam::new(&settings.ipam).unwrap(),
        settings.slots.clone(),
    )
    .unwrap();
    let taken = next.take_over(&[]);
    assert_eq!(
        (taken.stocked, taken.held, taken.doomed, taken.refused),
        (1, 1, 0, 0)
    );
    assert_eq!(taken.elements.len(), 2);
    assert!(!settings.slots.record.exists(), "the record is read once");
    assert_eq!(next.claimed(&sandbox(0)).unwrap(), (3, held.clone()));
    assert_eq!(next.ready(), 1);
    // The held slot's TAP is found by its name, attaching nothing: its VMM may still hold the
    // queue. The stocked one is attached to again.
    let (found, attached) = {
        let state = kernel.state.lock();
        (state.found.clone(), state.attached.clone())
    };
    assert_eq!(found, [held.tap.as_str().to_owned()]);
    assert_eq!(attached.len(), 1);
    assert_ne!(attached[0], held.tap.as_str());
    // A second takeover finds nothing.
    assert_eq!(next.take_over(&[]).stocked, 0);
}

/// The admission of a run that an earlier process started is known once it is restated: before,
/// nobody can say that no socket of it is left in the hub.
#[test]
fn a_slot_taken_over_is_recycled_only_where_its_admission_is_known() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 2);
    for n in 0..2 {
        book.claim(sandbox(n), 1, Instant::now()).unwrap();
        book.opened(&sandbox(n), (1, 0x8000_0001 + u32::from(n)));
    }
    assert_eq!(book.record().unwrap(), 2);
    let next = next_book(dir.path(), &kernel);
    assert_eq!(next.take_over(&[]).held, 2);
    next.opened(&sandbox(0), (1, 0x8000_0001));
    for n in 0..2 {
        assert!(next.release(&sandbox(n), 1).is_some());
    }
    refill(&next);
    let recycled = |kernel: &FakeKernel| {
        let state = kernel.state.lock();
        let hub = state.hub.iter();
        hub.filter(|what| **what == "a slot's recycle").count()
    };
    assert_eq!((recycled(&kernel), next.returning().0), (1, 1));
    // A confirmation of an admission that nobody knows to be its own changes nothing.
    next.retired((1, 0x8000_0002));
    refill(&next);
    assert_eq!((recycled(&kernel), next.returning().0), (1, 1));
}

#[test]
fn a_held_slot_no_run_takes_again_is_destroyed_not_stocked() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 1, 4, 1);
    refill(&book);
    let held = book.claim(sandbox(0), 3, Instant::now()).unwrap();
    assert_eq!(book.record().unwrap(), 1);
    // The record names a sandbox no run of this process can be.
    let settings = settings(dir.path(), 1, 4, 1);
    let record = std::fs::read_to_string(&settings.slots.record).unwrap();
    let record = record.replace(&sandbox(0).to_string(), "not-a-sandbox");
    std::fs::write(&settings.slots.record, record).unwrap();

    let next = SlotBook::new(
        settings.names.clone(),
        HubTables::new(settings.hub.clone()),
        Arc::new(kernel.clone()),
        Ipam::new(&settings.ipam).unwrap(),
        settings.slots.clone(),
    )
    .unwrap();
    let taken = next.take_over(&[]);
    assert_eq!((taken.stocked, taken.held, taken.doomed), (0, 0, 1));
    assert_eq!(next.ready(), 0);
    assert_eq!(kernel.state.lock().found, [held.tap.as_str().to_owned()]);
}

#[test]
fn slots_of_another_plan_are_queued_for_destruction() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 1, 4, 1);
    refill(&book);
    book.record().unwrap();
    let mut settings = settings(dir.path(), 1, 4, 1);
    settings.slots.plan = "another".to_owned();
    let next = SlotBook::new(
        settings.names.clone(),
        HubTables::new(settings.hub.clone()),
        Arc::new(kernel.clone()),
        Ipam::new(&settings.ipam).unwrap(),
        settings.slots.clone(),
    )
    .unwrap();
    let taken = next.take_over(&[]);
    assert_eq!((taken.stocked, taken.doomed), (0, 1));
    // The refill destroys it once nothing starts, and builds the low watermark.
    std::thread::sleep(Duration::from_millis(120));
    refill(&next);
    std::thread::sleep(Duration::from_millis(120));
    refill(&next);
    assert_eq!(next.returning().1, 0);
    assert_eq!(kernel.state.lock().taps.len(), 1);
}

#[test]
fn a_pooled_process_takes_a_ready_slot_beside_the_stock_and_gives_it_back_unused() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 2, 4, 1);
    refill(&book);
    let pooled = book.take_for_pool().unwrap();
    assert_eq!((book.ready(), book.pooled()), (1, 1));
    // The stock builds its target again: the pooled jail sits beside it.
    refill(&book);
    assert_eq!(book.ready(), 2);
    // A process that ended with no VM gives its slot back as it was.
    book.pooled_returned(pooled.token);
    assert_eq!((book.ready(), book.pooled()), (3, 0));
    // A token given back twice changes nothing.
    book.pooled_returned(pooled.token);
    assert_eq!(book.ready(), 3);
}

/// The stock makes way for a start from its begin to its end, whether it claims a slot or gets
/// one with a pooled process, and for no claim without a start.
#[test]
fn the_stock_makes_way_for_the_whole_of_a_start() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 1, 4, 1);
    refill(&book);
    let pooled = book.take_for_pool().unwrap();
    refill(&book);
    let waiting = |book: &SlotBook| book.book.lock().stock.may_destroy(Instant::now());
    // A build of warm stock claims with no start.
    book.claim(sandbox(0), 1, Instant::now()).unwrap();
    assert!(waiting(&book));
    std::thread::sleep(Duration::from_millis(120));
    book.starts().began();
    book.take_pooled(sandbox(1), 1, pooled.token).unwrap();
    assert!(!waiting(&book));
    std::thread::sleep(Duration::from_millis(120));
    assert!(!waiting(&book), "it still runs");
    book.starts().ended();
    std::thread::sleep(Duration::from_millis(120));
    assert!(waiting(&book));
}

#[test]
fn a_run_takes_its_pooled_processs_slot_unless_it_holds_one_already() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 2, 4, 1);
    refill(&book);
    let first = book.take_for_pool().unwrap();
    let second = book.take_for_pool().unwrap();
    let claimed = book.take_pooled(sandbox(0), 1, first.token).unwrap();
    assert_eq!(book.claimed(&sandbox(0)).unwrap(), (1, claimed.clone()));
    // The lend finds the run's slot: a claim of the same run answers it.
    assert_eq!(book.claim(sandbox(0), 1, Instant::now()).unwrap(), claimed);
    // The run holds a slot: another pooled slot is refused and stays the pool's.
    assert!(book.take_pooled(sandbox(0), 1, second.token).is_none());
    assert_eq!(book.pooled(), 1);
    // A token no pooled slot has is refused.
    assert!(book.take_pooled(sandbox(1), 1, first.token).is_none());
    // A later run of the sandbox takes it, its earlier run's slot given back.
    assert!(book.take_pooled(sandbox(0), 2, second.token).is_some());
    assert_eq!(book.held(), 1);
    assert_eq!(book.pooled(), 0);
}

#[test]
fn the_stop_records_a_pooled_processs_slot_as_stocked() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 1, 4, 1);
    refill(&book);
    let pooled = book.take_for_pool().unwrap();
    assert_eq!(book.ready(), 0);
    assert_eq!(book.record().unwrap(), 1);
    // The stock ends after the record: its process's slot coming back changes nothing.
    book.pooled_returned(pooled.token);
    let settings = settings(dir.path(), 1, 4, 1);
    let next = SlotBook::new(
        settings.names.clone(),
        HubTables::new(settings.hub.clone()),
        Arc::new(kernel.clone()),
        Ipam::new(&settings.ipam).unwrap(),
        settings.slots.clone(),
    )
    .unwrap();
    let taken = next.take_over(&[]);
    assert_eq!((taken.stocked, taken.held), (1, 0));
}

#[derive(Default)]
struct Recorded(parking_lot::Mutex<Vec<agentrun_node_channel::net::v1::ToNet>>);

impl agentrun_node::subsystems::NetLink for Recorded {
    fn send(&self, message: agentrun_node_channel::net::v1::ToNet) {
        self.0.lock().push(message);
    }
}

#[test]
fn a_restarted_process_states_the_slots_its_runs_hold_again_so_restated_admits_name_their_hub() {
    use agentrun_node::subsystems::{EgressAdmission, NetLink, NetPlane, NetworkPlane as _};
    use agentrun_node_channel::net::v1 as wire;

    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 1, 4, 1);
    refill(&book);
    let held = book.claim(sandbox(0), 3, Instant::now()).unwrap();
    assert_eq!(book.record().unwrap(), 1);

    // The next process takes the held slot over and restates the run's open admission before
    // the run claims anything.
    let settings = settings(dir.path(), 1, 4, 1);
    let next = SlotBook::new(
        settings.names.clone(),
        HubTables::new(settings.hub.clone()),
        Arc::new(kernel.clone()),
        Ipam::new(&settings.ipam).unwrap(),
        settings.slots.clone(),
    )
    .unwrap();
    assert_eq!(next.take_over(&[]).held, 1);
    let hub = dir.path().join("arhub");
    std::fs::write(&hub, b"").unwrap();
    let link = Arc::new(Recorded::default());
    let net = Arc::new(NetPlane::new(
        dir.path(),
        Arc::clone(&link) as Arc<dyn NetLink>,
    ));
    let topology = crate::topology::SlotTopology::new(
        &agentrun_node_config::NodeConfiguration::default(),
        agentrun_identity::NodeId::parse("node1").unwrap(),
        Arc::clone(&net),
    )
    .with_hub_path(hub.clone());
    let last_admit = || {
        link.0
            .lock()
            .iter()
            .rev()
            .find_map(|message| match message.message.clone() {
                Some(wire::to_net::Message::Admit(admit)) => Some(admit),
                _ => None,
            })
            .unwrap()
    };

    net.admit(&EgressAdmission {
        sandbox: sandbox(0),
        epoch: 1,
        mark: 0x4000_0001,
        generation: 3,
        admission: 1,
        policy_digest: "sha256:00".into(),
        forwards: Vec::new(),
        exports: None,
        flows: None,
        group: None,
    })
    .unwrap();
    assert!(last_admit().jail.is_none(), "no slot is stated yet");

    assert_eq!(crate::native::state_held_slots(&next, &topology), 1);
    assert!(topology.slot_known(&sandbox(0)));
    let admit = last_admit();
    assert_eq!(admit.jail, crate::topology::namespace_identity(&hub));
    assert_eq!(admit.interface, held.tap.as_str());
    // The run's claim of the slot it held finds it stated already.
    assert_eq!(next.claimed(&sandbox(0)).unwrap().0, 3);
}

#[test]
fn a_released_slot_waits_for_the_exit_of_the_vmm_launched_for_its_run() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 0, 4, 1);
    book.claim(sandbox(0), 1, Instant::now()).unwrap();
    book.lend(&sandbox(0)).unwrap().unwrap();
    book.vmm_launched(&sandbox(0), 1, vmm(1));
    book.release(&sandbox(0), 1).unwrap();
    refill(&book);
    assert_eq!(book.returning().0, 1, "released, its VMM still exiting");
    assert_eq!(book.exiting(), 1);
    // An exit of another VMM, or of the same VMM at another run, is not its exit.
    book.vmm_exited(&sandbox(0), 1, vmm(2));
    book.vmm_exited(&sandbox(0), 2, vmm(1));
    assert_eq!(book.exiting(), 1);
    book.vmm_exited(&sandbox(0), 1, vmm(1));
    assert_eq!(book.exiting(), 0);
    let built = book.ready();
    refill(&book);
    assert_eq!(book.returning().0, 0);
    assert_eq!(book.ready(), built + 1, "recycled into the stock");
}

#[test]
fn a_lend_whose_start_launched_no_vmm_holds_no_released_slot_back() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    book.claim(sandbox(0), 1, Instant::now()).unwrap();
    book.lend(&sandbox(0)).unwrap().unwrap();
    book.release(&sandbox(0), 1).unwrap();
    assert_eq!(book.exiting(), 0);
    refill(&book);
    assert_eq!(book.ready(), 1, "recycled, not destroyed");
    assert!(kernel.state.lock().hub.contains(&"a slot's recycle"));
}

#[test]
fn a_slot_whose_vmms_exited_before_its_release_is_ready_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 0, 4, 1);
    book.claim(sandbox(0), 1, Instant::now()).unwrap();
    book.vmm_launched(&sandbox(0), 1, vmm(1));
    book.vmm_launched(&sandbox(0), 1, vmm(2));
    // A launch told twice counts once.
    book.vmm_launched(&sandbox(0), 1, vmm(2));
    book.vmm_exited(&sandbox(0), 1, vmm(1));
    book.release(&sandbox(0), 1).unwrap();
    assert_eq!(book.exiting(), 1, "the second VMM still holds the queue");
    book.vmm_exited(&sandbox(0), 1, vmm(2));
    assert_eq!(book.exiting(), 0);
    refill(&book);
    assert_eq!(book.ready(), 1);
    // An exit told again changes nothing.
    book.vmm_exited(&sandbox(0), 1, vmm(2));
    assert_eq!((book.exiting(), book.ready()), (0, 1));
}

#[test]
fn a_launch_of_another_run_or_of_a_sandbox_with_no_slot_is_not_counted() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 0, 4, 1);
    book.claim(sandbox(0), 2, Instant::now()).unwrap();
    book.vmm_launched(&sandbox(1), 1, vmm(1));
    book.vmm_launched(&sandbox(0), 1, vmm(2));
    book.release(&sandbox(0), 2).unwrap();
    assert_eq!(book.exiting(), 0);
    refill(&book);
    assert_eq!(book.ready(), 1);
}

#[test]
fn each_runs_slot_waits_for_its_own_vmms_whatever_the_order_of_their_exits() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 0, 4, 2);
    book.claim(sandbox(0), 1, Instant::now()).unwrap();
    book.vmm_launched(&sandbox(0), 1, vmm(1));
    // The next run gives run 1's slot back while its VMM still exits.
    book.claim(sandbox(0), 2, Instant::now()).unwrap();
    assert_eq!((book.exiting(), book.returning().0), (1, 1));
    book.vmm_launched(&sandbox(0), 2, vmm(2));
    // Run 2's VMM exiting does not free run 1's slot.
    book.vmm_exited(&sandbox(0), 2, vmm(2));
    assert_eq!(book.exiting(), 1);
    book.vmm_exited(&sandbox(0), 1, vmm(1));
    assert_eq!(book.exiting(), 0);
    refill(&book);
    assert_eq!(book.returning().0, 0);
    book.vmm_launched(&sandbox(0), 2, vmm(3));
    book.release(&sandbox(0), 2).unwrap();
    assert_eq!(book.exiting(), 1);
}

#[test]
fn a_held_slot_whose_vmm_runs_on_is_taken_over_unattached_and_its_queue_taken_back() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    let held = book.claim(sandbox(0), 3, Instant::now()).unwrap();
    book.record().unwrap();
    // The adopted VMM still holds the TAP's one queue.
    kernel
        .state
        .lock()
        .busy
        .insert(held.tap.as_str().to_owned());
    let next = next_book(dir.path(), &kernel);
    let taken = next.take_over(&[]);
    assert_eq!((taken.held, taken.refused), (1, 0));
    {
        let state = kernel.state.lock();
        assert_eq!((state.found.len(), state.attached.len()), (1, 0));
    }
    // Its admission is restated, so the slot can be recycled once that is retired.
    next.opened(&sandbox(0), (1, 0x8000_0001));
    next.vmm_launched(&sandbox(0), 3, vmm(1));
    assert!(
        !next.take_back(&sandbox(0), 2, copy()).unwrap(),
        "another run's"
    );
    assert!(next.take_back(&sandbox(0), 3, copy()).unwrap());
    assert!(
        !next.take_back(&sandbox(0), 3, copy()).unwrap(),
        "held already"
    );
    assert_eq!(kernel.state.lock().taken_back, 1);
    // The run's next VMM is lent the queue taken back, with no attach.
    next.lend(&sandbox(0)).unwrap().unwrap();
    next.release(&sandbox(0), 3).unwrap();
    assert_eq!(next.exiting(), 1, "the adopted VMM is waited for");
    next.vmm_exited(&sandbox(0), 3, vmm(1));
    kernel.state.lock().busy.clear();
    refill(&next);
    assert_eq!(next.ready(), 1);
    let state = kernel.state.lock();
    assert_eq!(
        (state.made, state.attached.len()),
        (1, 0),
        "recycled, never attached"
    );
}

#[test]
fn a_held_slot_with_no_queue_taken_back_attaches_once_no_vmm_holds_its_queue() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    let held = book.claim(sandbox(0), 3, Instant::now()).unwrap();
    book.record().unwrap();
    kernel
        .state
        .lock()
        .busy
        .insert(held.tap.as_str().to_owned());
    let next = next_book(dir.path(), &kernel);
    assert_eq!(next.take_over(&[]).held, 1);
    next.opened(&sandbox(0), (1, 0x8000_0001));
    next.vmm_launched(&sandbox(0), 3, vmm(1));
    assert!(
        next.lend(&sandbox(0)).unwrap().is_err(),
        "a lend while the adopted VMM holds the queue"
    );
    next.release(&sandbox(0), 3).unwrap();
    next.vmm_exited(&sandbox(0), 3, vmm(1));
    kernel.state.lock().busy.clear();
    refill(&next);
    assert_eq!(next.ready(), 1);
    assert_eq!(
        kernel.state.lock().attached.len(),
        1,
        "attached at the recycle"
    );
}

#[test]
fn a_slot_whose_queue_is_not_lent_to_the_pool_is_destroyed() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 1, 4, 1);
    refill(&book);
    assert_eq!(book.ready(), 1);
    let tap = kernel.state.lock().taps.iter().next().cloned().unwrap();
    kernel.state.lock().fail_lends = 1;
    assert!(book.take_for_pool().is_none());
    assert_eq!((book.ready(), book.pooled()), (0, 0));
    assert_eq!(book.returning().1, 1, "queued for destruction");
    refill(&book);
    assert!(!kernel.state.lock().taps.contains(&tap), "its TAP is gone");
}

/// What the store says of the slot run `run` of sandbox `n` holds in `book`.
fn stands(book: &SlotBook, n: u8, run: u64) -> StandingSlot {
    StandingSlot {
        sandbox: sandbox(n),
        generation: run,
        slot: book.held_slot(&sandbox(n), run).unwrap(),
    }
}

#[test]
fn a_killed_process_s_held_slots_are_taken_over_by_the_store_and_its_stock_goes() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 2, 4, 1);
    refill(&book);
    let held = book.claim(sandbox(0), 3, Instant::now()).unwrap();
    refill(&book);
    let standing = [stands(&book, 0, 3)];
    assert!(book.held_slot(&sandbox(0), 2).is_none(), "another run's");
    // Killed: nothing is recorded, and the adopted VMM still holds the TAP's one queue.
    drop(book);
    kernel
        .state
        .lock()
        .busy
        .insert(held.tap.as_str().to_owned());

    let next = next_book(dir.path(), &kernel);
    let taken = next.take_over(&standing);
    assert_eq!(
        (taken.stocked, taken.held, taken.refused, taken.strays),
        (0, 1, 0, 2)
    );
    assert_eq!(
        taken.elements.len(),
        1,
        "the hub is sealed to the held slot"
    );
    assert_eq!(next.claimed(&sandbox(0)).unwrap(), (3, held.clone()));
    next.vmm_launched(&sandbox(0), 3, vmm(1));
    assert!(next.take_back(&sandbox(0), 3, copy()).unwrap());
    // The stock is built anew, and the TAPs no slot accounts for go one a pace.
    let until = Instant::now() + Duration::from_secs(10);
    while kernel.state.lock().taps.len() > 2 && Instant::now() < until {
        std::thread::sleep(next.work_once());
    }
    let taps = kernel.state.lock().taps.clone();
    assert_eq!(taps.len(), 2, "the held slot's and the stocked one's");
    assert!(taps.contains(held.tap.as_str()));
    assert_eq!(next.ready(), 1);
}

#[test]
fn the_record_of_a_stop_is_believed_before_the_store_and_one_tap_serves_one_slot() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    let held = book.claim(sandbox(0), 3, Instant::now()).unwrap();
    let mut standing = [stands(&book, 0, 3), stands(&book, 0, 3)];
    // Another run whose record names the same TAP under a generation of its own.
    standing[1].sandbox = sandbox(1);
    standing[1].slot.zone += 1;
    standing[1].slot.subnet += 1;
    book.record().unwrap();
    let next = next_book(dir.path(), &kernel);
    let taken = next.take_over(&standing);
    assert_eq!((taken.held, taken.refused, taken.strays), (1, 0, 0));

    // With no record the store alone speaks.
    let last = next_book(dir.path(), &kernel);
    let taken = last.take_over(&standing);
    assert_eq!((taken.held, taken.refused, taken.strays), (1, 1, 0));
    assert_eq!(last.claimed(&sandbox(0)).unwrap(), (3, held));
    assert!(last.claimed(&sandbox(1)).is_none());
}

#[test]
fn a_standing_slot_of_another_plan_is_destroyed() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    book.claim(sandbox(0), 3, Instant::now()).unwrap();
    let mut standing = [stands(&book, 0, 3)];
    standing[0].slot.plan = "another".to_owned();
    drop(book);
    let next = next_book(dir.path(), &kernel);
    let taken = next.take_over(&standing);
    assert_eq!((taken.held, taken.doomed, taken.strays), (0, 1, 0));
}

#[test]
fn a_start_whose_purge_meets_an_entry_that_stays_holds_back_what_it_names() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    let address: std::net::Ipv4Addr = "10.240.0.3".parse().unwrap();
    let stuck = [Remnant::Zone(1), Remnant::Source(address.into())];
    kernel.state.lock().stuck.extend(stuck);
    crate::native::purge_stale(&book, &kernel).unwrap();
    assert_eq!(book.set_apart(), 2);
    let given = book.claim(sandbox(0), 1, Instant::now()).unwrap();
    assert_ne!(given.generation.zone.get(), 1);
    assert_ne!(given.generation.transit_v4, Some(address));
}

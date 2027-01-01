#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::{BackendId, BackendKind, SandboxId};
use agentrun_net::{Halved, HubTables, Ipam};
use agentrun_node::StandingSlot;

use super::SlotBook;
use crate::native::testkit::{FakeKernel, settings};

impl SlotBook {
    /// Retires `count` new generations, as steps leave them.
    pub(crate) fn leave(&self, count: usize, dirty: bool) {
        for _ in 0..count {
            let generation = self.allocate().unwrap();
            self.retire(&mut self.book.lock(), generation, dirty);
        }
    }
}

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
        if book.work_once() != Some(Duration::ZERO) {
            return;
        }
    }
}

/// The released slots that wait for something, and the slots that wait for their destruction.
fn returning(book: &SlotBook) -> (usize, usize) {
    let counts = book.counts();
    (counts.released, counts.doomed)
}

fn book_of(book: &SlotBook) -> parking_lot::MutexGuard<'_, super::Book> {
    book.book.lock()
}

/// Takes every permit for a start to build its own slot: starts wait for the workers.
fn no_own_builds(book: &SlotBook) {
    while book_of(book).stock.inline_permit() {}
}

/// How many VMMs of released slots are waited for.
fn exiting(book: &SlotBook) -> usize {
    book.book.lock().exiting.len()
}

/// How often the hub was asked for `what`.
fn asked(kernel: &FakeKernel, what: &str) -> usize {
    let state = kernel.state.lock();
    state.hub.iter().filter(|done| **done == what).count()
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
    assert!(kernel.state.lock().taps.contains_key(claimed.tap.as_str()));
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
    let (book, _kernel) = book(dir.path(), 0, 4, 1);
    no_own_builds(&book);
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
    let (book, _kernel) = book(dir.path(), 0, 4, 1);
    no_own_builds(&book);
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
    assert_eq!(book.release(&sandbox(0), 1), Some(claimed.generation));
    assert_eq!(
        returning(&book).0,
        1,
        "released, waiting for the confirmation"
    );
    // Not ready: the refill builds the low watermark again instead.
    refill(&book);
    assert_eq!(returning(&book).0, 1);
    book.retired((1, 0x8000_0001));
    refill(&book);
    assert_eq!(returning(&book).0, 0);
    assert!(kernel.state.lock().hub.contains(&"a slot's recycle"));
    // The recycled slot is stocked under a new generation; the old one waits for the sweep.
    assert_eq!(book.sweeping(), 1);
    assert!(kernel.state.lock().taps.contains_key(claimed.tap.as_str()));
}

#[test]
fn a_release_with_no_admission_is_ready_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 0, 4, 1);
    book.claim(sandbox(0), 1, Instant::now()).unwrap();
    book.release(&sandbox(0), 1).unwrap();
    refill(&book);
    assert_eq!(returning(&book).0, 0);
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
    assert!(!kernel.state.lock().taps.contains_key(claimed.tap.as_str()));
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
    assert_eq!(returning(&book).0, 1);
}

#[test]
fn a_failed_build_retires_its_generation_and_backs_off() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 1, 4, 1);
    kernel.state.lock().fail_taps = 1;
    assert_eq!(book.work_once(), Some(Duration::ZERO), "the step failed");
    let pause = book.work_once().unwrap();
    assert!(pause > Duration::ZERO, "the next build waits");
    assert_eq!(book.ready(), 0);
    assert_eq!(book.sweeping(), 1);
    std::thread::sleep(pause);
    refill(&book);
    assert_eq!(book.ready(), 1);
}

#[test]
fn a_sweep_pass_is_due_for_aged_generations_and_a_failed_one_puts_them_back() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    kernel.state.lock().fail_taps = 1;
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
    let took = Duration::from_millis(7);
    book.pass_ended(
        &Halved {
            done: Vec::new(),
            alone: Vec::new(),
            again: generations.clone(),
        },
        took,
    );
    assert_eq!(book.sweeping(), 1, "a failed pass puts them back");
    let last = book.state().sweep.last.unwrap();
    assert_eq!((last.taken, last.left, last.took_ms), (1, 1, 7));
    book.book.lock().pool_spent = true;
    assert!(book.sweep_due().is_none(), "and not for the next moment");
    std::thread::sleep(agentrun_net::SWEEP_RETRY);
    let generations = book.sweep_due().unwrap();
    book.pass_ended(
        &Halved {
            done: generations,
            alone: Vec::new(),
            again: Vec::new(),
        },
        took,
    );
    assert_eq!(book.sweeping(), 0);
    let sweep = book.state().sweep;
    assert_eq!(sweep.last.map(|last| (last.taken, last.left)), Some((1, 0)));
    assert_eq!((sweep.waiting, sweep.oldest_secs), (0, None));
}

#[test]
fn an_operator_reads_the_stock_and_pages_through_the_held_slots() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _) = book(dir.path(), 2, 8, 1);
    refill(&book);
    let before = book.state();
    assert!(before.hub.starts_with("arhub-"), "{}", before.hub);
    assert_eq!((before.stock.ready, before.stock.target), (2, 2));
    assert_eq!((before.stock.held, before.addresses.in_use), (0, 2));
    assert_eq!(before.sweep.last, None);
    assert!(book.held_page(None, 10).is_empty());

    let mut holders: Vec<_> = (0..3).map(sandbox).collect();
    for (run, holder) in holders.iter().enumerate() {
        let until = Instant::now() + Duration::from_secs(20);
        book.claim(*holder, run as u64, until).unwrap();
    }
    let state = book.state();
    assert_eq!(state.stock.held, 3);
    assert!(state.taken.ready + state.taken.built >= before.taken.ready + before.taken.built + 3);
    assert_eq!(
        state.addresses.in_use,
        (state.stock.held + state.stock.ready) as u64
    );

    holders.sort();
    let first = book.held_page(None, 2);
    let rest = book.held_page(Some(first[1].sandbox), 2);
    let paged: Vec<_> = first.iter().chain(&rest).map(|slot| slot.sandbox).collect();
    assert_eq!(paged, holders);
    let slot = book.held_slot(&first[0].sandbox, first[0].run).unwrap();
    assert_eq!(
        (slot.tap, slot.zone, slot.subnet),
        (first[0].tap.clone(), first[0].zone, first[0].subnet)
    );
    // A page goes on after a sandbox that gave its slot back meanwhile.
    book.release(&first[1].sandbox, first[1].run).unwrap();
    assert_eq!(book.held_page(Some(first[1].sandbox), 2), rest);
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
    let taken = next.take_over(&[]).unwrap();
    assert_eq!(
        (taken.stocked, taken.held, taken.doomed, taken.refused),
        (1, 1, 0, 0)
    );
    assert_eq!(taken.elements.len(), 2);
    assert!(!settings.slots.record.exists(), "the record is read once");
    assert_eq!(next.claimed(&sandbox(0)).unwrap(), (3, held.clone()));
    // Nothing is attached by the takeover itself: a refill worker attaches the stocked slot's
    // queue, and nobody the held one's, whose VMM may still hold it.
    assert_eq!((next.ready(), next.counts().attaching), (0, 1));
    assert!(kernel.state.lock().attached.is_empty());
    assert_eq!(next.work_once(), Some(Duration::ZERO));
    assert_eq!((next.ready(), next.counts().attaching), (1, 0));
    let attached = kernel.state.lock().attached.clone();
    assert_eq!(attached.len(), 1);
    assert_ne!(attached[0], held.tap.as_str());
    // A second takeover finds nothing.
    assert_eq!(next.take_over(&[]).unwrap().stocked, 0);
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
    assert_eq!(next.take_over(&[]).unwrap().held, 2);
    next.opened(&sandbox(0), (1, 0x8000_0001));
    for n in 0..2 {
        assert!(next.release(&sandbox(n), 1).is_some());
    }
    next.retired((1, 0x8000_0001));
    refill(&next);
    let recycled = |kernel: &FakeKernel| asked(kernel, "a slot's recycle");
    assert_eq!((recycled(&kernel), returning(&next).0), (1, 1));
    // A confirmation of an admission that nobody knows to be its own changes nothing.
    next.retired((1, 0x8000_0002));
    refill(&next);
    assert_eq!((recycled(&kernel), returning(&next).0), (1, 1));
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
    let taken = next.take_over(&[]).unwrap();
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
    let taken = next.take_over(&[]).unwrap();
    assert_eq!((taken.stocked, taken.doomed), (0, 1));
    // It is destroyed, and the low watermark built.
    refill(&next);
    assert_eq!(returning(&next).1, 0);
    assert_eq!(kernel.state.lock().taps.len(), 1);
    // Its elements went with it, so the sweep asks for none.
    book_of(&next).pool_spent = true;
    let retired = next.sweep_due().unwrap();
    assert!(retired.iter().all(|retired| !retired.dirty), "{retired:?}");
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

/// A slot taken for a pooled process makes way for a start; the start's own claims do not.
#[test]
fn no_slot_goes_to_a_pooled_process_that_a_waiting_start_needs() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 1, 4, 1);
    refill(&book);
    book_of(&book).waiting = 1;
    assert!(book.take_for_pool().is_none());
    book_of(&book).waiting = 0;
    assert!(book.take_for_pool().is_some());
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

/// A closed book gives out nothing, and takes back what the pooled processes held: their slots
/// are stocked for the next process, and one whose process has not ended is destroyed.
#[test]
fn a_pooled_processs_slot_is_recorded_stocked_once_it_came_back() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 2, 4, 1);
    refill(&book);
    let ended = book.take_for_pool().unwrap();
    let _runs_on = book.take_for_pool().unwrap();
    refill(&book);
    book.close();
    assert!(book.take_for_pool().is_none());
    let refused = book.claim(sandbox(0), 1, Instant::now() + Duration::from_secs(5));
    assert!(refused.unwrap_err().to_string().contains("stopping"));
    book.pooled_returned(ended.token);
    assert_eq!(book.record().unwrap(), 4);
    let next = next_book(dir.path(), &kernel);
    let taken = next.take_over(&[]).unwrap();
    assert_eq!((taken.stocked, taken.held, taken.doomed), (3, 0, 1));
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
    assert_eq!(next.take_over(&[]).unwrap().held, 1);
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
    assert_eq!(returning(&book).0, 1, "released, its VMM still exiting");
    assert_eq!(exiting(&book), 1);
    // An exit of another VMM is not its exit.
    book.vmm_exited(&sandbox(0), 1, vmm(2));
    assert_eq!(exiting(&book), 1);
    book.vmm_exited(&sandbox(0), 1, vmm(1));
    assert_eq!(exiting(&book), 0);
    let built = book.ready();
    refill(&book);
    assert_eq!(returning(&book).0, 0);
    assert_eq!(book.ready(), built + 1, "recycled into the stock");
}

#[test]
fn a_lend_whose_start_launched_no_vmm_holds_no_released_slot_back() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    book.claim(sandbox(0), 1, Instant::now()).unwrap();
    book.lend(&sandbox(0)).unwrap().unwrap();
    book.release(&sandbox(0), 1).unwrap();
    assert_eq!(exiting(&book), 0);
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
    assert_eq!(exiting(&book), 1, "the second VMM still holds the queue");
    book.vmm_exited(&sandbox(0), 1, vmm(2));
    assert_eq!(exiting(&book), 0);
    refill(&book);
    assert_eq!(book.ready(), 1);
    // An exit told again changes nothing.
    book.vmm_exited(&sandbox(0), 1, vmm(2));
    assert_eq!((exiting(&book), book.ready()), (0, 1));
}

#[test]
fn a_launch_of_another_run_or_of_a_sandbox_with_no_slot_is_not_counted() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 0, 4, 1);
    book.claim(sandbox(0), 2, Instant::now()).unwrap();
    book.vmm_launched(&sandbox(1), 1, vmm(1));
    book.vmm_launched(&sandbox(0), 1, vmm(2));
    book.release(&sandbox(0), 2).unwrap();
    assert_eq!(exiting(&book), 0);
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
    assert_eq!((exiting(&book), returning(&book).0), (1, 1));
    book.vmm_launched(&sandbox(0), 2, vmm(2));
    // Run 2's VMM exiting does not free run 1's slot.
    book.vmm_exited(&sandbox(0), 2, vmm(2));
    assert_eq!(exiting(&book), 1);
    book.vmm_exited(&sandbox(0), 1, vmm(1));
    assert_eq!(exiting(&book), 0);
    refill(&book);
    assert_eq!(returning(&book).0, 0);
    book.vmm_launched(&sandbox(0), 2, vmm(3));
    book.release(&sandbox(0), 2).unwrap();
    assert_eq!(exiting(&book), 1);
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
    let taken = next.take_over(&[]).unwrap();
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
    next.retired((1, 0x8000_0001));
    assert_eq!(exiting(&next), 1, "the adopted VMM is waited for");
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
    assert_eq!(next.take_over(&[]).unwrap().held, 1);
    next.opened(&sandbox(0), (1, 0x8000_0001));
    next.vmm_launched(&sandbox(0), 3, vmm(1));
    assert!(
        next.lend(&sandbox(0)).unwrap().is_err(),
        "a lend while the adopted VMM holds the queue"
    );
    next.release(&sandbox(0), 3).unwrap();
    next.retired((1, 0x8000_0001));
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
    let tap = kernel.state.lock().taps.keys().next().cloned().unwrap();
    kernel.state.lock().fail_lends = 1;
    assert!(book.take_for_pool().is_none());
    assert_eq!((book.ready(), book.pooled()), (0, 0));
    assert_eq!(returning(&book).1, 1, "queued for destruction");
    refill(&book);
    assert!(
        !kernel.state.lock().taps.contains_key(&tap),
        "its TAP is gone"
    );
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
    let taken = next.take_over(&standing).unwrap();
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
    // The stock is built anew, and the TAPs no slot accounts for go.
    let until = Instant::now() + Duration::from_secs(10);
    while kernel.state.lock().taps.len() != 2 && Instant::now() < until {
        std::thread::sleep(next.work_once().unwrap_or_default());
    }
    let taps = kernel.state.lock().taps.clone();
    assert_eq!(taps.len(), 2, "the held slot's and the stocked one's");
    assert!(taps.contains_key(held.tap.as_str()));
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
    let taken = next.take_over(&standing).unwrap();
    assert_eq!((taken.held, taken.refused, taken.strays), (1, 0, 0));

    // With no record the store alone speaks.
    let last = next_book(dir.path(), &kernel);
    let taken = last.take_over(&standing).unwrap();
    assert_eq!((taken.held, taken.refused, taken.strays), (1, 1, 0));
    assert_eq!(last.claimed(&sandbox(0)).unwrap(), (3, held));
    assert!(last.claimed(&sandbox(1)).is_none());
}

/// A run whose slot was built by another plan keeps its network until it ends, and no other run
/// gets the slot after it.
#[test]
fn a_standing_slot_of_another_plan_serves_its_run_and_is_destroyed_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    let held = book.claim(sandbox(0), 3, Instant::now()).unwrap();
    let mut standing = [stands(&book, 0, 3)];
    standing[0].slot.plan = "another".to_owned();
    drop(book);
    let next = next_book(dir.path(), &kernel);
    let taken = next.take_over(&standing).unwrap();
    assert_eq!((taken.held, taken.doomed, taken.strays), (1, 0, 0));
    assert_eq!(taken.elements.len(), 1);
    assert_eq!(next.claimed(&sandbox(0)).unwrap(), (3, held.clone()));
    next.release(&sandbox(0), 3).unwrap();
    assert_eq!(returning(&next), (0, 1));
    refill(&next);
    assert_eq!(asked(&kernel, "a slot's recycle"), 0);
    assert!(!kernel.state.lock().taps.contains_key(held.tap.as_str()));
}

#[test]
fn a_start_whose_purge_meets_an_entry_that_stays_holds_back_what_it_names() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    kernel.state.lock().stuck.insert(1);
    crate::native::purge_stale(&book, &kernel).unwrap();
    assert_eq!(book.set_apart(), 1);
    let given = book.claim(sandbox(0), 1, Instant::now()).unwrap();
    assert_ne!(given.generation.zone.get(), 1);
}

/// Two claims of one run are one: the second waits for what the first gets.
#[test]
fn two_claims_of_one_run_get_one_slot() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 4);
    kernel.state.lock().slow_hub = Some(("a slot's build", Duration::from_millis(30)));
    let claimed: Vec<_> = std::thread::scope(|scope| {
        let claims: Vec<_> = (0..4)
            .map(|_| {
                scope.spawn(|| {
                    book.claim(sandbox(0), 1, Instant::now() + Duration::from_secs(5))
                        .unwrap()
                })
            })
            .collect();
        let ended = claims.into_iter().map(|claim| claim.join().unwrap());
        ended.collect()
    });
    assert!(claimed.iter().all(|slot| *slot == claimed[0]));
    assert_eq!((book.held(), kernel.state.lock().made), (1, 1));
}

/// A run that ends while its claim still builds gets no slot, and the slot is stocked: no guest
/// used it.
#[test]
fn a_run_released_while_it_claims_leaves_its_slot_to_the_stock() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    kernel.state.lock().slow_hub = Some(("a slot's build", Duration::from_millis(60)));
    std::thread::scope(|scope| {
        let claim = scope.spawn(|| {
            book.claim(sandbox(0), 1, Instant::now() + Duration::from_secs(5))
                .unwrap_err()
        });
        while kernel.state.lock().slow.0 == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        assert_eq!(book.release(&sandbox(0), 1), None);
        let error = claim.join().unwrap().to_string();
        assert!(error.contains("was released while it waited"), "{error}");
    });
    assert_eq!((book.held(), book.ready()), (0, 1));
}

#[test]
fn an_earlier_run_is_refused_the_slot_of_the_run_after_it() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 0, 4, 1);
    let held = book.claim(sandbox(0), 2, Instant::now()).unwrap();
    let error = book.claim(sandbox(0), 1, Instant::now()).unwrap_err();
    assert!(error.to_string().contains("a later run"), "{error}");
    assert_eq!(book.claimed(&sandbox(0)).unwrap(), (2, held.clone()));
    assert!(book.held_claim(&sandbox(0), 1).is_err());
    assert_eq!(book.held_claim(&sandbox(0), 2).unwrap(), held);
    assert!(book.held_claim(&sandbox(1), 1).is_err());
}

/// A start whose own build failed is not refused for it: it builds again before its deadline.
#[test]
fn a_claim_whose_own_build_failed_builds_again() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    kernel.state.lock().fail_taps = 1;
    let until = Instant::now() + Duration::from_secs(5);
    assert!(book.claim(sandbox(0), 1, until).is_ok());
    // One that has no time left says what failed.
    kernel.state.lock().fail_taps = 1;
    let error = book.claim(sandbox(1), 1, Instant::now()).unwrap_err();
    assert!(error.to_string().contains("no TAP"), "{error}");
}

/// A step that panics costs its slot and no more: its thread goes on, what it held is accounted
/// for, and a TAP it may have made is removed.
#[test]
fn a_step_that_panics_loses_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 1, 4, 1);
    kernel.state.lock().panic_taps = true;
    assert_eq!(book.work_once(), Some(Duration::ZERO));
    let counts = book.counts();
    assert_eq!((counts.ready, counts.strays), (0, 1));
    let pools = book_of(&book).ipam.counts();
    assert_eq!((pools.live, pools.sweeping), (0, 1));
    kernel.state.lock().panic_taps = false;
    let until = Instant::now() + Duration::from_secs(10);
    while (book.ready(), book.counts().strays) != (1, 0) && Instant::now() < until {
        std::thread::sleep(book.work_once().unwrap_or_default());
    }
    assert_eq!((book.ready(), book.counts().strays), (1, 0));
}

/// A TAP that is not removed is no slot's any more, and is removed later.
#[test]
fn a_tap_that_stays_is_removed_by_a_later_try() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    let tap = book.claim(sandbox(0), 1, Instant::now()).unwrap().tap;
    {
        let mut state = kernel.state.lock();
        state.fail_hub = Some("a slot's recycle");
        state.fail_removals = 1;
    }
    book.release(&sandbox(0), 1).unwrap();
    let stands = || kernel.state.lock().taps.contains_key(tap.as_str());
    let until = Instant::now() + Duration::from_secs(20);
    while stands() && Instant::now() < until {
        let pause = book.work_once().unwrap_or_default();
        std::thread::sleep(pause.min(Duration::from_millis(50)));
    }
    assert!(!stands());
    let counts = book.counts();
    assert_eq!((counts.doomed, counts.strays), (0, 0));
    assert_eq!(book_of(&book).ipam.counts().live, counts.ready as u64);
}

/// A stocked slot whose queue does not attach is destroyed, and one that another process holds is
/// waited for.
#[test]
fn a_stocked_slot_taken_over_is_ready_only_with_its_queue() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 1, 4, 1);
    refill(&book);
    let tap = kernel.state.lock().taps.keys().next().cloned().unwrap();
    book.record().unwrap();
    kernel.state.lock().busy.insert(tap.clone());
    let next = next_book(dir.path(), &kernel);
    assert_eq!(next.take_over(&[]).unwrap().stocked, 1);
    assert_eq!(next.work_once(), Some(Duration::ZERO));
    assert_eq!((next.ready(), next.counts().attaching), (0, 1));
    kernel.state.lock().busy.clear();
    let until = Instant::now() + Duration::from_secs(10);
    while next.counts().attaching > 0 && Instant::now() < until {
        std::thread::sleep(next.work_once().unwrap_or_default());
    }
    assert!(kernel.state.lock().attached.contains(&tap));

    next.record().unwrap();
    kernel.state.lock().fail_attaches = true;
    let last = next_book(dir.path(), &kernel);
    last.take_over(&[]).unwrap();
    refill(&last);
    assert!(!kernel.state.lock().taps.contains_key(&tap));
}

/// The pools go on where the stopped process was: what it gave back last is given out last.
#[test]
fn the_next_process_gives_out_what_the_last_one_did_not() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 2);
    let first = book.claim(sandbox(0), 1, Instant::now()).unwrap();
    book.claim(sandbox(1), 1, Instant::now()).unwrap();
    let last = book.claimed(&sandbox(1)).unwrap().1;
    book.record().unwrap();
    let next = next_book(dir.path(), &kernel);
    next.take_over(&[]).unwrap();
    let given = next.claim(sandbox(2), 1, Instant::now()).unwrap();
    assert!(given.generation.zone > last.generation.zone);
    assert!(given.generation.subnet > first.generation.subnet);
}

/// The admission of an earlier run closes the gates of that run's slot, and of no later one.
#[test]
fn an_admission_names_the_generation_it_was_opened_on() {
    let dir = tempfile::tempdir().unwrap();
    let (book, _kernel) = book(dir.path(), 0, 4, 2);
    let (old, new) = ((1, 0x8000_0001), (1, 0x8000_0002));
    let first = book.claim(sandbox(0), 1, Instant::now()).unwrap();
    book.opened(&sandbox(0), old);
    let second = book.claim(sandbox(0), 2, Instant::now()).unwrap();
    let of = |key| book.generation_of(&sandbox(0), key);
    assert_eq!(of(old), Some(first.generation));
    // Not opened by this process: the run's own, as long as nothing else is open there.
    assert_eq!(of(new), Some(second.generation));
    book.opened(&sandbox(0), new);
    assert_eq!(of(new), Some(second.generation));
    book.retired(old);
    assert_eq!(of(old), None);
    book.retired(new);
    assert_eq!(of(new), Some(second.generation), "its close is tried again");
}

/// The workers sleep until something happens, and a closed book ends them.
#[test]
fn workers_and_the_sweep_wait_for_events_and_end_with_the_book() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 1, 4, 1);
    no_own_builds(&book);
    std::thread::scope(|scope| {
        for _ in 0..3 {
            scope.spawn(|| book.work());
        }
        let sweep = scope.spawn(|| book.await_sweep());
        let until = Instant::now() + Duration::from_secs(5);
        // Nothing is ready and nothing may be built inline: each claim is served by a worker.
        for n in 0..3 {
            book.claim(sandbox(n), 1, until).unwrap();
        }
        for n in 0..3 {
            book.release(&sandbox(n), 1).unwrap();
        }
        while asked(&kernel, "a slot's recycle") == 0 && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(asked(&kernel, "a slot's recycle") > 0);
        book.close();
        assert!(!sweep.join().unwrap(), "no pass was due");
    });
    let counts = book.counts();
    let slots = counts.ready + counts.released + counts.doomed;
    assert_eq!(book_of(&book).ipam.counts().live, slots as u64);
}

/// What the kernel is asked in a slot's life: each request takes a lock of the host's, which the
/// starts beside it wait for.
#[test]
fn a_slot_asks_the_kernel_no_more_than_it_needs() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 1, 4, 1);
    let requests = || {
        let state = kernel.state.lock();
        (state.made, state.hub.len(), state.root.len())
    };
    refill(&book);
    assert_eq!(
        requests(),
        (1, 1, 0),
        "a TAP, and its rows in one transaction"
    );
    // A run takes the slot with no request, and the stock is filled behind it.
    book.claim(sandbox(0), 1, Instant::now()).unwrap();
    assert_eq!(requests(), (1, 1, 0));
    refill(&book);
    assert_eq!(requests(), (2, 2, 0));
    // The slot comes back with its TAP: its new generation's rows are one transaction more.
    book.release(&sandbox(0), 1).unwrap();
    refill(&book);
    assert_eq!(requests(), (2, 3, 0));
    assert_eq!(asked(&kernel, "a slot's recycle"), 1);
}

/// Runs on several threads, with workers beside them, never hold one slot at once.
#[test]
fn no_slot_is_two_runs_at_once_whatever_the_threads_do() {
    const RUNS: u64 = 40;
    let dir = tempfile::tempdir().unwrap();
    let (book, _) = book(dir.path(), 2, 6, 2);
    let held = parking_lot::Mutex::new(std::collections::BTreeSet::new());
    let until = Instant::now() + Duration::from_secs(30);
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..2).map(|_| scope.spawn(|| book.work())).collect();
        let runs: Vec<_> = (0..3u8)
            .map(|n| {
                let (book, held) = (&book, &held);
                scope.spawn(move || {
                    for run in 1..=RUNS {
                        let claimed = book.claim(sandbox(n), run, until).unwrap();
                        let tap = claimed.tap.as_str().to_owned();
                        assert!(held.lock().insert(tap.clone()), "{tap} is two runs'");
                        std::thread::yield_now();
                        assert!(held.lock().remove(&tap));
                        assert_eq!(book.release(&sandbox(n), run), Some(claimed.generation));
                    }
                })
            })
            .collect();
        for run in runs {
            run.join().unwrap();
        }
        book.close();
        for worker in workers {
            worker.join().unwrap();
        }
    });
    let counts = book.counts();
    let slots = counts.ready + counts.released + counts.doomed;
    assert_eq!(book_of(&book).ipam.counts().live, slots as u64);
}

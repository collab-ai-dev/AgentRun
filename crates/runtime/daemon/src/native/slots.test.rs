#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::{Duration, Instant};

use agentrun_identity::SandboxId;
use agentrun_net::{HubTables, Ipam};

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
    assert_eq!(book.release(&sandbox(0)), Some(claimed.generation));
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
    book.release(&sandbox(0)).unwrap();
    refill(&book);
    assert_eq!(book.returning().0, 0);
    assert_eq!(book.ready(), 1, "recycled into the stock");
}

#[test]
fn a_failed_recycle_destroys_the_slot_and_retires_both_generations() {
    let dir = tempfile::tempdir().unwrap();
    let (book, kernel) = book(dir.path(), 0, 4, 1);
    let claimed = book.claim(sandbox(0), 1, Instant::now()).unwrap();
    book.release(&sandbox(0)).unwrap();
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
    book.swept(&generations, false);
    assert_eq!(book.sweeping(), 1, "a failed pass puts them back");
    book.book.lock().pool_spent = true;
    let generations = book.sweep_due().unwrap();
    book.swept(&generations, true);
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
    let taken = next.take_over();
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
    assert_eq!(next.take_over().stocked, 0);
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
    let taken = next.take_over();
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
    let taken = next.take_over();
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
    let taken = next.take_over();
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
    assert_eq!(next.take_over().held, 1);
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

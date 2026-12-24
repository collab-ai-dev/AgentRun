use agentrun_metrics::{Registry, TextEncoder};
use agentrun_scheduling::DomainId;

use super::*;
use crate::slot::Inbox;
use crate::testkit;

#[tokio::test]
async fn every_slot_is_applied_in_order_and_a_long_line_is_taken_in_batches() {
    let nodes = STATES_PER_BATCH * 2 + 10;
    let mut view = NodeView::new(DomainId::default_domain(), 3);
    let (inbox, waiting) = Inbox::new();
    let slots: Vec<Arc<Slot>> = (0..nodes)
        .map(|n| {
            let key = testkit::key(&format!("node-{n:04}"), 1);
            let pulse = view.attach(key.clone(), UnixMs(0));
            Slot::new(key, pulse)
        })
        .collect();
    for slot in slots.iter().chain(&slots) {
        slot.put(Update::default(), UnixMs(0), &inbox);
    }
    drop(inbox);
    let applied = Mutex::new(Vec::new());
    apply_slots(
        waiting,
        || UnixMs(3),
        |slot, _| {
            applied.lock().push(slot.node.clone());
        },
    )
    .await;
    let expected: Vec<_> = slots.iter().map(|slot| slot.node.clone()).collect();
    assert_eq!(*applied.lock(), expected);
}

#[tokio::test]
async fn the_longest_wait_of_a_report_is_shown() {
    // No report of another test waits this long.
    const WAITED: u64 = 9_000_000;
    static SCRAPED: Registry = Registry::new();
    SCRAPED.register_collection(&PLACEMENT_METRICS);
    let mut view = NodeView::new(DomainId::default_domain(), 3);
    let (inbox, waiting) = Inbox::new();
    for (n, came) in [(0, WAITED - 5), (1, 0), (2, WAITED - 1)] {
        let key = testkit::key(&format!("node-{n}"), 1);
        let pulse = view.attach(key.clone(), UnixMs(0));
        Slot::new(key, pulse).put(Update::default(), UnixMs(came), &inbox);
    }
    drop(inbox);
    apply_slots(waiting, || UnixMs(WAITED), |_, _| {}).await;
    let text = TextEncoder::encode_to_string(&SCRAPED);
    let shown = format!("agentrun_placement_fact_slot_oldest_milliseconds {WAITED}\n");
    assert!(text.contains(&shown), "{text}");
}

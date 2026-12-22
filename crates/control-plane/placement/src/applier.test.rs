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

use std::collections::BTreeSet;

use super::*;

#[test]
fn every_event_has_a_label_of_its_own() {
    let events = [
        Event::Arrive,
        Event::Settle,
        Event::Sample,
        Event::Check,
        Event::FaultStart(Fault::Crash),
        Event::Deliver(1),
        Event::CallTimeout(1),
        Event::KillAgain(agentrun_identity::SandboxId::new(
            TenantId::from_value(1).unwrap(),
            1,
            agentrun_identity::NodeTag::from_value(1).unwrap(),
        )),
    ];
    let labels: BTreeSet<&str> = events.iter().map(Event::label).collect();
    assert_eq!(labels.len(), events.len());
}

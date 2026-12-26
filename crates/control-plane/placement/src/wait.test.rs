use agentrun_identity::{OfferId, OperationId, SchedulerInstanceId, Uuid};
use agentrun_scheduling::{
    AdmissionGrant, DomainId, PlacementConstraints, RejectionCode, RejectionPhase, ResourceVector,
    WaitTicketParts,
};

use super::*;
use crate::testkit::{key, tenant};

const NOW: UnixMs = UnixMs(1_000);

fn operation() -> OperationId {
    OperationId::from_uuid(Uuid::from_bytes([1; 16]))
}

fn node(n: u8) -> NodeKey {
    key(&format!("node-{n}"), 1)
}

fn generation(n: u64) -> AdmissionGeneration {
    let mut grant = AdmissionGrant::first(
        operation(),
        tenant(0),
        UnixMs(60_000),
        DomainId::default_domain(),
    );
    for _ in 1..n {
        grant = grant.readmit().unwrap();
    }
    grant.generation()
}

/// The ticket of generation `of` at node `at`.
fn ticket(at: u8, of: u64) -> WaitTicket {
    let mut id = [at; 16];
    id[0] = of as u8;
    WaitTicket::new(WaitTicketParts {
        ticket_id: WaitTicketId::from_uuid(Uuid::from_bytes(id)),
        operation: operation(),
        node: node(at),
        scheduler: SchedulerInstanceId::parse("0190f000aaaa7bbb8ccc0dddeeeefff0").unwrap(),
        tenant: tenant(0),
        domain: DomainId::default_domain(),
        generation: generation(of),
        not_after: UnixMs(60_000),
        arrival: UnixMs(0),
        request: ResourceVector::of(&[("memory", 1)]).unwrap(),
        meanings: Vec::new(),
        constraints: PlacementConstraints::default(),
        warm_key: None,
    })
    .unwrap()
}

fn offer(at: u8, of: u64, ttl_ms: u64) -> WaitEvent {
    let node = node(at);
    WaitEvent::Offer {
        offer: Box::new(Offer {
            offer_id: OfferId::from_uuid(Uuid::from_bytes([at; 16])),
            fence: 1,
            operation: operation(),
            node,
            generation: generation(of),
            remaining_ttl_ms: ttl_ms,
            warm_sandbox: None,
            wire: wire::ReadyOffer::default(),
        }),
        at: NOW,
    }
}

fn terminated(ticket: &WaitTicket, reason: TicketTerminalReason) -> WaitEvent {
    WaitEvent::Terminated {
        ticket: ticket.parts().ticket_id,
        reason,
    }
}

fn rejected(at: u8, ticket: Option<&WaitTicket>) -> WaitEvent {
    WaitEvent::Rejected {
        node: node(at),
        ticket: ticket.map(|ticket| ticket.parts().ticket_id),
        rejection: NodeRejection::new(
            RejectionCode::CapacityUnavailable,
            RejectionPhase::TicketAdmission,
            "",
        ),
    }
}

fn redeems(step: &WaitStep, at: u8) -> bool {
    matches!(step, WaitStep::Redeem(offer) if offer.node == node(at))
}

#[test]
fn the_end_of_an_earlier_ticket_does_not_end_the_wait_of_the_next() {
    let (old, new) = (ticket(1, 1), ticket(1, 2));
    // The old ticket's end can come at any time of the new wait.
    let mut wait = OfferWait::new(std::slice::from_ref(&new), &[]);
    let step = wait.on(terminated(&old, TicketTerminalReason::Cancelled), NOW);
    assert!(matches!(step, WaitStep::Wait), "{step:?}");
    let step = wait.on(rejected(1, Some(&old)), NOW);
    assert!(matches!(step, WaitStep::Wait), "{step:?}");
    // An offer for the old ticket is not this wait's either.
    assert!(matches!(
        wait.on(offer(1, 1, 1_000), NOW),
        WaitStep::Decline { end: None, .. }
    ));
    assert!(redeems(&wait.on(offer(1, 2, 1_000), NOW), 1));
}

#[test]
fn a_wait_ends_when_no_ticket_is_left_and_tells_the_refusals() {
    let tickets = [ticket(1, 1), ticket(2, 1)];
    let mut wait = OfferWait::new(&tickets, &[]);
    // A node that does not name the ticket means its only one.
    assert!(matches!(wait.on(rejected(1, None), NOW), WaitStep::Wait));
    let step = wait.on(
        terminated(&tickets[1], TicketTerminalReason::NodeDraining),
        NOW,
    );
    let WaitStep::End(ended) = step else {
        panic!("{step:?}");
    };
    let TicketsOutcome::Dropped { refusals } = *ended else {
        panic!("{ended:?}");
    };
    assert_eq!(refusals.len(), 1);
    assert_eq!(refusals[0].0, node(1));
    assert!(wait.close().is_empty());
}

#[test]
fn a_node_s_answer_to_its_ticket_ends_its_trial_and_no_other_s() {
    let tickets = [ticket(1, 1), ticket(2, 1), ticket(3, 1)];
    let trial = |at| Trial {
        node: node(at),
        taken_at: NOW,
    };
    let queued = |ticket: &WaitTicket| WaitEvent::Queued {
        ticket: ticket.parts().ticket_id,
    };
    let waits = || OfferWait::new(&tickets, &[trial(1), trial(2)]);
    // Any answer tells that the node answers; the ticket itself goes on waiting for room.
    for answers in [
        queued(&tickets[0]),
        rejected(1, None),
        terminated(&tickets[0], TicketTerminalReason::NodeDraining),
        offer(1, 1, 1_000),
    ] {
        let mut wait = waits();
        assert_eq!(wait.trial_ended(&answers), Some(trial(1)), "{answers:?}");
        assert_eq!(wait.trial_ended(&answers), None, "it ends once");
        assert_eq!(wait.trial_ended(&queued(&tickets[1])), Some(trial(2)));
    }
    let mut wait = waits();
    for tells_nothing in [
        queued(&tickets[2]),
        queued(&ticket(1, 2)),
        WaitEvent::ChannelEnded { node: node(1) },
    ] {
        assert_eq!(wait.trial_ended(&tells_nothing), None, "{tells_nothing:?}");
    }
    assert!(matches!(wait.on(queued(&tickets[0]), NOW), WaitStep::Wait));
    assert_eq!(wait.waits_at().count(), 3);
}

#[test]
fn a_superseded_ticket_is_the_newer_holder_s() {
    let tickets = [ticket(1, 1)];
    let mut wait = OfferWait::new(&tickets, &[]);
    let step = wait.on(
        terminated(&tickets[0], TicketTerminalReason::GenerationSuperseded),
        NOW,
    );
    assert!(matches!(step, WaitStep::Wait), "{step:?}");
}

#[test]
fn a_channel_s_end_ends_a_wait_with_no_ticket_elsewhere() {
    let ended = |at| WaitEvent::ChannelEnded { node: node(at) };
    let mut alone = OfferWait::new(&[ticket(1, 1)], &[]);
    assert!(matches!(
        alone.on(ended(1), NOW),
        WaitStep::End(ended) if matches!(*ended, TicketsOutcome::Dropped { .. })
    ));
    // The node may still hold the ticket: it is cancelled where the channel is back.
    assert_eq!(alone.close().len(), 1);

    let mut both = OfferWait::new(&[ticket(1, 1), ticket(2, 1)], &[]);
    assert!(matches!(both.on(ended(1), NOW), WaitStep::Wait));
    // The channel is back and the node offers for the ticket it kept.
    let mut back = both.clone();
    assert!(redeems(&back.on(offer(1, 1, 1_000), NOW), 1));
    assert!(redeems(&both.on(offer(2, 1, 1_000), NOW), 2));
    assert_eq!(both.close(), [(node(1), ticket(1, 1).parts().ticket_id)]);
}

#[test]
fn an_offer_past_its_time_is_skipped_and_the_next_one_taken() {
    let mut wait = OfferWait::new(&[ticket(1, 1), ticket(2, 1)], &[]);
    let late = UnixMs(NOW.0 + 100);
    assert!(matches!(wait.on(offer(1, 1, 100), late), WaitStep::Wait));
    assert!(redeems(&wait.on(offer(2, 1, 101), late), 2));
    assert_eq!(wait.close().len(), 1);
}

#[test]
fn a_ticket_that_could_not_be_sent_is_not_waited_for() {
    let mut wait = OfferWait::new(&[ticket(1, 1), ticket(2, 1)], &[]);
    wait.unsent(&node(1));
    assert_eq!(wait.waits_at().collect::<Vec<_>>(), [&node(2)]);
    assert!(matches!(
        wait.on(offer(1, 1, 1_000), NOW),
        WaitStep::Decline { end: None, .. }
    ));
    let step = wait.on(WaitEvent::ChannelEnded { node: node(2) }, NOW);
    assert!(matches!(step, WaitStep::End(_)), "{step:?}");
}

#[test]
fn an_offer_of_stock_is_for_a_ticket_that_names_a_key_alone() {
    let stock = |at| {
        let WaitEvent::Offer { mut offer, at } = offer(at, 1, 1_000) else {
            unreachable!()
        };
        offer.warm_sandbox = Some(agentrun_identity::SandboxId::new(
            tenant(0),
            9,
            agentrun_identity::NodeTag::parse("node0002").unwrap(),
        ));
        WaitEvent::Offer { offer, at }
    };
    let keyed = |at| {
        let mut parts = ticket(at, 1).parts().clone();
        parts.warm_key = Some(agentrun_scheduling::WarmKeyText::parse("k1").unwrap());
        WaitTicket::new(parts).unwrap()
    };
    let mut wait = OfferWait::new(&[keyed(1), keyed(2)], &[]);
    assert!(redeems(&wait.on(stock(1), NOW), 1));

    // The declined offer ends its ticket at the node: the wait goes on with the others, and ends
    // with the last.
    let mut wait = OfferWait::new(&[ticket(1, 1), ticket(2, 1)], &[]);
    assert!(matches!(
        wait.on(stock(1), NOW),
        WaitStep::Decline { end: None, .. }
    ));
    assert_eq!(wait.waits_at().collect::<Vec<_>>(), [&node(2)]);
    let step = wait.on(stock(2), NOW);
    assert!(
        matches!(&step, WaitStep::Decline { end: Some(end), .. }
            if matches!(**end, TicketsOutcome::Dropped { .. })),
        "{step:?}"
    );
    assert!(wait.close().is_empty());
}

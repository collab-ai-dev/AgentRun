use prost::Message;

use super::*;

fn frame(message: Option<wire::to_net::Message>, major: u32) -> Vec<u8> {
    wire::ToNet {
        version: Some(wire::Version { major, minor: 7 }),
        message,
    }
    .encode_to_vec()
}

fn key(mark: u32) -> wire::AdmissionKey {
    wire::AdmissionKey {
        network_epoch: "e1".into(),
        mark,
    }
}

fn state(
    admissions: Vec<wire::AdmissionKey>,
    retiring: Vec<wire::AdmissionKey>,
) -> wire::to_net::Message {
    wire::to_net::Message::State(wire::State {
        routes: vec![wire::Route {
            sandbox_id: "s1".into(),
            ..Default::default()
        }],
        admissions,
        retiring,
    })
}

fn admit(mark: u32) -> wire::to_net::Message {
    wire::to_net::Message::Admit(wire::Admit {
        identity: Some(wire::AdmissionIdentity {
            network_epoch: "e1".into(),
            mark,
            ..Default::default()
        }),
        interface: "tap".into(),
        ..Default::default()
    })
}

#[test]
fn a_management_connection_begins_with_its_state() {
    let served = ServedAdmissions::new();
    let mut session: ServerSession<u32> = ServerSession::new();
    let unroute = wire::to_net::Message::Unroute(wire::Unroute {
        sandbox_id: "s".into(),
    });
    assert!(matches!(
        session
            .receive(&frame(Some(unroute), 1), || None, &served)
            .unwrap(),
        Delivery::End(SessionEnd::Refused(_))
    ));
    assert!(session.ended());
    let mut session: ServerSession<u32> = ServerSession::new();
    let delivery = session
        .receive(&frame(Some(state(vec![], vec![])), 1), || None, &served)
        .unwrap();
    assert!(matches!(delivery, Delivery::State { ref state, .. } if state.routes.len() == 1));
    let inspect = wire::to_net::Message::Inspect(wire::Inspect {});
    assert!(matches!(
        session
            .receive(&frame(Some(inspect), 1), || None, &served)
            .unwrap(),
        Delivery::End(_)
    ));
}

#[test]
fn an_inspection_takes_one_message() {
    let served = ServedAdmissions::new();
    let mut session: ServerSession<u32> = ServerSession::new();
    let inspect = wire::to_net::Message::Inspect(wire::Inspect {});
    assert!(matches!(
        session
            .receive(&frame(Some(inspect), 1), || None, &served)
            .unwrap(),
        Delivery::Inspect
    ));
    assert!(matches!(
        session
            .receive(&frame(Some(state(vec![], vec![])), 1), || None, &served)
            .unwrap(),
        Delivery::End(_)
    ));
}

#[test]
fn routes_apply_at_once_and_admissions_queue_with_their_descriptor() {
    let served = ServedAdmissions::new();
    let mut session: ServerSession<u32> = ServerSession::new();
    session
        .receive(&frame(Some(state(vec![], vec![])), 1), || None, &served)
        .unwrap();
    assert!(matches!(
        session
            .receive(&frame(Some(admit(5)), 1), || Some(42), &served)
            .unwrap(),
        Delivery::Queued
    ));
    let route = wire::to_net::Message::Route(wire::RouteChange::default());
    let Delivery::Immediate(immediate) = session
        .receive(&frame(Some(route), 1), || None, &served)
        .unwrap()
    else {
        panic!("an immediate delivery");
    };
    assert!(matches!(*immediate, wire::to_net::Message::Route(_)));
    assert_eq!(session.queued(), 1);
    let ordered = session.next_ordered().unwrap();
    assert_eq!(ordered.descriptor, Some(42));
    // An Admit without its descriptor ends the connection.
    assert!(matches!(
        session
            .receive(&frame(Some(admit(6)), 1), || None, &served)
            .unwrap(),
        Delivery::End(SessionEnd::Refused(_))
    ));
}

#[test]
fn unknown_changes_and_other_majors_end_the_connection() {
    let served = ServedAdmissions::new();
    let mut session: ServerSession<u32> = ServerSession::new();
    let end = session
        .receive(&frame(Some(state(vec![], vec![])), 2), || None, &served)
        .unwrap();
    let Delivery::End(end) = end else {
        panic!("an end")
    };
    assert_eq!(end, SessionEnd::OtherMajor { peer: 2 });
    assert!(end.refusal().is_some());
    let mut session: ServerSession<u32> = ServerSession::new();
    session
        .receive(&frame(Some(state(vec![], vec![])), 1), || None, &served)
        .unwrap();
    let end = session.receive(&frame(None, 1), || None, &served).unwrap();
    let Delivery::End(end) = end else {
        panic!("an end")
    };
    assert_eq!(end, SessionEnd::Unknown);
    assert!(end.refusal().is_none());
    assert!(session.receive(&[0xff], || None, &served).is_err() || session.ended());
}

#[test]
fn the_ordered_queue_is_bounded() {
    let served = ServedAdmissions::new();
    let mut session: ServerSession<u32> = ServerSession::new();
    session
        .receive(&frame(Some(state(vec![], vec![])), 1), || None, &served)
        .unwrap();
    let retire = || wire::to_net::Message::Retire(wire::Retire { key: Some(key(1)) });
    for _ in 0..MAX_ORDERED {
        assert!(matches!(
            session
                .receive(&frame(Some(retire()), 1), || None, &served)
                .unwrap(),
            Delivery::Queued
        ));
    }
    assert!(matches!(
        session
            .receive(&frame(Some(retire()), 1), || None, &served)
            .unwrap(),
        Delivery::End(_)
    ));
}

#[test]
fn a_later_admit_on_a_slot_retires_its_predecessor_and_a_state_reconciles() {
    let mut served = ServedAdmissions::new();
    assert_eq!(served.admit_step(&key(1), "tap-a"), AdmitStep::Serve);
    served.served(&key(1), "tap-a");
    served.served(&key(2), "tap-b");
    assert_eq!(served.admit_step(&key(1), "tap-a"), AdmitStep::Serve);
    assert_eq!(
        served.admit_step(&key(3), "tap-a"),
        AdmitStep::RetireFirst(key(1))
    );
    let wire::to_net::Message::State(state) = state(vec![key(2)], vec![key(9)]) else {
        unreachable!()
    };
    let (retire, answer) = served.reconcile(&state);
    assert_eq!(retire, vec![key(1)]);
    assert_eq!(answer, vec![key(9)]);
    served.retired(&key(1));
    assert!(!served.serves(&key(1)));
    assert_eq!(served.len(), 1);
    assert_eq!(served.admit_step(&key(3), "tap-a"), AdmitStep::Serve);
}

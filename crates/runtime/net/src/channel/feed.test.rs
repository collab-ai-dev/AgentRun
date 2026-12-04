use agentrun_node_channel::net::session::{Delivery, ServedAdmissions, ServerSession};
use agentrun_node_channel::net::v1 as wire;
use prost::Message;

use super::*;

fn route(id: &str, state: i32) -> wire::Route {
    wire::Route {
        sandbox_id: id.into(),
        state,
        ..Default::default()
    }
}

fn admit(mark: u32) -> wire::Admit {
    wire::Admit {
        identity: Some(wire::AdmissionIdentity {
            network_epoch: "e1".into(),
            mark,
            ..Default::default()
        }),
        interface: format!("tap{mark}"),
        ..Default::default()
    }
}

#[test]
fn an_unchanged_route_sends_nothing() {
    let mut feed = ControlFeed::new();
    assert!(feed.route(route("s1", 3)).is_some());
    assert!(feed.route(route("s1", 3)).is_none());
    assert!(feed.route(route("s1", 5)).is_some());
    assert!(feed.unroute("s1").is_some());
    assert!(feed.unroute("s1").is_none());
}

#[test]
fn a_new_connection_states_everything_and_the_serving_end_reconciles() {
    let mut feed = ControlFeed::new();
    feed.route(route("s1", 3));
    feed.route(route("s2", 1));
    let first = feed.admit(admit(1)).unwrap();
    assert!(first.carries_hub);
    feed.admit(admit(2)).unwrap();
    let retire = feed.retire(&wire::AdmissionKey {
        network_epoch: "e1".into(),
        mark: 2,
    });
    assert!(!retire.carries_hub);
    // The serving end serves admissions 1 and 7 from an earlier control process.
    let mut served = ServedAdmissions::new();
    for mark in [1, 7] {
        served.served(
            &wire::AdmissionKey {
                network_epoch: "e1".into(),
                mark,
            },
            &format!("tap{mark}"),
        );
    }
    // The control process restarts: a new connection states everything again.
    let messages = feed.connect();
    assert_eq!(feed.connections(), 1);
    assert_eq!(messages.len(), 2);
    assert!(!messages[0].carries_hub);
    assert!(messages[1].carries_hub);
    let mut session: ServerSession<()> = ServerSession::new();
    let delivery = session
        .receive(&messages[0].message.encode_to_vec(), || None, &served)
        .unwrap();
    let Delivery::State {
        state,
        retire,
        answer_retired,
    } = delivery
    else {
        panic!("a state");
    };
    assert_eq!(state.routes.len(), 2);
    assert_eq!(retire.iter().map(|k| k.mark).collect::<Vec<_>>(), vec![7]);
    assert_eq!(
        answer_retired.iter().map(|k| k.mark).collect::<Vec<_>>(),
        vec![2]
    );
    assert!(matches!(
        session
            .receive(&messages[1].message.encode_to_vec(), || Some(()), &served)
            .unwrap(),
        Delivery::Queued
    ));
    // The serving end answers the retirement; the feed forgets it.
    let answer = feed.answered(&wire::FromNet {
        version: None,
        message: Some(wire::from_net::Message::Retired(wire::Retired {
            key: Some(wire::AdmissionKey {
                network_epoch: "e1".into(),
                mark: 2,
            }),
        })),
    });
    assert!(matches!(answer, Answer::Retired(_)));
    assert_eq!(feed.retiring().count(), 0);
    assert_eq!(feed.permitted(), 1);
    assert!(feed.admit(wire::Admit::default()).is_err());
    assert!(matches!(
        ControlFeed::inspect().message.message,
        Some(wire::to_net::Message::Inspect(_))
    ));
}

use std::time::Duration;

use agentrun_node_channel::net::v1 as wire;
use agentrun_node_channel::{ContractVersion, encode_frame};
use prost::Message;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::UnixStream;

use super::*;
use crate::service::tests::{FakeGuest, harness};
use crate::support::{run, running, sandbox};

pub(crate) fn to_net(message: wire::to_net::Message) -> Vec<u8> {
    encode_frame(&wire::ToNet {
        version: Some(ContractVersion::NET.into()),
        message: Some(message),
    })
    .unwrap()
}

async fn read_from_net(stream: &mut UnixStream) -> wire::FromNet {
    let mut header = [0u8; 4];
    stream.read_exact(&mut header).await.unwrap();
    let mut body = vec![0u8; u32::from_be_bytes(header) as usize];
    stream.read_exact(&mut body).await.unwrap();
    wire::FromNet::decode(body.as_slice()).unwrap()
}

/// The next message that is not a beat.
pub(crate) async fn next_answer(stream: &mut UnixStream) -> wire::from_net::Message {
    loop {
        let message = read_from_net(stream).await.message.unwrap();
        if !matches!(message, wire::from_net::Message::Beat(_)) {
            return message;
        }
    }
}

fn server() -> (Arc<ChannelServer<FakeGuest>>, Arc<Ingress<FakeGuest>>) {
    let ingress = harness().ingress;
    (
        Arc::new(ChannelServer::new(Arc::clone(&ingress), None)),
        ingress,
    )
}

pub(crate) fn state(routes: Vec<wire::Route>) -> wire::to_net::Message {
    wire::to_net::Message::State(wire::State {
        routes,
        admissions: vec![],
        retiring: vec![],
    })
}

#[tokio::test]
async fn an_inspection_is_answered_with_an_inventory_and_closed() {
    let (server, _) = server();
    let (mut control, net) = UnixStream::pair().unwrap();
    let serving = tokio::spawn({
        let server = Arc::clone(&server);
        async move { server.connection(net).await }
    });
    control
        .write_all(&to_net(wire::to_net::Message::Inspect(wire::Inspect {})))
        .await
        .unwrap();
    match read_from_net(&mut control).await.message.unwrap() {
        wire::from_net::Message::Inventory(inventory) => {
            let status = inventory.status.unwrap();
            assert_eq!(status.pid as u32, std::process::id());
            assert!(inventory.worker.is_none());
        }
        other => panic!("{other:?}"),
    }
    serving.await.unwrap().unwrap();
}

#[tokio::test]
async fn a_management_connection_applies_routes_and_answers_what_is_not_its_business() {
    let (server, ingress) = server();
    let (mut control, net) = UnixStream::pair().unwrap();
    let serving = tokio::spawn({
        let server = Arc::clone(&server);
        async move { server.connection(net).await }
    });
    control
        .write_all(&to_net(state(vec![
            running(sandbox(1), run(1, 1)).to_wire(),
        ])))
        .await
        .unwrap();
    // A beat comes first: the process is alive.
    let beat = read_from_net(&mut control).await;
    assert!(matches!(
        beat.message,
        Some(wire::from_net::Message::Beat(_))
    ));
    assert!(ingress.table.has_full_state());
    assert_eq!(ingress.table.len(), 1);

    let mut second = running(sandbox(2), run(1, 2)).to_wire();
    second.sdk = Some(wire::SdkRoute {
        port: 49_983,
        epoch: 7,
        credential: None,
    });
    control
        .write_all(&to_net(wire::to_net::Message::Route(wire::RouteChange {
            route: Some(second),
        })))
        .await
        .unwrap();
    match next_answer(&mut control).await {
        wire::from_net::Message::SdkClosed(closed) => {
            assert_eq!(closed.sandbox_id, sandbox(2).to_string());
            assert_eq!(closed.epoch, 7);
        }
        other => panic!("{other:?}"),
    }
    control
        .write_all(&to_net(wire::to_net::Message::Unroute(wire::Unroute {
            sandbox_id: sandbox(1).to_string(),
        })))
        .await
        .unwrap();
    control
        .write_all(&to_net(wire::to_net::Message::Usage(wire::UsageAsk {
            ask: 9,
            key: None,
            counters: None,
        })))
        .await
        .unwrap();
    match next_answer(&mut control).await {
        wire::from_net::Message::Usage(answer) => {
            assert_eq!(answer.ask, 9);
            assert!(answer.traffic.is_none());
        }
        other => panic!("{other:?}"),
    }
    assert!(ingress.table.route(&sandbox(1)).is_none());
    assert!(ingress.table.route(&sandbox(2)).is_some());
    // Whether a sandbox is idle: what a beat would say, and where it is idle its sessions wait.
    let limits = Arc::new(crate::session::SessionLimits::new(8, 8));
    let sessions = || match ingress.table.lookup(&sandbox(2)) {
        crate::table::Lookup::Found(slot) => slot.sessions,
        other => panic!("{other:?}"),
    };
    for (ask, of, open) in [(3, 1, false), (4, 2, false), (5, 2, true), (6, 2, false)] {
        let session = open.then(|| {
            let counts = crate::session::Counts::Activity;
            limits.reserve(&sessions(), 1, counts).unwrap()
        });
        let idle = wire::to_net::Message::Idle(wire::IdleAsk {
            ask,
            sandbox_id: sandbox(of).to_string(),
        });
        control.write_all(&to_net(idle)).await.unwrap();
        let wire::from_net::Message::Idle(answer) = next_answer(&mut control).await else {
            panic!("no answer to the ask {ask}");
        };
        assert_eq!(answer.ask, ask);
        let said = answer.activity.map(|activity| {
            assert_eq!(activity.sandbox_id, sandbox(of).to_string());
            activity.idle.unwrap()
        });
        match ask {
            3 | 4 => assert_eq!(said, None, "the ask {ask}"),
            5 => assert_eq!(said, Some(wire::activity::Idle::Busy(wire::Busy {}))),
            _ => assert!(matches!(said, Some(wire::activity::Idle::Since(_)))),
        }
        // That of the ask before the busy one ended by then: the route was stated again.
        assert_eq!(sessions().hold().is_some(), ask == 4 || ask == 6, "{ask}");
        drop(session);
        let mut again = running(sandbox(2), run(1, 2));
        again.sdk = None;
        ingress.table.upsert(again);
    }
    control
        .write_all(&to_net(
            wire::to_net::Message::Admit(wire::Admit::default()),
        ))
        .await
        .unwrap();
    assert!(matches!(
        next_answer(&mut control).await,
        wire::from_net::Message::AdmitRefused(_)
    ));

    // A change this process does not know ends the connection.
    let unknown = encode_frame(&wire::ToNet {
        version: Some(ContractVersion::NET.into()),
        message: None,
    })
    .unwrap();
    control.write_all(&unknown).await.unwrap();
    let ended = serving.await.unwrap().unwrap_err();
    assert!(is_unknown_change(&ended), "{ended:?}");
    assert!(!ingress.link.is_connected());
}

#[tokio::test]
async fn a_first_message_that_is_no_state_is_refused() {
    let (server, ingress) = server();
    let (mut control, net) = UnixStream::pair().unwrap();
    let serving = tokio::spawn({
        let server = Arc::clone(&server);
        async move { server.connection(net).await }
    });
    control
        .write_all(&to_net(wire::to_net::Message::Unroute(wire::Unroute {
            sandbox_id: sandbox(1).to_string(),
        })))
        .await
        .unwrap();
    assert!(matches!(
        read_from_net(&mut control).await.message,
        Some(wire::from_net::Message::Refused(_))
    ));
    assert!(serving.await.unwrap().is_err());
    assert!(!ingress.table.has_full_state());
}

#[tokio::test]
async fn another_major_is_refused() {
    let (server, _) = server();
    let (mut control, net) = UnixStream::pair().unwrap();
    let serving = tokio::spawn({
        let server = Arc::clone(&server);
        async move { server.connection(net).await }
    });
    let frame = encode_frame(&wire::ToNet {
        version: Some(wire::Version { major: 2, minor: 0 }),
        message: Some(state(vec![])),
    })
    .unwrap();
    control.write_all(&frame).await.unwrap();
    assert!(serving.await.unwrap().is_err());
}

#[tokio::test]
async fn a_peer_of_another_account_is_refused_before_any_decode() {
    let ingress = harness().ingress;
    let (probe, _other) = UnixStream::pair().unwrap();
    let uid = probe.peer_cred().unwrap().uid();
    let server = Arc::new(ChannelServer::new(ingress, Some(uid.wrapping_add(1))));
    let (mut control, net) = UnixStream::pair().unwrap();
    let error = server.connection(net).await.unwrap_err();
    assert!(
        matches!(error, IngressError::PeerRefused { .. }),
        "{error:?}"
    );
    assert!(matches!(
        read_from_net(&mut control).await.message,
        Some(wire::from_net::Message::Refused(_))
    ));
}

#[tokio::test]
async fn a_newer_connection_replaces_the_older() {
    let (server, ingress) = server();
    let (mut first, net) = UnixStream::pair().unwrap();
    let older = tokio::spawn({
        let server = Arc::clone(&server);
        async move { server.connection(net).await }
    });
    first.write_all(&to_net(state(vec![]))).await.unwrap();
    let _ = read_from_net(&mut first).await;
    let (mut second, net) = UnixStream::pair().unwrap();
    let newer = tokio::spawn({
        let server = Arc::clone(&server);
        async move { server.connection(net).await }
    });
    second
        .write_all(&to_net(state(vec![
            running(sandbox(3), run(1, 3)).to_wire(),
        ])))
        .await
        .unwrap();
    tokio::time::timeout(Duration::from_secs(5), older)
        .await
        .unwrap()
        .unwrap()
        .unwrap();
    let _ = read_from_net(&mut second).await;
    assert!(ingress.link.is_connected());
    assert_eq!(ingress.table.len(), 1);
    drop(second);
    tokio::time::timeout(Duration::from_secs(5), newer)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
}

#[tokio::test]
async fn nothing_of_a_replaced_connection_is_applied_and_its_wakes_end() {
    let (server, ingress) = server();
    let (mut first, net) = UnixStream::pair().unwrap();
    let older = {
        let server = Arc::clone(&server);
        tokio::spawn(async move { server.connection(net).await })
    };
    first.write_all(&to_net(state(vec![]))).await.unwrap();
    let _ = read_from_net(&mut first).await;
    let waking = {
        let ingress = Arc::clone(&ingress);
        let run = run(1, 9);
        tokio::spawn(async move { ingress.wakes.wake(&ingress.link, sandbox(9), run).await })
    };
    let asked = next_answer(&mut first).await;
    assert!(matches!(asked, wire::from_net::Message::Resume(_)));

    // The older one has a route to read when the newer one states the node.
    let (mut second, net) = UnixStream::pair().unwrap();
    second
        .write_all(&to_net(state(vec![
            running(sandbox(3), run(2, 3)).to_wire(),
        ])))
        .await
        .unwrap();
    let stale = |id: u8| {
        let route = Some(running(sandbox(id.into()), run(1, id)).to_wire());
        to_net(wire::to_net::Message::Route(wire::RouteChange { route }))
    };
    let held = server.current.lock();
    first.try_write(&stale(3)).unwrap();
    first.try_write(&stale(4)).unwrap();
    drop(held);
    let newer = {
        let server = Arc::clone(&server);
        tokio::spawn(async move { server.connection(net).await })
    };
    let ended = tokio::time::timeout(Duration::from_secs(5), older);
    ended.await.unwrap().unwrap().unwrap();
    let _ = read_from_net(&mut second).await;
    let route = ingress.table.route(&sandbox(3)).unwrap();
    assert_eq!(route.run, Some(run(2, 3)));
    // Not after the bound of a wake.
    let refused = tokio::time::timeout(Duration::from_secs(5), waking).await;
    assert!(refused.unwrap().unwrap().is_err());
    drop(second);
    let _ = tokio::time::timeout(Duration::from_secs(5), newer).await;
}

#[test]
fn a_beat_reports_activity() {
    let (server, ingress) = server();
    ingress.table.restate(vec![running(sandbox(1), run(1, 1))]);
    let beat = server.beat();
    assert!(beat.activity.is_empty());
    assert_eq!(beat.status.unwrap().routes, 1);
}

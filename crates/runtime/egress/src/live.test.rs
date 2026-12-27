use std::os::fd::{AsRawFd, OwnedFd};

use agentrun_network_policy::{DomainName, FlowTransport};
use parking_lot::Mutex as Recorder;

use super::*;
use crate::support::{judge, policy};

const POLICY: &str = r#"{"allow": {"mode": "rules", "rules": [
    {"transport": "tcp", "domains": ["kept.test"]},
    {"transport": "tcp", "cidrs": ["192.0.2.100/32"]}
]}, "deny": []}"#;

fn socket() -> OwnedFd {
    OwnedFd::from(tempfile::tempfile().unwrap())
}

fn address(proof_ip: &str) -> Proof {
    Proof::Address {
        transport: FlowTransport::Tcp(443),
        destination: proof_ip.parse().unwrap(),
    }
}

#[test]
fn a_prepare_retags_proven_flows_that_pass_and_cuts_the_rest() {
    let sockets = LiveSockets::new();
    let tagged = Recorder::new(Vec::new());
    let tag = |socket: &OwnedFd, mark: u32| -> std::io::Result<()> {
        tagged.lock().push((socket.as_raw_fd(), mark));
        Ok(())
    };
    let flow = |proof: Option<Proof>| {
        let guard = sockets.register(Some(socket()), CancellationToken::new());
        if let Some(proof) = proof {
            guard.prove(proof, Some(socket()));
        }
        guard
    };
    let kept_address = flow(Some(address("192.0.2.100")));
    let denied_address = flow(Some(address("192.0.2.7")));
    let named = flow(Some(Proof::Named {
        transport: FlowTransport::Tcp(443),
        destination: "198.51.100.4".parse().unwrap(),
        name: DomainName::parse("kept.test").unwrap(),
    }));
    let forward = flow(Some(Proof::Node));
    let unproven = flow(None);
    assert_eq!(sockets.len(), 5);

    let outcome = sockets
        .prepare(1, 2, &judge(policy(POLICY), ""), &tag)
        .unwrap();
    assert_eq!(outcome, Retagged { kept: 3, cut: 2 });
    assert!(!kept_address.cut().is_cancelled());
    assert!(!named.cut().is_cancelled());
    assert!(!forward.cut().is_cancelled());
    assert!(denied_address.cut().is_cancelled());
    assert!(unproven.cut().is_cancelled());
    // Each kept flow's two sockets took the replacement's mark.
    let marks = tagged.lock().clone();
    assert_eq!(marks.len(), 6);
    assert!(marks.iter().all(|(_, mark)| *mark == 2));

    // An abandoned transfer gives the marks back.
    tagged.lock().clear();
    assert_eq!(sockets.restore(&tag).unwrap(), 3);
    assert!(tagged.lock().iter().all(|(_, mark)| *mark == 1));
    assert_eq!(sockets.restore(&tag).unwrap(), 0, "nothing is retagged now");

    drop(kept_address);
    assert_eq!(sockets.len(), 4, "a flow that ends leaves the registry");
}

#[test]
fn the_deny_set_cuts_an_address_the_new_policy_would_allow() {
    let sockets = LiveSockets::new();
    let guard = sockets.register(None, CancellationToken::new());
    guard.prove(address("192.0.2.100"), None);
    let tag = |_: &OwnedFd, _: u32| -> std::io::Result<()> { Ok(()) };
    let outcome = sockets
        .prepare(1, 2, &judge(policy(POLICY), "192.0.2.0/24"), &tag)
        .unwrap();
    assert_eq!(outcome, Retagged { kept: 0, cut: 1 });
    assert!(guard.cut().is_cancelled());
}

#[test]
fn a_socket_that_refuses_its_mark_cuts_its_flow() {
    let sockets = LiveSockets::new();
    let guard = sockets.register(Some(socket()), CancellationToken::new());
    guard.prove(Proof::Node, None);
    let refuse =
        |_: &OwnedFd, _: u32| -> std::io::Result<()> { Err(std::io::Error::other("no mark")) };
    assert_eq!(
        sockets
            .prepare(1, 2, &judge(policy(POLICY), ""), &refuse)
            .unwrap(),
        Retagged { kept: 0, cut: 1 }
    );
    assert!(guard.cut().is_cancelled());
}

#[test]
fn a_listener_goes_first_and_one_that_takes_no_mark_fails_the_step() {
    let sockets = LiveSockets::new();
    let tagged = Recorder::new(Vec::new());
    let refused = Recorder::new(Vec::new());
    let tag = |socket: &OwnedFd, mark: u32| -> std::io::Result<()> {
        let asked = (socket.as_raw_fd(), mark);
        if refused.lock().contains(&asked) {
            return Err(std::io::Error::other("no mark"));
        }
        tagged.lock().push(asked);
        Ok(())
    };
    let listen = |sockets: &Arc<LiveSockets>| {
        let socket = socket();
        let number = socket.as_raw_fd();
        let guard = sockets.register_listener(socket, CancellationToken::new());
        (guard, number)
    };
    let flow = sockets.register(Some(socket()), CancellationToken::new());
    flow.prove(Proof::Node, None);
    let ((_first, one), (_second, two)) = (listen(&sockets), listen(&sockets));
    let nothing_new = || judge(policy(POLICY), "");

    // Neither the flow nor a listener is left on the replacement's mark.
    refused.lock().push((two, 2));
    let error = sockets.prepare(1, 2, &nothing_new(), &tag).unwrap_err();
    assert!(error.to_string().contains("no mark"), "{error}");
    assert!(!flow.cut().is_cancelled());
    let last_of = |number: i32| {
        let tagged = tagged.lock();
        tagged.iter().rev().find(|(of, _)| *of == number).copied()
    };
    assert_ne!(last_of(one), Some((one, 2)));
    let taken = tagged.lock().iter().filter(|(_, mark)| *mark == 2).count();
    assert_eq!(taken, usize::from(last_of(one).is_some()));

    // Prepared, and a listener does not go back: an error, and the flow has its mark.
    refused.lock().clear();
    assert_eq!(
        sockets.prepare(1, 2, &nothing_new(), &tag).unwrap().kept,
        1,
        "a listener is no flow"
    );
    refused.lock().push((one, 1));
    sockets.restore(&tag).unwrap_err();
    assert!(!flow.cut().is_cancelled());
    assert_eq!(last_of(two), Some((two, 1)));
    assert_eq!(last_of(one), Some((one, 2)));
    // It is tried again with the next step.
    refused.lock().clear();
    assert_eq!(sockets.restore(&tag).unwrap(), 0);
    assert_eq!(last_of(one), Some((one, 1)));
}

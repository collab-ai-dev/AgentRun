use std::sync::Arc;

use super::*;
use crate::judge::Policy;
use crate::support::policy;
use agentrun_network_policy::DenySet;

fn tuple(peer: &str, destination: &str) -> Tuple {
    Tuple {
        peer: peer.parse().unwrap(),
        destination: destination.parse().unwrap(),
    }
}

/// A session's flow place pays for one datagram of the largest size, and not for two.
#[test]
fn a_large_datagram_is_alone_in_its_mailbox() {
    let mut sessions = Sessions::default();
    let tuple = tuple("10.0.0.2:5000", "192.0.2.9:7010");
    let mut mailbox = sessions.open(tuple, vec![0; 8]);
    assert_eq!(sessions.offer(tuple, vec![0; LARGE + 1]), Offered::Full);
    assert_eq!(sessions.offer(tuple, vec![0; LARGE]), Offered::Delivered);
    for length in [8, LARGE] {
        assert_eq!(mailbox.try_recv().unwrap().len(), length);
    }
    let large = vec![0; LARGE + 1];
    assert_eq!(sessions.offer(tuple, large.clone()), Offered::Delivered);
    assert_eq!(mailbox.try_recv().unwrap().len(), LARGE + 1);
    // One whose session ended opens a new one.
    drop(mailbox);
    assert_eq!(sessions.offer(tuple, large.clone()), Offered::New(large));
}

#[test]
fn a_tuple_has_one_session_whose_mailbox_holds_two_datagrams() {
    let mut sessions = Sessions::default();
    let first = tuple("10.0.0.2:5000", "192.0.2.9:7010");
    assert_eq!(
        sessions.offer(first, b"a".to_vec()),
        Offered::New(b"a".to_vec())
    );
    let mut mailbox = sessions.open(first, b"a".to_vec());
    assert_eq!(sessions.offer(first, b"b".to_vec()), Offered::Delivered);
    assert_eq!(sessions.offer(first, b"c".to_vec()), Offered::Full);
    // Another tuple is another session.
    let other = tuple("10.0.0.2:5001", "192.0.2.9:7010");
    assert_eq!(
        sessions.offer(other, b"x".to_vec()),
        Offered::New(b"x".to_vec())
    );
    assert_eq!(mailbox.try_recv().unwrap(), b"a");
    assert_eq!(mailbox.try_recv().unwrap(), b"b");
    // A session that ended is forgotten: its tuple opens a new one.
    drop(mailbox);
    assert_eq!(sessions.len(), 1);
    assert_eq!(
        sessions.offer(first, b"d".to_vec()),
        Offered::New(b"d".to_vec())
    );
    assert!(sessions.is_empty());
    let ended = sessions.open(first, b"d".to_vec());
    drop(ended);
    sessions.sweep();
    assert!(sessions.is_empty());
}

#[tokio::test]
async fn a_datagram_offered_as_its_session_ends_is_the_sessions_or_a_new_one_s() {
    let mut sessions = Sessions::default();
    let tuple = tuple("10.0.0.2:5000", "192.0.2.1:7000");
    let mut mailbox = sessions.open(tuple, b"first".to_vec());
    assert_eq!(mailbox.recv().await.unwrap(), b"first");
    assert_eq!(sessions.offer(tuple, b"late".to_vec()), Offered::Delivered);
    assert_eq!(close(&mut mailbox).await, [b"late".to_vec()]);
    let later = sessions.offer(tuple, b"later".to_vec());
    assert_eq!(later, Offered::New(b"later".to_vec()));
    assert!(sessions.is_empty());
}

#[test]
fn a_datagram_is_judged_by_the_denials_the_node_and_the_policy() {
    let judge = |policy: Policy| Judge {
        denials: Arc::new(DenySet::of_lists("", "203.0.113.0/24", &[]).unwrap()),
        policy: Arc::new(policy),
    };
    let node: IpAddr = "192.0.2.64".parse().unwrap();
    let holds = |address: IpAddr| address == node;
    let verdict = |judge: &Judge, holds, to: SocketAddr| {
        verdict(judge, holds, FlowTransport::Udp(to.port()), to.ip())
    };
    let open = judge(Policy::allow_all());
    assert_eq!(
        verdict(&open, holds, "203.0.113.5:7010".parse().unwrap()),
        Err(Denial::DenySet)
    );
    for held in [
        "192.0.2.64:7010",
        "[::ffff:192.0.2.64]:7010",
        "[64:ff9b::c000:240]:7010",
    ] {
        assert_eq!(
            verdict(&open, holds, held.parse().unwrap()),
            Err(Denial::NodeAddress),
            "{held}"
        );
    }
    assert_eq!(
        verdict(&open, holds, "192.0.2.65:7010".parse().unwrap()),
        Ok(())
    );
    let tcp_only = judge(policy(
        r#"{"allow": {"mode": "rules", "rules": [{"transport": "tcp", "cidrs": ["192.0.2.0/24"]}]}, "deny": []}"#,
    ));
    assert_eq!(
        verdict(&tcp_only, holds, "192.0.2.65:7010".parse().unwrap()),
        Err(Denial::NotAllowed)
    );
    let udp = judge(policy(
        r#"{"allow": {"mode": "rules", "rules": [{"transport": "udp", "cidrs": ["192.0.2.0/24"], "ports": [{"first": 7010, "last": 7010}]}]}, "deny": []}"#,
    ));
    assert_eq!(
        verdict(&udp, holds, "192.0.2.65:7010".parse().unwrap()),
        Ok(())
    );
}

#[test]
fn a_datagram_of_another_server_is_not_the_session_s() {
    let server: SocketAddr = "192.0.2.9:7010".parse().unwrap();
    assert!(is_from(server, server));
    assert!(!is_from("192.0.2.9:7011".parse().unwrap(), server));
    assert!(!is_from("192.0.2.8:7010".parse().unwrap(), server));
    // What the kernel adds to an IPv6 sender does not make it another.
    let scoped = std::net::SocketAddrV6::new("fe80::1".parse().unwrap(), 7_010, 0, 3);
    assert!(is_from(scoped.into(), "[fe80::1]:7010".parse().unwrap()));
}

/// The answers of a guest's queries leave by few sockets, however many servers it names.
#[test]
fn a_listener_keeps_a_reply_socket_for_each_of_the_last_servers_named() {
    let server = |n: u8| SocketAddr::from(([192, 0, 2, n], DNS_PORT));
    let mut replies = Replies::default();
    let first = replies.of(server(0));
    assert!(Arc::ptr_eq(&first, &replies.of(server(0))));
    for n in 1..REPLY_SOCKETS as u8 {
        replies.of(server(n));
    }
    // One more takes the place of the one named longest ago.
    assert!(Arc::ptr_eq(&first, &replies.of(server(0))));
    replies.of(server(100));
    assert_eq!(replies.kept.len(), REPLY_SOCKETS);
    assert!(replies.kept.contains_key(&server(0)));
    assert!(!replies.kept.contains_key(&server(1)));
}

#[test]
fn an_icmp_error_quotes_the_guests_datagram() {
    let tuple = tuple("10.0.0.2:5000", "192.0.2.9:7010");
    let quoted = quote(tuple, 12);
    assert_eq!(
        (quoted.from, quoted.to),
        (tuple.peer.ip(), tuple.destination.ip())
    );
    assert_eq!((quoted.protocol, quoted.length), (17, 8 + 12));
    let port = |at: usize| u16::from_be_bytes([quoted.head[at], quoted.head[at + 1]]);
    assert_eq!((port(0), port(2), port(4)), (5000, 7010, 8 + 12));
}

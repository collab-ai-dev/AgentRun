use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;
use crate::dns::{build_query, rcode};
use agentrun_network_policy::DenySet;

#[test]
fn budgets_are_the_shorter_of_700_ms_and_a_share_and_the_last_takes_the_rest() {
    let total = Duration::from_millis(5_000);
    assert_eq!(attempt_budgets(1, total), vec![total]);
    assert_eq!(
        attempt_budgets(3, total),
        vec![ATTEMPT_CAP, ATTEMPT_CAP, Duration::from_millis(3_600)]
    );
    let short = Duration::from_millis(900);
    assert_eq!(
        attempt_budgets(3, short),
        vec![
            Duration::from_millis(300),
            Duration::from_millis(300),
            Duration::from_millis(300)
        ]
    );
    assert!(attempt_budgets(0, total).is_empty());
}

#[test]
fn servers_inside_the_deny_set_or_of_the_node_are_refused() {
    let denials = DenySet::of_lists("10.1.0.0/16", "203.0.113.0/24", &[]).unwrap();
    let node: IpAddr = "10.1.1.1".parse().unwrap();
    let holds = |address: IpAddr| address == node;
    let ok: SocketAddr = "192.0.2.53:53".parse().unwrap();
    assert!(check_servers(&[ok], &denials, holds).is_ok());
    let denied: SocketAddr = "[64:ff9b::cb00:7101]:53".parse().unwrap();
    assert_eq!(
        check_servers(&[ok, denied], &denials, holds).unwrap_err().1,
        ServerRefusal::Denied
    );
    // The node's address as itself, IPv4-mapped and NAT64-embedded.
    for own in [
        "10.1.1.1:53",
        "[::ffff:10.1.1.1]:53",
        "[64:ff9b::a01:101]:53",
    ] {
        let own: SocketAddr = own.parse().unwrap();
        assert_eq!(
            check_servers(&[own], &denials, holds).unwrap_err().1,
            ServerRefusal::NodeAddress,
            "{own}"
        );
    }
    assert_eq!(
        check_servers(&[ok, ok, ok, ok], &denials, holds)
            .unwrap_err()
            .1,
        ServerRefusal::TooMany
    );
    assert_eq!(ServerRefusal::TooMany.as_str(), "a fourth server");
}

fn reply(code: u8) -> Vec<u8> {
    let mut message = build_query(1, "a.test", 1);
    message[2] = 0x81;
    message[3] = 0x80 | code;
    message
}

#[tokio::test]
async fn a_failing_server_moves_the_query_on_and_the_last_answer_stands() {
    let servers: Vec<SocketAddr> = ["192.0.2.1:53", "192.0.2.2:53", "192.0.2.3:53"]
        .iter()
        .map(|s| s.parse().unwrap())
        .collect();
    let asked = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&asked);
    let (answer, server) = ask_in_order(
        &servers,
        servers[0],
        Duration::from_secs(5),
        move |server| {
            counter.fetch_add(1, Ordering::SeqCst);
            async move {
                match server.ip().to_string().as_str() {
                    "192.0.2.1" => Err(io::ErrorKind::ConnectionRefused.into()),
                    "192.0.2.2" => Ok(reply(rcode::SERVFAIL)),
                    _ => Ok(reply(rcode::NXDOMAIN)),
                }
            }
        },
    )
    .await
    .unwrap();
    assert_eq!(server, servers[2]);
    assert_eq!(answer[3] & 0x0f, rcode::NXDOMAIN);
    assert_eq!(asked.load(Ordering::SeqCst), 3);
}

/// The guest hears the server that failed, and not the one that is silent.
#[tokio::test(start_paused = true)]
async fn a_failing_answer_stands_where_the_last_server_is_silent() {
    let servers = ["192.0.2.1:53", "192.0.2.2:53"].map(|server| server.parse().unwrap());
    let total = Duration::from_secs(5);
    let first = servers[0];
    let ask = |server| async move {
        match server == first {
            true => Ok(reply(rcode::SERVFAIL)),
            false => std::future::pending().await,
        }
    };
    let (answer, server) = ask_in_order(&servers, first, total, ask).await.unwrap();
    assert_eq!((answer[3] & 0x0f, server), (rcode::SERVFAIL, first));
}

#[tokio::test(start_paused = true)]
async fn a_silent_first_server_costs_one_attempt() {
    let servers: Vec<SocketAddr> = ["192.0.2.1:53", "192.0.2.2:53"]
        .iter()
        .map(|s| s.parse().unwrap())
        .collect();
    let started = tokio::time::Instant::now();
    let (_, server) = ask_in_order(
        &servers,
        servers[0],
        Duration::from_secs(5),
        |server| async move {
            if server.port() == 53 && server.ip().to_string() == "192.0.2.1" {
                std::future::pending::<io::Result<Vec<u8>>>().await
            } else {
                Ok(reply(rcode::NOERROR))
            }
        },
    )
    .await
    .unwrap();
    assert_eq!(server, servers[1]);
    assert_eq!(started.elapsed(), ATTEMPT_CAP);
}

#[tokio::test]
async fn no_servers_ask_the_resolver_once() {
    let resolver: SocketAddr = "1.1.1.1:53".parse().unwrap();
    let (_, server) = ask_in_order(&[], resolver, Duration::from_secs(1), |_| async {
        Ok(reply(rcode::REFUSED))
    })
    .await
    .unwrap();
    assert_eq!(server, resolver);
}

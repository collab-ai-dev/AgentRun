use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

use super::*;

fn ends(run: &CancellationToken, stop: &CancellationToken) -> Ends {
    Ends {
        run: run.clone(),
        stop: stop.clone(),
        stalls: None,
    }
}

fn no_end() -> Ends {
    ends(&CancellationToken::new(), &CancellationToken::new())
}

#[tokio::test]
async fn bytes_cross_both_ways_and_half_close_is_kept() {
    let (client, mut client_peer) = duplex(1024);
    let (guest, mut guest_peer) = duplex(1024);
    let relay = tokio::spawn(relay(
        client,
        guest,
        Liveness::Idle(Duration::from_secs(10)),
        no_end(),
    ));
    client_peer.write_all(b"ping").await.unwrap();
    client_peer.shutdown().await.unwrap();
    let mut up = Vec::new();
    guest_peer.read_to_end(&mut up).await.unwrap();
    assert_eq!(up, b"ping");
    // The other direction still flows after the client's half-close.
    guest_peer.write_all(b"pong!").await.unwrap();
    guest_peer.shutdown().await.unwrap();
    let mut down = Vec::new();
    client_peer.read_to_end(&mut down).await.unwrap();
    assert_eq!(down, b"pong!");
    let outcome = relay.await.unwrap();
    assert_eq!(
        outcome,
        RelayOutcome {
            up: 4,
            down: 5,
            end: RelayEnd::Closed
        }
    );
}

#[tokio::test(start_paused = true)]
async fn an_agent_stream_ends_when_either_peer_is_silent() {
    let (client, mut client_peer) = duplex(1024);
    let (guest, _guest_peer) = duplex(1024);
    let relay = tokio::spawn(relay(
        client,
        guest,
        Liveness::Agent(Duration::from_secs(45)),
        no_end(),
    ));
    // The client keeps talking; the guest says nothing.
    for _ in 0..4 {
        tokio::time::sleep(Duration::from_secs(15)).await;
        let _ = client_peer.write_all(b"k").await;
    }
    assert_eq!(relay.await.unwrap().end, RelayEnd::GuestSilent);
}

#[tokio::test(start_paused = true)]
async fn a_port_stream_ends_only_with_no_byte_either_way() {
    let (client, mut client_peer) = duplex(1024);
    let (guest, mut guest_peer) = duplex(1024);
    let relay = tokio::spawn(relay(
        client,
        guest,
        Liveness::Idle(Duration::from_secs(610)),
        no_end(),
    ));
    for _ in 0..3 {
        tokio::time::sleep(Duration::from_secs(600)).await;
        client_peer.write_all(b"x").await.unwrap();
        let mut byte = [0u8; 1];
        guest_peer.read_exact(&mut byte).await.unwrap();
    }
    assert!(!relay.is_finished());
    tokio::time::sleep(Duration::from_secs(611)).await;
    let outcome = relay.await.unwrap();
    assert_eq!(outcome.end, RelayEnd::Idle);
    assert_eq!(outcome.up, 3);
}

#[tokio::test]
async fn a_run_change_or_a_stop_ends_the_stream_at_once() {
    for which in 0..2 {
        let (client, _c) = duplex(64);
        let (guest, _g) = duplex(64);
        let (ended, stop) = (CancellationToken::new(), CancellationToken::new());
        let relay = tokio::spawn(relay(
            client,
            guest,
            Liveness::Idle(Duration::from_secs(600)),
            ends(&ended, &stop),
        ));
        if which == 0 {
            ended.cancel()
        } else {
            stop.cancel()
        }
        let end = relay.await.unwrap().end;
        assert_eq!(
            end,
            if which == 0 {
                RelayEnd::RunEnded
            } else {
                RelayEnd::Stopped
            }
        );
    }
}

/// Of the streams of shared connections, the one whose guest took nothing for the longest time
/// goes when its sandbox has too many.
#[tokio::test(start_paused = true)]
async fn a_stream_whose_guest_takes_nothing_is_one_too_many() {
    let stalls = StallTable::new(agentrun_relay::StallBounds {
        per_sandbox: 1,
        ..Default::default()
    });
    let mut streams = Vec::new();
    for _ in 0..2 {
        let (client, mut client_peer) = duplex(64);
        let (guest, guest_peer) = duplex(64);
        let relay = tokio::spawn(relay(
            client,
            guest,
            Liveness::Idle(Duration::from_secs(600)),
            Ends {
                stalls: Some((Arc::clone(&stalls), crate::support::sandbox(1))),
                ..no_end()
            },
        ));
        let sending = tokio::spawn(async move {
            let _ = client_peer.write_all(&[0; 1024]).await;
        });
        tokio::time::sleep(Duration::from_millis(5)).await;
        streams.push((relay, guest_peer, sending));
    }
    tokio::time::sleep(Duration::from_secs(31)).await;
    assert_eq!(stalls.sweep(), 1);
    let mut streams = streams.into_iter();
    let (first, _guest, _sending) = streams.next().unwrap();
    assert_eq!(first.await.unwrap().end, RelayEnd::Stalled);
    let (second, _guest, _sending) = streams.next().unwrap();
    assert!(!second.is_finished());
}

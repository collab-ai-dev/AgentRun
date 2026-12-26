use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

use super::*;
use crate::drain::Drain;

const BOUNDS: ConnectionBounds = ConnectionBounds {
    head: Duration::from_secs(10),
    idle: Duration::from_secs(75),
    silence: Some(Duration::from_secs(620)),
};

fn connection() -> Arc<ClientConnection> {
    let drain = Drain::new();
    ClientConnection::new(
        "127.0.0.1:1".parse().unwrap(),
        drain.streams().child_token(),
        drain.guard(),
        Slot::free(),
        Crowd::new(0),
        true,
    )
}

/// The seconds until the connection's time is up, and why.
fn due(connection: &ClientConnection, bounds: &ConnectionBounds) -> Option<(u64, Due)> {
    let (at, why) = connection.due(bounds)?;
    let left = at - Instant::now();
    Some(((left.as_secs_f64()).round() as u64, why))
}

#[tokio::test(start_paused = true)]
async fn what_is_open_decides_which_bound_applies() {
    let client = connection();
    let (mut far, near) = duplex(1024);
    let mut socket = ClientSocket::new(near, Arc::clone(&client));
    let mut buffer = [0; 64];
    assert_eq!(due(&client, &BOUNDS), Some((75, Due::Idle)));

    // A head has ten seconds in all, however often another byte of it comes.
    far.write_all(b"GET / ").await.unwrap();
    assert!(socket.read(&mut buffer).await.unwrap() > 0);
    assert_eq!(due(&client, &BOUNDS), Some((10, Due::Head)));
    assert!(!client.is_idle());
    tokio::time::advance(Duration::from_secs(6)).await;
    far.write_all(b"HTTP/1.1\r\n").await.unwrap();
    assert!(socket.read(&mut buffer).await.unwrap() > 0);
    assert_eq!(due(&client, &BOUNDS), Some((4, Due::Head)));

    // A request in hand: each byte either way begins the silence anew.
    let open = client.open();
    let body = open.clone();
    tokio::time::advance(Duration::from_secs(100)).await;
    assert_eq!(due(&client, &BOUNDS), Some((520, Due::Silence)));
    socket.write_all(b"HTTP/1.1 200 OK\r\n").await.unwrap();
    assert_eq!(due(&client, &BOUNDS), Some((620, Due::Silence)));
    drop(open);
    assert_eq!(due(&client, &BOUNDS), Some((620, Due::Silence)));
    assert!(!client.is_idle());

    // The exchange is over: the next one may take its time.
    drop(body);
    assert!(client.is_idle());
    assert_eq!(due(&client, &BOUNDS), Some((75, Due::Idle)));
}

#[tokio::test(start_paused = true)]
async fn without_a_bound_on_silence_an_exchange_waits_for_ever() {
    let client = connection();
    let bounds = ConnectionBounds {
        silence: None,
        ..BOUNDS
    };
    let open = client.open();
    assert_eq!(due(&client, &bounds), None);
    drop(open);
    assert_eq!(due(&client, &bounds), Some((75, Due::Idle)));
}

/// The HTTP library drops the body of an answer when it holds the last bytes of it; the client may
/// not have them for long after.
#[tokio::test(start_paused = true)]
async fn an_answer_that_the_client_has_not_taken_is_still_open() {
    let client = connection();
    let (mut far, near) = duplex(8);
    let mut socket = ClientSocket::new(near, Arc::clone(&client));
    drop(client.open());
    let mut writing = std::pin::pin!(socket.write_all(b"the end of an answer"));
    let early = tokio::time::timeout(Duration::from_secs(100), &mut writing).await;
    assert!(early.is_err());
    assert!(!client.is_idle());
    assert_eq!(due(&client, &BOUNDS), Some((520, Due::Silence)));
    let mut taken = [0; 20];
    let (read, written) = tokio::join!(far.read_exact(&mut taken), writing);
    assert!(read.is_ok() && written.is_ok());
    assert!(client.is_idle());
}

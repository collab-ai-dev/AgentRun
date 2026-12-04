use super::*;

#[tokio::test]
async fn a_relay_passes_each_close_on_and_ends_when_both_ended() {
    let (mut client, a) = tokio::io::duplex(64);
    let (b, mut server) = tokio::io::duplex(64);
    let relay = tokio::spawn(async move { ByteRelay::default().run(a, b).await });
    client.write_all(b"request").await.unwrap();
    client.shutdown().await.unwrap();
    let mut got = Vec::new();
    server.read_to_end(&mut got).await.unwrap();
    assert_eq!(got, b"request", "the client's close reached the server");
    server.write_all(b"answer").await.unwrap();
    server.shutdown().await.unwrap();
    let mut got = Vec::new();
    client.read_to_end(&mut got).await.unwrap();
    assert_eq!(got, b"answer");
    let end = relay.await.unwrap().unwrap();
    assert_eq!(
        end,
        RelayEnd {
            forward: 7,
            backward: 6,
            idle: false
        }
    );
}

#[tokio::test]
async fn an_idle_relay_ends() {
    let (mut client, a) = tokio::io::duplex(64);
    let (b, _server) = tokio::io::duplex(64);
    let relay = ByteRelay {
        idle: Duration::from_millis(30),
        buffer_bytes: 16,
    };
    let task = tokio::spawn(async move { relay.run(a, b).await });
    client.write_all(b"x").await.unwrap();
    let end = task.await.unwrap().unwrap();
    assert!(end.idle);
    assert_eq!(end.forward, 1);
}

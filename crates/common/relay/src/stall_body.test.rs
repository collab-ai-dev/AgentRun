use std::time::Duration;

use agentrun_identity::SandboxId;
use bytes::Bytes;
use http_body_util::BodyExt;
use http_body_util::channel::Channel;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::stall::{StallBounds, StallTable};

#[tokio::test(start_paused = true)]
async fn a_body_nobody_asks_for_its_next_frame_stands_still() {
    let table = StallTable::new(StallBounds {
        per_sandbox: 0,
        ..StallBounds::default()
    });
    let sandbox = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap();
    let end = CancellationToken::new();
    let (mut sender, body) = Channel::<Bytes>::new(4);
    let mut body = StallBody::new(body, Some(table.watch(sandbox, end.clone())));
    sender.send_data(Bytes::from_static(b"one")).await.unwrap();
    body.frame().await.unwrap().unwrap();
    tokio::time::sleep(Duration::from_secs(29)).await;
    assert_eq!(table.sweep(), 0);

    // It asks again and there is nothing: the sender is quiet, the reader does not stand still.
    let asked = tokio::time::timeout(Duration::from_secs(600), body.frame()).await;
    assert!(asked.is_err());
    assert_eq!(table.sweep(), 0);

    sender.send_data(Bytes::from_static(b"two")).await.unwrap();
    body.frame().await.unwrap().unwrap();
    tokio::time::sleep(Duration::from_secs(31)).await;
    assert_eq!(table.sweep(), 1);
    assert!(end.is_cancelled());
}

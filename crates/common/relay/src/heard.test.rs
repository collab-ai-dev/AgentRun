use tokio::io::{AsyncReadExt, AsyncWriteExt, duplex};

use super::*;

#[tokio::test(start_paused = true)]
async fn silence_is_counted_from_the_last_byte_either_way() {
    let heard = Arc::new(Heard::default());
    let (near, mut far) = duplex(64);
    let mut near = HeardIo::new(near, Arc::clone(&heard));
    let bound = Duration::from_millis(100);
    let started = Instant::now();
    let waiting = {
        let heard = Arc::clone(&heard);
        tokio::spawn(async move { heard.silence(bound).await })
    };
    for n in 0..10 {
        tokio::time::sleep(Duration::from_millis(60)).await;
        if n % 2 == 0 {
            near.write_all(b"a").await.unwrap();
            far.read_exact(&mut [0; 1]).await.unwrap();
        } else {
            far.write_all(b"b").await.unwrap();
            near.read_exact(&mut [0; 1]).await.unwrap();
        }
        assert!(!waiting.is_finished(), "at {n}");
    }
    waiting.await.unwrap();
    assert_eq!(started.elapsed().as_millis(), 700);
}

#[tokio::test(start_paused = true)]
async fn a_write_that_waits_moves_nothing() {
    let heard = Arc::new(Heard::default());
    let (near, _far) = duplex(4);
    let mut near = HeardIo::new(near, Arc::clone(&heard));
    let writing = tokio::spawn(async move { near.write_all(&[0; 64]).await });
    let started = Instant::now();
    heard.silence(Duration::from_secs(1)).await;
    assert_eq!(started.elapsed().as_secs(), 1);
    assert!(!writing.is_finished());
}

use std::sync::Arc;

use agentrun_identity::SandboxId;
use tokio::io::{AsyncReadExt, AsyncWriteExt, DuplexStream, duplex};
use tokio::task::JoinHandle;
use tokio_util::sync::CancellationToken;

use super::*;
use crate::stall::{StallBounds, StallTable};

const LONG: Silence = Silence::Both(Duration::from_secs(3_600));

/// The silence of a protocol whose ends both speak.
const SPOKEN: Silence = Silence::EitherEnd {
    heard: Duration::from_secs(45),
    taken: Duration::from_secs(300),
};

struct Copying {
    client: DuplexStream,
    other: DuplexStream,
    stop: CancellationToken,
    copy: JoinHandle<Copied<()>>,
}

fn copying(room: usize, silence: Silence, stall: Option<(Direction, StallWatch)>) -> Copying {
    let (client, near) = duplex(room);
    let (other, far) = duplex(room);
    let stop = CancellationToken::new();
    let own = stop.child_token();
    let copy = tokio::spawn(copy_both(near, far, silence, stall, async move {
        own.cancelled().await;
    }));
    Copying {
        client,
        other,
        stop,
        copy,
    }
}

#[tokio::test]
async fn bytes_cross_both_ways_and_half_close_is_kept() {
    let mut c = copying(1024, LONG, None);
    c.client.write_all(b"ping").await.unwrap();
    c.client.shutdown().await.unwrap();
    let mut up = Vec::new();
    c.other.read_to_end(&mut up).await.unwrap();
    assert_eq!(up, b"ping");
    // The other direction still flows after the client's half-close.
    c.other.write_all(b"pong!").await.unwrap();
    c.other.shutdown().await.unwrap();
    let mut down = Vec::new();
    c.client.read_to_end(&mut down).await.unwrap();
    assert_eq!(down, b"pong!");
    let copied = c.copy.await.unwrap();
    assert_eq!((copied.up, copied.down), (4, 5));
    assert!(matches!(copied.end, CopyEnd::Closed));
}

/// Pieces of every size, over writers that take a little at a time, arrive unchanged.
#[tokio::test]
async fn a_stream_is_the_same_at_the_other_end() {
    for room in [7, 4_096, 300_000] {
        let c = copying(room, LONG, None);
        let mut data = Vec::new();
        let (mut size, mut byte) = (1usize, 0u8);
        while data.len() < 2_000_000 {
            data.extend(std::iter::repeat_n(byte, size));
            size = (size * 7 + 13) % 200_003;
            byte = byte.wrapping_add(1);
        }
        if room == 7 {
            data.truncate(50_000);
        }
        let (mut from_client, to_client) = tokio::io::split(c.client);
        let (mut from_other, to_other) = tokio::io::split(c.other);
        let write = |mut to: tokio::io::WriteHalf<DuplexStream>, data: Vec<u8>| async move {
            let mut sent = 0;
            let mut size = 1;
            while sent < data.len() {
                let end = data.len().min(sent + size);
                to.write_all(&data[sent..end]).await.unwrap();
                sent = end;
                size = (size * 3 + 1) % 70_001;
            }
            to.shutdown().await.unwrap();
        };
        let up = tokio::spawn(write(to_client, data.clone()));
        let down = tokio::spawn(write(to_other, data.clone()));
        let (mut at_other, mut at_client) = (Vec::new(), Vec::new());
        tokio::join!(
            async { from_other.read_to_end(&mut at_other).await.unwrap() },
            async { from_client.read_to_end(&mut at_client).await.unwrap() },
        );
        up.await.unwrap();
        down.await.unwrap();
        assert!(at_other == data, "up, room {room}");
        assert!(at_client == data, "down, room {room}");
        assert_eq!(c.copy.await.unwrap().up, data.len() as u64);
    }
}

#[tokio::test(start_paused = true)]
async fn either_silent_end_ends_a_stream_whose_ends_both_speak() {
    for (which, quiet) in [(0, Quiet::Other), (1, Quiet::Client)] {
        let mut c = copying(1024, SPOKEN, None);
        let started = Instant::now();
        // One end keeps talking; the other says nothing.
        while !c.copy.is_finished() {
            tokio::time::sleep(Duration::from_secs(15)).await;
            let talks = [&mut c.client, &mut c.other][which].write_all(b"k").await;
            drop(talks);
        }
        let end = c.copy.await.unwrap().end;
        assert!(
            matches!(end, CopyEnd::Silent(who) if who == quiet),
            "{end:?}"
        );
        assert!(started.elapsed() <= Duration::from_secs(60));
    }
}

/// An end that closed its side cannot speak: the other's words keep the stream, and their silence
/// ends it.
#[tokio::test(start_paused = true)]
async fn an_end_that_closed_its_side_is_not_silent() {
    let mut c = copying(1024, SPOKEN, None);
    c.client.shutdown().await.unwrap();
    for _ in 0..12 {
        tokio::time::sleep(Duration::from_secs(15)).await;
        c.other.write_all(b"k").await.unwrap();
        c.client.read_exact(&mut [0u8; 1]).await.unwrap();
    }
    assert!(!c.copy.is_finished());
    let last = Instant::now();
    let end = c.copy.await.unwrap().end;
    assert!(matches!(end, CopyEnd::Silent(Quiet::Other)), "{end:?}");
    assert_eq!(last.elapsed().as_secs(), 45);
}

/// While bytes wait for an end, nothing is read from the other, which is not called silent for it:
/// the one that takes nothing has its own, longer bound.
#[tokio::test(start_paused = true)]
async fn an_end_that_takes_nothing_is_told_from_a_silent_one() {
    for took_after in [Some(60), None] {
        let mut c = copying(16, SPOKEN, None);
        let sending = tokio::spawn(async move {
            let _ = c.other.write_all(&[7; 64]).await;
            c.other
        });
        let started = Instant::now();
        // The client says that it lives, and reads nothing.
        let mut turns = 0;
        while !c.copy.is_finished() && took_after.is_none_or(|bound| turns * 15 < bound) {
            tokio::time::sleep(Duration::from_secs(15)).await;
            let _ = c.client.write_all(b"k").await;
            turns += 1;
        }
        if took_after.is_none() {
            let end = c.copy.await.unwrap().end;
            assert!(matches!(end, CopyEnd::Silent(Quiet::ClientTook)), "{end:?}");
            let lasted = started.elapsed().as_secs();
            assert!((300..=315).contains(&lasted), "{lasted}");
            continue;
        }
        let mut read = [0u8; 64];
        c.client.read_exact(&mut read).await.unwrap();
        assert_eq!(read, [7; 64]);
        // The sender is heard again, and its silence counts from now.
        let (mut other, last) = (sending.await.unwrap(), Instant::now());
        let mut said = [0u8; 4];
        other.read_exact(&mut said).await.unwrap();
        assert_eq!(&said, b"kkkk");
        while !c.copy.is_finished() {
            tokio::time::sleep(Duration::from_secs(5)).await;
            let _ = c.client.write_all(b"k").await;
        }
        let end = c.copy.await.unwrap().end;
        assert!(matches!(end, CopyEnd::Silent(Quiet::Other)), "{end:?}");
        assert!((45..=50).contains(&last.elapsed().as_secs()));
        drop(other);
    }
}

#[tokio::test(start_paused = true)]
async fn a_byte_either_way_keeps_a_stream_and_none_ends_it() {
    let mut c = copying(1024, Silence::Both(Duration::from_secs(610)), None);
    for _ in 0..3 {
        tokio::time::sleep(Duration::from_secs(600)).await;
        c.client.write_all(b"x").await.unwrap();
        c.other.read_exact(&mut [0u8; 1]).await.unwrap();
    }
    assert!(!c.copy.is_finished());
    let last = Instant::now();
    let copied = c.copy.await.unwrap();
    assert!(matches!(copied.end, CopyEnd::Silent(Quiet::Both)));
    assert_eq!(copied.up, 3);
    assert_eq!(last.elapsed().as_secs(), 610);
}

/// A reader that takes a little of a large piece now and then is alive, though nothing is read
/// from the sender for all that time.
#[tokio::test(start_paused = true)]
async fn a_slow_reader_is_no_silence() {
    let mut c = copying(16, Silence::Both(Duration::from_secs(100)), None);
    let sending = tokio::spawn(async move {
        c.client.write_all(&[7; 160]).await.unwrap();
        c.client
    });
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_secs(90)).await;
        c.other.read_exact(&mut [0u8; 16]).await.unwrap();
    }
    assert!(!c.copy.is_finished());
    drop(sending.await.unwrap());
}

#[tokio::test]
async fn a_stop_ends_a_stream_at_once() {
    let c = copying(64, LONG, None);
    c.stop.cancel();
    assert!(matches!(c.copy.await.unwrap().end, CopyEnd::Stopped(())));
}

#[tokio::test]
async fn an_end_that_goes_away_ends_the_stream_with_its_error() {
    let mut c = copying(64, LONG, None);
    drop(c.other);
    c.client.write_all(b"for nobody").await.unwrap();
    let copied = c.copy.await.unwrap();
    assert!(
        matches!(copied.end, CopyEnd::Failed(ref error) if error.kind() == io::ErrorKind::BrokenPipe),
        "{copied:?}"
    );
}

/// The direction that is watched is told when its reader takes nothing, and only that one.
#[tokio::test(start_paused = true)]
async fn a_reader_that_takes_nothing_is_told_to_the_table() {
    let sandbox = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap();
    for (watched, ended) in [(Direction::Up, 1), (Direction::Down, 0)] {
        let table = StallTable::new(StallBounds {
            per_sandbox: 0,
            ..StallBounds::default()
        });
        let end = CancellationToken::new();
        let watch = table.watch(sandbox, end.clone());
        let mut c = copying(16, LONG, Some((watched, watch)));
        let sending = tokio::spawn(async move {
            let _ = c.client.write_all(&[7; 1_024]).await;
            c.client
        });
        tokio::time::sleep(Duration::from_secs(29)).await;
        assert_eq!(table.sweep(), 0);
        tokio::time::sleep(Duration::from_secs(2)).await;
        assert_eq!(table.sweep(), ended, "{watched:?}");
        assert_eq!(end.is_cancelled(), ended == 1);
        drop(c.other);
        sending.await.unwrap();
        c.copy.await.unwrap();
        assert_eq!(Arc::strong_count(&table), 1);
    }
}

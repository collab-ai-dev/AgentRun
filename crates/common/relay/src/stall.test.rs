use super::*;

fn sandbox(n: u8) -> SandboxId {
    SandboxId::from_binary(&{
        let mut binary = SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6")
            .unwrap()
            .to_binary();
        binary[15] = n;
        binary
    })
    .unwrap()
}

struct Stream {
    watch: StallWatch,
    end: CancellationToken,
}

fn standing(table: &Arc<StallTable>, of: SandboxId) -> Stream {
    let end = CancellationToken::new();
    let mut watch = table.watch(of, end.clone());
    watch.blocked();
    Stream { watch, end }
}

#[tokio::test(start_paused = true)]
async fn the_longest_of_a_sandbox_above_its_share_goes_and_others_stay() {
    let table = StallTable::new(StallBounds::default());
    let mut streams = Vec::new();
    for _ in 0..65 {
        streams.push(standing(&table, sandbox(1)));
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    let other = standing(&table, sandbox(2));
    assert_eq!(table.sweep(), 0, "none stood still long enough");
    tokio::time::sleep(Duration::from_secs(31)).await;
    assert_eq!(table.sweep(), 1);
    assert!(streams[0].end.is_cancelled());
    assert!(streams[1..].iter().all(|stream| !stream.end.is_cancelled()));
    assert!(!other.end.is_cancelled());
    assert_eq!(table.sweep(), 0, "it is counted once");
}

#[tokio::test(start_paused = true)]
async fn a_reader_that_takes_something_starts_again() {
    let table = StallTable::new(StallBounds {
        per_sandbox: 0,
        ..StallBounds::default()
    });
    let mut stream = standing(&table, sandbox(1));
    for _ in 0..4 {
        tokio::time::sleep(Duration::from_secs(20)).await;
        stream.watch.moved();
        assert_eq!(table.sweep(), 0);
    }
    stream.watch.free();
    tokio::time::sleep(Duration::from_secs(3_600)).await;
    assert_eq!(table.sweep(), 0, "a quiet stream does not stand still");
    stream.watch.blocked();
    tokio::time::sleep(Duration::from_secs(31)).await;
    assert_eq!(table.sweep(), 1);
}

#[tokio::test(start_paused = true)]
async fn the_process_has_a_bound_of_its_own() {
    let table = StallTable::new(StallBounds {
        per_sandbox: 2,
        in_all: 3,
        ..StallBounds::default()
    });
    let streams: Vec<_> = (0..5).map(|n| standing(&table, sandbox(n))).collect();
    tokio::time::sleep(Duration::from_secs(31)).await;
    assert_eq!(table.sweep(), 2);
    let ended = streams.iter().filter(|s| s.end.is_cancelled()).count();
    assert_eq!(ended, 2);
}

#[tokio::test(start_paused = true)]
async fn a_stream_that_ended_leaves_the_table() {
    let table = StallTable::new(StallBounds::default());
    let entries =
        |table: &StallTable| -> usize { table.shards.iter().map(|shard| shard.lock().len()).sum() };
    let quiet = table.watch(sandbox(1), CancellationToken::new());
    assert_eq!(
        entries(&table),
        0,
        "a stream that never waited is not entered"
    );
    let stream = standing(&table, sandbox(1));
    assert_eq!(entries(&table), 1);
    drop((stream, quiet));
    tokio::time::sleep(Duration::from_secs(31)).await;
    table.sweep();
    assert_eq!(entries(&table), 0);
}

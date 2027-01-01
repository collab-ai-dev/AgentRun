use super::*;

/// Looks until the lag is `wanted`, for 10 s at most.
fn until(lag: &Lag, runtime: &Handle, wanted: impl Fn(Duration) -> bool) {
    let give_up = Instant::now() + Duration::from_secs(10);
    while !wanted(lag.look(runtime)) {
        assert!(Instant::now() < give_up, "the lag stays {lag:?}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_stalled_runtime_shows_while_it_stalls_and_not_afterwards() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(1)
        .build()
        .unwrap();
    let lag = Lag::default();
    assert_eq!(lag.look(runtime.handle()), Duration::ZERO);
    let (go, wait) = std::sync::mpsc::channel::<()>();
    let (held, is_held) = std::sync::mpsc::channel::<()>();
    runtime.spawn(async move {
        held.send(()).unwrap();
        wait.recv().unwrap();
    });
    is_held.recv().unwrap();
    // Its one worker is held: the wait grows while nobody answers.
    until(&lag, runtime.handle(), |lag| {
        lag > Duration::from_millis(50)
    });
    go.send(()).unwrap();
    // The wait that was long is told once more, and the next one is short again.
    until(&lag, runtime.handle(), |lag| {
        lag < Duration::from_millis(50)
    });
}

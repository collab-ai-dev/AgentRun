use super::*;

fn vitals(available_percent: u64, pressure: f64) -> Vitals {
    Vitals {
        meminfo_kib: BTreeMap::from([
            ("MemTotal".to_owned(), 1_000),
            ("MemAvailable".to_owned(), available_percent * 10),
        ]),
        pressure_memory_some_avg10: Some(pressure),
        ..Vitals::default()
    }
}

#[test]
fn a_run_stops_before_the_memory_is_gone_and_gives_up_its_commands_at_half_of_that() {
    let mut guard = Guard::new(10);
    assert_eq!(guard.judge(&vitals(10, 0.0)), Verdict::Go);
    assert_eq!(guard.judge(&vitals(9, 0.0)), Verdict::Stop(Why::Memory));
    assert_eq!(guard.judge(&vitals(4, 0.0)), Verdict::Drop(Why::Memory));
    // A host that tells nothing is not guarded, and not stopped either.
    assert_eq!(guard.judge(&Vitals::default()), Verdict::Go);
}

#[test]
fn a_host_that_thrashes_for_a_minute_stops_a_run() {
    let mut guard = Guard::new(10);
    for _ in 0..THRASHING_READINGS - 1 {
        assert_eq!(guard.judge(&vitals(50, 30.0)), Verdict::Go);
    }
    assert_eq!(guard.judge(&vitals(50, 1.0)), Verdict::Go);
    for _ in 0..THRASHING_READINGS - 1 {
        assert_eq!(guard.judge(&vitals(50, 30.0)), Verdict::Go);
    }
    assert_eq!(guard.judge(&vitals(50, 30.0)), Verdict::Stop(Why::Pressure));
}

#[test]
fn a_tally_times_what_succeeded_and_counts_what_failed() {
    let played = |kind: &str, guest_us: Option<u64>, failure: Option<&str>| Played {
        window: 1,
        place: 0,
        template: "-".to_owned(),
        recording: kind.to_owned(),
        step: 0,
        kind: kind.to_owned(),
        at_secs: 0.0,
        took_us: 20,
        guest_us,
        exit: None,
        failure: failure.map(str::to_owned),
    };
    let tally = Tally::of(&[
        played("look", Some(10), None),
        played("look", Some(14), None),
        played("look", Some(900), Some("exited 1")),
        played("walk", None, Some("no answer")),
    ]);
    assert_eq!((tally.calls, tally.failed), (4, 2));
    let look = &tally.kinds["look"];
    assert_eq!((look.count, look.failed), (3, 1));
    assert_eq!(look.guest_us.unwrap().max, 14);
    assert_eq!(tally.kinds["walk"].guest_us, None);
    assert_eq!(tally.failures["look: exited 1"], 1);
    assert_eq!(tally.failures["walk: no answer"], 1);
}

/// A node at its limit: it refuses every create, and has nothing else to say.
async fn full_node() -> (String, tokio::task::JoinHandle<()>) {
    use axum::Json;
    use axum::http::StatusCode;
    use axum::routing::post;
    let refused = || async {
        let error = json!({
            "code": "node_capacity_exceeded", "message": "full", "retryable": true,
            "request_id": "r-1"
        });
        (StatusCode::TOO_MANY_REQUESTS, Json(error))
    };
    let app = axum::Router::new().route("/v1/sandboxes", post(refused));
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let serving = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{address}"), serving)
}

#[tokio::test]
async fn a_run_whose_creates_are_refused_fails_and_keeps_its_report() {
    use clap::Parser as _;

    use crate::density::args::{Command, DensityArgs};
    let (endpoint, serving) = full_node().await;
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name).to_str().unwrap().to_owned();
    std::fs::write(path("token"), "t\n").unwrap();
    let flags = format!(
        "density run --endpoint {endpoint} --token-file {} --template app-1=17 --creates 3 \
         --idle-secs 0 --gaps-secs 1 --window-secs 1 --quiet-secs 0 --settle-secs 0 \
         --min-available-percent 1 --log {} --played {}",
        path("token"),
        path("log"),
        path("played")
    );
    let parsed = DensityArgs::try_parse_from(flags.split_whitespace()).unwrap();
    let Command::Run(args) = parsed.command else {
        panic!("no run");
    };
    let outcome = run(&args).await.unwrap();
    serving.abort();
    let burst = &outcome.report["burst"];
    assert_eq!((&burst["asked"], &burst["created"]), (&json!(3), &json!(0)));
    let failures = burst["failures"].as_object().unwrap();
    assert_eq!(failures.values().next(), Some(&json!(3)), "{failures:?}");
    assert_eq!(outcome.report["bench"], "density");
    assert_eq!(outcome.report["residue"]["undeleted"], 0);
    assert!(outcome.faults[0].starts_with("3 sandboxes were asked for, 0 created"));
    // Every line of the log is whole, the creates among them.
    let log = std::fs::read_to_string(path("log")).unwrap();
    let events: Vec<Value> = log
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    let creates = events.iter().filter(|event| event["event"] == "create");
    assert_eq!(creates.count(), 3);
    assert!(
        std::fs::read_to_string(path("played"))
            .unwrap()
            .starts_with("# commands=")
    );
}

#[test]
fn what_a_node_said_last_of_its_settings_is_read_from_its_log() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("node.log");
    std::fs::write(
        &path,
        "INFO x: what a guest's memory depends on: a=1 b=2\nother\n\
         INFO x: what a guest's memory depends on: a=3 b=4\nlast\n",
    )
    .unwrap();
    assert_eq!(said_settings(&path).as_deref(), Some("a=3 b=4"));
    std::fs::write(&path, "nothing\n").unwrap();
    assert_eq!(said_settings(&path), None);
}

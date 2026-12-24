use crate::testing::{FakeNode, sandbox};
use crate::{DiagnosticsAsk, StartOptions};

fn recorded() -> StartOptions {
    StartOptions {
        diagnostics: Some(DiagnosticsAsk {
            period_secs: Some(2),
            top_n: Some(4),
            watermark_percent: None,
            include_cmdline: true,
        }),
        ..StartOptions::default()
    }
}

#[test]
fn a_create_that_asks_is_drained_and_its_samples_read_back() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = sandbox();
    engine
        .create_with_options(node.boot_request(id), recorded())
        .unwrap();
    let quiet = node.create();

    let first = engine.drain_diagnostics();
    assert_eq!((first.asked, first.answered, first.samples), (1, 1, 1));
    engine.flush_diagnostics();
    let second = engine.drain_diagnostics();
    assert_eq!(second.samples, 1, "only the sample no offer confirmed");
    engine.flush_diagnostics();

    let drains = node.guest.script.lock().drains.clone();
    assert_eq!(drains, vec![(id, None), (id, Some(1))]);
    assert!(drains.iter().all(|(drained, _)| *drained != quiet));

    let read = engine.read_diagnostics(id, 0, i64::MAX, 100).unwrap();
    assert!(!read.truncated);
    let seqs: Vec<_> = read.samples.iter().map(|s| s.body["seq"].clone()).collect();
    assert_eq!(seqs, vec![serde_json::json!(1), serde_json::json!(2)]);
    let instance = &read.samples[0].instance;
    assert_eq!(instance["template_ref"], crate::testing::TEMPLATE);
    assert_eq!(instance["class"], "latency_sensitive");

    // The quiet sandbox holds a row but nothing recorded; an unknown one is not found.
    assert!(
        engine
            .read_diagnostics(quiet, 0, i64::MAX, 10)
            .unwrap()
            .samples
            .is_empty()
    );
    // Stock is nobody's until a take hands it over.
    let stock = sandbox();
    let key = "boot:t0a1b2c3:none:2x2048:none.1:latency_sensitive:unlimited";
    let build = crate::entry::warm::warm_request(node.boot_request(stock), key);
    engine.build_warm(build).unwrap();
    for unread in [sandbox(), stock] {
        assert!(matches!(
            engine.read_diagnostics(unread, 0, i64::MAX, 10),
            Err(crate::EngineError::NotFound { .. })
        ));
    }
}

#[test]
fn a_silent_guest_is_asked_and_confirms_nothing() {
    let node = FakeNode::new();
    let engine = node.engine();
    let id = sandbox();
    engine
        .create_with_options(node.boot_request(id), recorded())
        .unwrap();
    for backend in node.host.live() {
        node.host.set_silent(backend, true);
    }
    let report = engine.drain_diagnostics();
    assert_eq!((report.asked, report.answered), (1, 0));
    for backend in node.host.live() {
        node.host.set_silent(backend, false);
    }
    engine.drain_diagnostics();
    let drains = node.guest.script.lock().drains.clone();
    assert_eq!(
        drains,
        vec![(id, None)],
        "the silent ask was never recorded"
    );
}

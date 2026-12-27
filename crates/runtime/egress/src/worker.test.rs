use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_network_policy::{CanonicalPolicy, FlowTransport};

use super::*;
use crate::admission::tests::admit;

#[derive(Default)]
struct FakeBinder {
    binds: AtomicUsize,
    refuse: bool,
}

impl Binder for FakeBinder {
    fn bind(
        &self,
        _hub: Option<OwnedFd>,
        _jail: Option<&wire::NamespaceIdentity>,
        _admission: &Arc<Admission>,
    ) -> Result<Bound, String> {
        self.binds.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        if self.refuse {
            return Err("cannot bind".into());
        }
        Ok(Box::new(()))
    }
}

fn worker(max_executions: u32) -> Worker<FakeBinder> {
    let settings = WorkerSettings {
        max_executions,
        ..WorkerSettings::default()
    };
    let identity = WorkerIdentity {
        id: vec![1; 16],
        version: "v".repeat(64),
        pid: 42,
        start_time: 7,
        started_at: 1,
    };
    Worker::new(
        settings,
        identity,
        Arc::new(Denials::of_lists("", "").unwrap()),
        FakeBinder::default(),
    )
}

fn key(mark: u32) -> wire::AdmissionKey {
    wire::AdmissionKey {
        network_epoch: "e1".into(),
        mark,
    }
}

fn admitted(answers: &[wire::from_net::Message]) -> bool {
    matches!(answers, [wire::from_net::Message::Admitted(_)])
}

#[test]
fn an_admission_is_served_counted_and_retired() {
    let mut worker = worker(50);
    let answers = worker.apply(wire::to_net::Message::Admit(admit(7)), None, 1_000);
    assert!(admitted(&answers), "{answers:?}");
    let usage = worker.apply(
        wire::to_net::Message::Usage(wire::UsageAsk {
            ask: 3,
            key: Some(key(7)),
            counters: Some(wire::LinkCounters {
                rx_bytes: 150,
                rx_packets: 3,
                tx_bytes: 80,
                tx_packets: 2,
            }),
        }),
        None,
        0,
    );
    match &usage[..] {
        [wire::from_net::Message::Usage(answer)] => {
            let traffic = answer.traffic.unwrap();
            assert_eq!(
                (
                    traffic.from_guest_bytes,
                    traffic.to_guest_bytes,
                    traffic.since_ms
                ),
                (50, 30, 1_000)
            );
        }
        other => panic!("{other:?}"),
    }
    let cut = worker
        .admission(&AdmissionKey::of(&key(7)))
        .unwrap()
        .cut
        .clone();
    let retired = worker.apply(
        wire::to_net::Message::Retire(wire::Retire { key: Some(key(7)) }),
        None,
        0,
    );
    assert!(matches!(
        &retired[..],
        [wire::from_net::Message::Retired(_)]
    ));
    assert!(cut.is_cancelled(), "retirement ends its flows");
    assert_eq!(worker.served(), 0);
    let none = worker.apply(
        wire::to_net::Message::Usage(wire::UsageAsk {
            ask: 4,
            key: Some(key(7)),
            counters: None,
        }),
        None,
        0,
    );
    assert!(
        matches!(&none[..], [wire::from_net::Message::Usage(answer)] if answer.traffic.is_none())
    );
}

#[test]
fn an_admission_with_a_limit_of_its_own_holds_its_flows_to_it() {
    let mut worker = worker(50);
    let mut own = admit(7);
    own.open_flows = Some(2);
    for (admit, mark, most) in [(own, 7, 2), (admit(8), 8, 1_024)] {
        worker.apply(wire::to_net::Message::Admit(admit), None, 0);
        let served = worker.admission(&AdmissionKey::of(&key(mark))).unwrap();
        let held: Vec<_> = std::iter::from_fn(|| served.budget.flows.take().ok()).collect();
        assert_eq!(held.len(), most);
    }
}

#[test]
fn a_served_admission_admitted_again_keeps_its_baseline() {
    let mut worker = worker(50);
    worker.apply(wire::to_net::Message::Admit(admit(7)), None, 1_000);
    let mut again = admit(7);
    again.counters = Some(wire::LinkCounters {
        rx_bytes: 999,
        ..Default::default()
    });
    assert!(admitted(&worker.apply(
        wire::to_net::Message::Admit(again),
        None,
        2_000
    )));
    let baseline = worker
        .admission(&AdmissionKey::of(&key(7)))
        .unwrap()
        .baseline
        .unwrap();
    assert_eq!(
        (baseline.counters.rx_bytes, baseline.since_ms),
        (100, 1_000)
    );
}

#[test]
fn a_served_admission_admitted_again_as_it_is_keeps_its_flows_and_binds_nothing() {
    let mut worker = worker(50);
    worker.apply(wire::to_net::Message::Admit(admit(7)), None, 1_000);
    let served = Arc::clone(worker.admission(&AdmissionKey::of(&key(7))).unwrap());
    // A new connection's replay, or a restarted control process, states it as it is served.
    assert!(admitted(&worker.apply(
        wire::to_net::Message::Admit(admit(7)),
        None,
        2_000
    )));
    assert!(
        !served.cut.is_cancelled(),
        "an admission sent again as it is served cuts no flow"
    );
    assert_eq!(worker.binder.binds.load(Ordering::SeqCst), 1);
    assert!(Arc::ptr_eq(
        &served,
        worker.admission(&AdmissionKey::of(&key(7))).unwrap()
    ));
    // One that names other forwards is another admission of the key: bound anew.
    let mut changed = admit(7);
    changed.forwards.clear();
    assert!(admitted(&worker.apply(
        wire::to_net::Message::Admit(changed),
        None,
        3_000
    )));
    assert!(served.cut.is_cancelled());
    assert_eq!(worker.binder.binds.load(Ordering::SeqCst), 2);
    assert_eq!(worker.served(), 1);
}

#[test]
fn a_state_retires_unlisted_admissions_and_answers_the_retiring() {
    let mut worker = worker(50);
    worker.apply(wire::to_net::Message::Admit(admit(1)), None, 0);
    worker.apply(wire::to_net::Message::Admit(admit(2)), None, 0);
    let answers = worker.apply(
        wire::to_net::Message::State(wire::State {
            routes: vec![],
            admissions: vec![key(2)],
            retiring: vec![key(9)],
        }),
        None,
        0,
    );
    assert_eq!(worker.served(), 1);
    assert!(worker.admission(&AdmissionKey::of(&key(2))).is_some());
    assert!(
        matches!(&answers[..], [wire::from_net::Message::Retired(retired)] if retired.key == Some(key(9)))
    );
}

#[test]
fn an_admission_of_an_unprepared_policy_or_past_the_group_is_refused() {
    let mut worker = worker(1);
    let mut unprepared = admit(1);
    if let Some(identity) = unprepared.identity.as_mut() {
        identity.policy_digest = "sha256:00".into();
    }
    assert!(matches!(
        &worker.apply(wire::to_net::Message::Admit(unprepared), None, 0)[..],
        [wire::from_net::Message::AdmitRefused(_)]
    ));
    assert!(admitted(&worker.apply(
        wire::to_net::Message::Admit(admit(1)),
        None,
        0
    )));
    let mut other_execution = admit(2);
    if let Some(identity) = other_execution.identity.as_mut() {
        identity.sandbox_id = "another".into();
    }
    assert!(matches!(
        &worker.apply(wire::to_net::Message::Admit(other_execution), None, 0)[..],
        [wire::from_net::Message::AdmitRefused(refused)] if refused.reason.contains("executions")
    ));
}

#[test]
fn prepared_content_and_a_binding_judge_the_admission_and_a_transfer_replaces_it() {
    let mut worker = worker(50);
    let document =
        CanonicalPolicy::from_json(br#"{"allow": {"mode": "none"}, "deny": []}"#).unwrap();
    let digest = document.digest().to_string();
    worker.apply(
        wire::to_net::Message::PolicyContent(wire::PolicyContent {
            digest: digest.clone(),
            canonical: document.canonical_bytes().into_bytes(),
        }),
        None,
        0,
    );
    worker.apply(
        wire::to_net::Message::PolicyBinding(wire::PolicyBinding {
            digest: "binding-none".into(),
            restrictions: vec![digest],
            has_grants: false,
            grants: vec![],
            inspection: true,
            dns: vec![],
        }),
        None,
        0,
    );
    let mut bound = admit(5);
    if let Some(identity) = bound.identity.as_mut() {
        identity.policy_digest = "binding-none".into();
    }
    assert!(admitted(&worker.apply(
        wire::to_net::Message::Admit(bound),
        None,
        0
    )));
    let judge = worker
        .admission(&AdmissionKey::of(&key(5)))
        .unwrap()
        .judge
        .clone();
    assert!(
        judge
            .by_address(FlowTransport::Tcp(443), "192.0.2.1".parse().unwrap())
            .is_err()
    );

    // The admission its listeners were bound for.
    let listened = std::sync::Arc::clone(worker.admission(&AdmissionKey::of(&key(5))).unwrap());
    let identity = |mark: u32, digest: &str| wire::AdmissionIdentity {
        network_epoch: "e1".into(),
        sandbox_id: "sbx".into(),
        generation: 3,
        admission: 4,
        mark,
        policy_digest: digest.into(),
    };
    for phase in [
        wire::PolicyTransferPhase::Prepare,
        wire::PolicyTransferPhase::Publish,
    ] {
        let answers = worker.apply(
            wire::to_net::Message::PolicyTransfer(wire::PolicyTransfer {
                operation: vec![1],
                previous: Some(identity(5, "binding-none")),
                next: Some(identity(6, "")),
                phase: phase as i32,
                budget_ms: 100,
            }),
            None,
            0,
        );
        assert!(
            matches!(&answers[..], [wire::from_net::Message::PolicyTransferAck(ack)] if ack.error.is_none()),
            "{answers:?}"
        );
    }
    let replaced = worker.admission(&AdmissionKey::of(&key(6))).unwrap();
    assert!(
        replaced
            .judge
            .by_address(FlowTransport::Tcp(443), "192.0.2.1".parse().unwrap())
            .is_ok()
    );
    // The served admission is the replacement's: new connections carry its mark, and the
    // previous key still names it.
    assert_eq!(replaced.identity.mark, 6);
    // The listeners bound for the previous admission serve new flows under the replacement.
    let current = crate::admission::Admission::current(&listened);
    assert_eq!(current.identity.mark, 6);
    assert!(
        current
            .judge
            .by_address(FlowTransport::Tcp(443), "192.0.2.1".parse().unwrap())
            .is_ok()
    );
    assert_eq!(worker.served(), 1);
    assert_eq!(
        worker
            .admission(&AdmissionKey::of(&key(5)))
            .unwrap()
            .identity
            .mark,
        6
    );
    let cut = replaced.cut.clone();
    // A State that permits the replacement keeps it.
    worker.apply(
        wire::to_net::Message::State(wire::State {
            routes: vec![],
            admissions: vec![key(6)],
            retiring: vec![],
        }),
        None,
        0,
    );
    assert_eq!(worker.served(), 1);
    assert!(!cut.is_cancelled());
    // Retiring the replacement's key ends what it serves.
    worker.apply(
        wire::to_net::Message::Retire(wire::Retire { key: Some(key(6)) }),
        None,
        0,
    );
    assert_eq!(worker.served(), 0);
    assert!(cut.is_cancelled());
}

#[test]
fn an_inventory_names_the_worker_and_its_admissions() {
    let mut worker = worker(50);
    worker.apply(wire::to_net::Message::Admit(admit(1)), None, 0);
    let answers = worker.apply(wire::to_net::Message::Inspect(wire::Inspect {}), None, 0);
    match &answers[..] {
        [wire::from_net::Message::Inventory(inventory)] => {
            assert_eq!(inventory.worker.as_ref().unwrap().max_executions, 50);
            assert_eq!(inventory.admissions.len(), 1);
            assert_eq!(inventory.admissions[0].generation, 3);
            assert_eq!(inventory.status.unwrap().pid, 42);
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_bind_failure_is_an_admit_refusal() {
    let mut worker = Worker::new(
        WorkerSettings::default(),
        WorkerIdentity {
            id: vec![],
            version: String::new(),
            pid: 1,
            start_time: 0,
            started_at: 0,
        },
        Arc::new(Denials::of_lists("", "").unwrap()),
        FakeBinder {
            binds: AtomicUsize::new(0),
            refuse: true,
        },
    );
    assert!(matches!(
        &worker.apply(wire::to_net::Message::Admit(admit(1)), None, 0)[..],
        [wire::from_net::Message::AdmitRefused(refused)] if refused.reason == "cannot bind"
    ));
    assert_eq!(worker.binder.binds.load(Ordering::SeqCst), 1);
}

#[test]
fn export_entries_need_a_served_admission_and_a_held_image() {
    let mut worker = worker(50);
    let entry = wire::ExportEntry {
        index: 0,
        tree: wire::ExportTree::Exports as i32,
        name: "tools".into(),
        digest: vec![9; 32],
        toolkit: "tk".into(),
    };
    let add = |entries: Vec<wire::ExportEntry>| {
        wire::to_net::Message::ExportAdd(wire::ExportAdd {
            ask: 1,
            key: Some(key(1)),
            entries,
        })
    };
    let refused = worker.apply(add(vec![entry.clone()]), None, 0);
    assert!(
        matches!(&refused[..], [wire::from_net::Message::ExportAdded(added)] if added.refused.is_some())
    );
    worker.apply(wire::to_net::Message::Admit(admit(1)), None, 0);
    let no_image = worker.apply(add(vec![entry.clone()]), None, 0);
    assert!(
        matches!(&no_image[..], [wire::from_net::Message::ExportAdded(added)] if added.refused.is_some())
    );
    worker.apply(
        wire::to_net::Message::ExportImage(wire::ExportImage {
            digest: vec![9; 32],
            length: 4_096,
        }),
        None,
        0,
    );
    let added = worker.apply(add(vec![entry]), None, 0);
    assert!(
        matches!(&added[..], [wire::from_net::Message::ExportAdded(added)] if added.refused.is_none())
    );
    assert_eq!(
        worker
            .exports
            .read()
            .table(&AdmissionKey::of(&key(1)))
            .len(),
        1
    );
}

/// An admission stated again with a longer table goes on as it is and serves the new entry; one
/// with a shorter table is refused, and goes on as it is too.
#[test]
fn a_restated_admission_adds_the_exports_it_lacked_and_keeps_those_it_has() {
    let mut worker = worker(50);
    let export = |index: u32, name: &str| wire::ExportEntry {
        index,
        tree: wire::ExportTree::Exports as i32,
        name: name.into(),
        digest: vec![9; 32],
        toolkit: "tk".into(),
    };
    let stated = |entries: Vec<wire::ExportEntry>| {
        let mut admit = admit(1);
        admit.exports = Some(wire::Exports {
            guests: vec![crate::admission::tests::listener([169, 254, 0, 21], 2_048)],
            entries,
        });
        wire::to_net::Message::Admit(admit)
    };
    worker.apply(
        wire::to_net::Message::ExportImage(wire::ExportImage {
            digest: vec![9; 32],
            length: 4_096,
        }),
        None,
        0,
    );
    let served = AdmissionKey::of(&key(1));
    assert!(admitted(&worker.apply(
        stated(vec![export(0, "a")]),
        None,
        0
    )));
    let admission = Arc::clone(worker.admission(&served).unwrap());
    let both = vec![export(0, "a"), export(1, "b")];
    assert!(admitted(&worker.apply(stated(both), None, 0)));
    assert_eq!(worker.exports.read().table(&served).len(), 2);
    let refused = worker.apply(stated(vec![export(0, "a")]), None, 0);
    assert!(
        matches!(&refused[..], [wire::from_net::Message::AdmitRefused(refused)] if refused.reason.contains("lacks the export entry")),
        "{refused:?}"
    );
    assert_eq!(worker.exports.read().table(&served).len(), 2);
    assert!(Arc::ptr_eq(&admission, worker.admission(&served).unwrap()));
    assert_eq!(worker.binder.binds.load(Ordering::SeqCst), 1);
}

#[test]
fn a_prepare_retags_live_flows_a_close_gives_them_back_and_a_publish_keeps_the_exports() {
    let tagged = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let recorder = Arc::clone(&tagged);
    let mut worker = worker(50).with_tagger(move |_socket, mark| {
        recorder.lock().push(mark);
        Ok(())
    });
    let mut exported = admit(5);
    exported.exports = Some(wire::Exports {
        guests: vec![crate::admission::tests::listener([169, 254, 0, 21], 2_048)],
        entries: vec![],
    });
    assert!(admitted(&worker.apply(
        wire::to_net::Message::Admit(exported),
        None,
        0
    )));
    let admission = Arc::clone(worker.admission(&AdmissionKey::of(&key(5))).unwrap());
    assert!(admission.exports.is_some());
    // A forward's flow and an unproven one.
    let socket = || OwnedFd::from(tempfile::tempfile().unwrap());
    let forward = admission
        .sockets
        .register(Some(socket()), admission.cut.child_token());
    forward.prove(crate::live::Proof::Node, Some(socket()));
    let unproven = admission
        .sockets
        .register(Some(socket()), admission.cut.child_token());

    let identity = |mark: u32| wire::AdmissionIdentity {
        network_epoch: "e1".into(),
        sandbox_id: "sbx".into(),
        generation: 3,
        admission: 4,
        mark,
        policy_digest: String::new(),
    };
    let transfer = |worker: &mut Worker<FakeBinder>, phase: wire::PolicyTransferPhase| {
        let answers = worker.apply(
            wire::to_net::Message::PolicyTransfer(wire::PolicyTransfer {
                operation: vec![2],
                previous: Some(identity(5)),
                next: Some(identity(6)),
                phase: phase as i32,
                budget_ms: 100,
            }),
            None,
            0,
        );
        assert!(
            matches!(&answers[..], [wire::from_net::Message::PolicyTransferAck(ack)] if ack.error.is_none()),
            "{answers:?}"
        );
    };
    transfer(&mut worker, wire::PolicyTransferPhase::Prepare);
    assert_eq!(*tagged.lock(), vec![6, 6], "both of the forward's sockets");
    assert!(unproven.cut().is_cancelled());
    assert!(!forward.cut().is_cancelled());

    // Abandoned before its publication: the marks go back.
    transfer(&mut worker, wire::PolicyTransferPhase::Close);
    assert_eq!(*tagged.lock(), vec![6, 6, 5, 5]);

    // Prepared and published: the replacement serves the export table under its key, and the
    // previous key names it still.
    worker
        .exports
        .write()
        .add_image_bytes([3; 32], Box::new(crate::support::sample_toolkit()));
    worker
        .exports
        .write()
        .add_entries(
            &AdmissionKey::of(&key(5)),
            &[wire::ExportEntry {
                index: 0,
                tree: wire::ExportTree::Exports as i32,
                name: "tools".into(),
                digest: vec![3; 32],
                toolkit: "tk".into(),
            }],
        )
        .unwrap();
    transfer(&mut worker, wire::PolicyTransferPhase::Prepare);
    transfer(&mut worker, wire::PolicyTransferPhase::Publish);
    let exports = worker.exports.read();
    assert_eq!(exports.table(&AdmissionKey::of(&key(6))).len(), 1);
    assert_eq!(exports.table(&AdmissionKey::of(&key(5))).len(), 1);
    drop(exports);
    let replaced = worker.admission(&AdmissionKey::of(&key(6))).unwrap();
    assert!(replaced.exports.is_some());
    assert_eq!(
        replaced.sockets.len(),
        2,
        "the replacement keeps the live flows"
    );
    // A close after the publication leaves the replacement's marks alone.
    let before = tagged.lock().len();
    transfer(&mut worker, wire::PolicyTransferPhase::Close);
    assert_eq!(tagged.lock().len(), before);
    // Its retirement forgets the table and the image no table names.
    worker.retire(&AdmissionKey::of(&key(6)));
    assert_eq!(worker.exports.read().images(), 0);
}

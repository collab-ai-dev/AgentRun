use std::sync::atomic::{AtomicUsize, Ordering};

use agentrun_network_policy::{CanonicalPolicy, DenySet, FlowTransport};
use futures_util::FutureExt;

use super::*;
use crate::admission::tests::admit;
use crate::live::{LiveFlowGuard, Marked, Proof};
use crate::roster::RosterEntry;

#[derive(Default)]
struct FakeBinder {
    binds: AtomicUsize,
    refuse: bool,
    /// Whether an admission's listener is among its live sockets.
    listens: bool,
}

impl Binder for FakeBinder {
    fn bind(
        &self,
        _hub: Option<OwnedFd>,
        _jail: Option<&wire::NamespaceIdentity>,
        admission: &Arc<Admission>,
    ) -> Binds {
        self.binds.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        let mut outcome: Result<Bound, String> = Ok(Box::new(()));
        if self.refuse {
            outcome = Err("cannot bind".into());
        } else if self.listens {
            let cut = admission.cut.child_token();
            let listener = Marked::new(socket(), admission.mark());
            outcome = Ok(Box::new(admission.sockets.register_listener(listener, cut)));
        }
        Box::pin(std::future::ready(outcome))
    }
}

fn socket() -> OwnedFd {
    OwnedFd::from(tempfile::tempfile().unwrap())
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
        Arc::new(DenySet::of_lists("", "", &[]).unwrap()),
        FakeBinder::default(),
    )
}

fn key(mark: u32) -> wire::AdmissionKey {
    wire::AdmissionKey {
        network_epoch: "e1".into(),
        mark,
    }
}

/// What the worker answers to `message`, all of it said at once, or as soon as listeners are bound.
fn said(
    worker: &mut Worker<FakeBinder>,
    message: wire::to_net::Message,
) -> Vec<wire::from_net::Message> {
    said_at(worker, message, 0)
}

fn said_at(
    worker: &mut Worker<FakeBinder>,
    message: wire::to_net::Message,
    now_ms: i64,
) -> Vec<wire::from_net::Message> {
    let replies = worker.apply(message, None, now_ms).into_iter();
    replies
        .map(|reply| match reply {
            Reply::Now(message) => message,
            Reply::Gone(ending) => panic!("{ending:?} is waited for"),
            Reply::Opens(opening) => worker.opened(opening.over().now_or_never().unwrap()),
        })
        .collect()
}

/// What the worker answers to `admit`, however long its bind takes.
async fn answered(worker: &mut Worker<FakeBinder>, admit: wire::Admit) -> wire::from_net::Message {
    let admit = wire::to_net::Message::Admit(admit);
    let mut replies = worker.apply(admit, None, 0);
    match (replies.pop(), replies.pop()) {
        (Some(Reply::Opens(opening)), None) => worker.opened(opening.over().await),
        other => panic!("{other:?}"),
    }
}

fn admitted(answers: &[wire::from_net::Message]) -> bool {
    matches!(answers, [wire::from_net::Message::Admitted(_)])
}

/// `admit` of another slot: its listener is at `port`.
fn at(port: u32, mut admit: wire::Admit) -> wire::Admit {
    admit.listeners = vec![crate::admission::tests::listener([10, 240, 0, 1], port)];
    admit
}

#[test]
fn an_admission_is_served_counted_and_retired() {
    let mut worker = worker(50);
    let answers = said_at(&mut worker, wire::to_net::Message::Admit(admit(7)), 1_000);
    assert!(admitted(&answers), "{answers:?}");
    let usage = said(
        &mut worker,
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
    let retired = said(
        &mut worker,
        wire::to_net::Message::Retire(wire::Retire { key: Some(key(7)) }),
    );
    assert!(matches!(
        &retired[..],
        [wire::from_net::Message::Retired(_)]
    ));
    assert!(cut.is_cancelled(), "retirement ends its flows");
    assert_eq!(worker.served(), 0);
    let none = said(
        &mut worker,
        wire::to_net::Message::Usage(wire::UsageAsk {
            ask: 4,
            key: Some(key(7)),
            counters: None,
        }),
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
    for (admit, mark, most) in [(own, 7, 2), (at(15_002, admit(8)), 8, 1_024)] {
        said_at(&mut worker, wire::to_net::Message::Admit(admit), 0);
        let served = worker.admission(&AdmissionKey::of(&key(mark))).unwrap();
        let held: Vec<_> = std::iter::from_fn(|| served.budget.flows.take().ok()).collect();
        assert_eq!(held.len(), most);
    }
}

#[test]
fn a_served_admission_admitted_again_keeps_its_baseline() {
    let mut worker = worker(50);
    said_at(&mut worker, wire::to_net::Message::Admit(admit(7)), 1_000);
    let mut again = admit(7);
    again.counters = Some(wire::LinkCounters {
        rx_bytes: 999,
        ..Default::default()
    });
    assert!(admitted(&said_at(
        &mut worker,
        wire::to_net::Message::Admit(again),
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
    said_at(&mut worker, wire::to_net::Message::Admit(admit(7)), 1_000);
    let served = Arc::clone(worker.admission(&AdmissionKey::of(&key(7))).unwrap());
    // A new connection's replay, or a restarted control process, states it as it is served.
    assert!(admitted(&said_at(
        &mut worker,
        wire::to_net::Message::Admit(admit(7)),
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
    // The servers its guest reaches change in place.
    let mut changed = admit(7);
    let forwards = std::mem::take(&mut changed.forwards);
    let to = "169.254.0.21:2049".parse().unwrap();
    assert!(served.forward_of(to).is_some());
    let restated = |worker: &mut Worker<FakeBinder>, admit: &wire::Admit| {
        let admit = wire::to_net::Message::Admit(admit.clone());
        assert!(admitted(&said_at(worker, admit, 3_000)));
    };
    restated(&mut worker, &changed);
    assert!(served.forward_of(to).is_none());
    changed.forwards = forwards;
    restated(&mut worker, &changed);
    assert!(served.forward_of(to).is_some());
    assert!(!served.cut.is_cancelled());
    assert_eq!(worker.binder.binds.load(Ordering::SeqCst), 1);
    // One that listens elsewhere is another admission of the key: bound anew.
    restated(&mut worker, &at(15_002, changed));
    assert!(served.cut.is_cancelled());
    assert_eq!(worker.binder.binds.load(Ordering::SeqCst), 2);
    assert_eq!(worker.served(), 1);
}

#[test]
fn a_state_retires_unlisted_admissions_and_answers_the_retiring() {
    let mut worker = worker(50);
    said_at(&mut worker, wire::to_net::Message::Admit(admit(1)), 0);
    said_at(
        &mut worker,
        wire::to_net::Message::Admit(at(15_002, admit(2))),
        0,
    );
    assert_eq!(worker.served(), 2);
    let answers = said(
        &mut worker,
        wire::to_net::Message::State(wire::State {
            routes: vec![],
            admissions: vec![key(2)],
            retiring: vec![key(9)],
        }),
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
        &said(&mut worker, wire::to_net::Message::Admit(unprepared))[..],
        [wire::from_net::Message::AdmitRefused(_)]
    ));
    assert!(admitted(&said(
        &mut worker,
        wire::to_net::Message::Admit(admit(1))
    )));
    let mut other_execution = at(15_002, admit(2));
    if let Some(identity) = other_execution.identity.as_mut() {
        identity.sandbox_id = "another".into();
    }
    assert!(matches!(
        &said(&mut worker, wire::to_net::Message::Admit(other_execution))[..],
        [wire::from_net::Message::AdmitRefused(refused)] if refused.reason.contains("executions")
    ));
}

/// Without a file for its records neither an admission whose policy audits is taken nor a live
/// update to such a policy.
#[test]
fn a_policy_that_audits_needs_the_worker_s_file() {
    let document = br#"{"allow": {"mode": "unrestricted"}, "deny": [], "audit": "metadata"}"#;
    let document = CanonicalPolicy::from_json(document).unwrap();
    let digest = document.digest().to_string();
    for file in [None, Some(std::path::PathBuf::from("/var/log/audit"))] {
        let mut worker = worker(50);
        worker.settings.audit_file = file.clone();
        for prepared in [
            wire::to_net::Message::PolicyContent(wire::PolicyContent {
                digest: digest.clone(),
                canonical: document.canonical_bytes().into_bytes(),
            }),
            wire::to_net::Message::PolicyBinding(wire::PolicyBinding {
                digest: "audited".into(),
                restrictions: vec![digest.clone()],
                inspection: true,
                ..wire::PolicyBinding::default()
            }),
        ] {
            said(&mut worker, prepared);
        }
        let served = |mark, policy: &str| {
            let mut admit = admit(mark);
            admit.identity.as_mut().unwrap().policy_digest = policy.into();
            admit
        };
        let quiet = served(1, "");
        let next = wire::AdmissionIdentity {
            mark: 2,
            admission: quiet.identity.as_ref().unwrap().admission + 1,
            policy_digest: "audited".into(),
            ..quiet.identity.clone().unwrap()
        };
        let update = wire::to_net::Message::PolicyTransfer(wire::PolicyTransfer {
            operation: vec![1],
            previous: quiet.identity.clone(),
            next: Some(next),
            phase: wire::PolicyTransferPhase::Prepare as i32,
            budget_ms: 100,
        });
        said(&mut worker, wire::to_net::Message::Admit(quiet));
        let answers = said(&mut worker, update);
        let [wire::from_net::Message::PolicyTransferAck(ack)] = &answers[..] else {
            panic!("{answers:?}");
        };
        let admit = at(15_002, served(3, "audited"));
        let answers = said(&mut worker, wire::to_net::Message::Admit(admit));
        if file.is_some() {
            assert_eq!(ack.error, None);
            assert!(admitted(&answers), "{answers:?}");
        } else {
            let refused = |reason: &str| reason.contains("no audit file");
            assert!(ack.error.as_deref().is_some_and(refused), "{ack:?}");
            assert!(
                matches!(&answers[..], [wire::from_net::Message::AdmitRefused(answer)] if refused(&answer.reason)),
                "{answers:?}"
            );
        }
    }
}

#[test]
fn prepared_content_and_a_binding_judge_the_admission_and_a_transfer_replaces_it() {
    let mut worker = worker(50);
    let document =
        CanonicalPolicy::from_json(br#"{"allow": {"mode": "none"}, "deny": []}"#).unwrap();
    let digest = document.digest().to_string();
    said_at(
        &mut worker,
        wire::to_net::Message::PolicyContent(wire::PolicyContent {
            digest: digest.clone(),
            canonical: document.canonical_bytes().into_bytes(),
        }),
        0,
    );
    said_at(
        &mut worker,
        wire::to_net::Message::PolicyBinding(wire::PolicyBinding {
            digest: "binding-none".into(),
            restrictions: vec![digest],
            has_grants: false,
            grants: vec![],
            inspection: true,
            dns: vec![],
        }),
        0,
    );
    let mut bound = admit(5);
    if let Some(identity) = bound.identity.as_mut() {
        identity.policy_digest = "binding-none".into();
    }
    assert!(admitted(&said(
        &mut worker,
        wire::to_net::Message::Admit(bound)
    )));
    let binding = worker
        .admission(&AdmissionKey::of(&key(5)))
        .unwrap()
        .binding();
    assert!(
        binding
            .judge
            .by_address(FlowTransport::Tcp(443), "192.0.2.1".parse().unwrap())
            .is_err()
    );

    // The admission its listeners were bound for.
    let listened = std::sync::Arc::clone(worker.admission(&AdmissionKey::of(&key(5))).unwrap());
    let identity = |mark: u32, digest: &str| wire::AdmissionIdentity {
        network_epoch: "e1".into(),
        sandbox_id: "sbx".into(),
        generation: 3,
        admission: mark.into(),
        mark,
        policy_digest: digest.into(),
    };
    for phase in [
        wire::PolicyTransferPhase::Prepare,
        wire::PolicyTransferPhase::Publish,
    ] {
        let answers = said(
            &mut worker,
            wire::to_net::Message::PolicyTransfer(wire::PolicyTransfer {
                operation: vec![1],
                previous: Some(identity(5, "binding-none")),
                next: Some(identity(6, "")),
                phase: phase as i32,
                budget_ms: 100,
            }),
        );
        assert!(
            matches!(&answers[..], [wire::from_net::Message::PolicyTransferAck(ack)] if ack.error.is_none()),
            "{answers:?}"
        );
    }
    let replaced = worker.admission(&AdmissionKey::of(&key(6))).unwrap();
    assert!(
        replaced
            .binding()
            .judge
            .by_address(FlowTransport::Tcp(443), "192.0.2.1".parse().unwrap())
            .is_ok()
    );
    // The served admission is the replacement's: new connections carry its mark, and the
    // previous key still names it.
    assert_eq!(replaced.mark(), 6);
    // It is the one its listeners were bound for.
    assert!(Arc::ptr_eq(&listened, replaced));
    assert_eq!(worker.served(), 1);
    assert_eq!(
        worker.admission(&AdmissionKey::of(&key(5))).unwrap().mark(),
        6
    );
    let cut = replaced.cut.clone();
    // A State that permits the replacement keeps it.
    said_at(
        &mut worker,
        wire::to_net::Message::State(wire::State {
            routes: vec![],
            admissions: vec![key(6)],
            retiring: vec![],
        }),
        0,
    );
    assert_eq!(worker.served(), 1);
    assert!(!cut.is_cancelled());
    // Retiring the replacement's key ends what it serves.
    said_at(
        &mut worker,
        wire::to_net::Message::Retire(wire::Retire { key: Some(key(6)) }),
        0,
    );
    assert_eq!(worker.served(), 0);
    assert!(cut.is_cancelled());
}

#[test]
fn an_inventory_names_the_worker_and_its_admissions() {
    let mut worker = worker(50);
    said_at(&mut worker, wire::to_net::Message::Admit(admit(1)), 0);
    let answers = said(
        &mut worker,
        wire::to_net::Message::Inspect(wire::Inspect {}),
    );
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
        Arc::new(DenySet::of_lists("", "", &[]).unwrap()),
        FakeBinder {
            binds: AtomicUsize::new(0),
            refuse: true,
            listens: false,
        },
    );
    assert!(matches!(
        &said(&mut worker, wire::to_net::Message::Admit(admit(1)))[..],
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
    let refused = said(&mut worker, add(vec![entry.clone()]));
    assert!(
        matches!(&refused[..], [wire::from_net::Message::ExportAdded(added)] if added.refused.is_some())
    );
    said_at(&mut worker, wire::to_net::Message::Admit(admit(1)), 0);
    let no_image = said(&mut worker, add(vec![entry.clone()]));
    assert!(
        matches!(&no_image[..], [wire::from_net::Message::ExportAdded(added)] if added.refused.is_some())
    );
    // One that came without its descriptor is as good as none.
    said_at(
        &mut worker,
        wire::to_net::Message::ExportImage(wire::ExportImage {
            digest: vec![9; 32],
            length: 4_096,
        }),
        0,
    );
    let unreadable = said(&mut worker, add(vec![entry.clone()]));
    assert!(
        matches!(&unreadable[..], [wire::from_net::Message::ExportAdded(added)] if added.refused.is_some())
    );
    worker
        .exports
        .write()
        .add_image_bytes([9; 32], Box::new(crate::support::sample_toolkit()));
    let added = said(&mut worker, add(vec![entry]));
    assert!(
        matches!(&added[..], [wire::from_net::Message::ExportAdded(added)] if added.refused.is_none())
    );
    assert_eq!(
        worker
            .exports
            .read()
            .table(&AdmissionKey::of(&key(1)))
            .entries()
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
    said_at(
        &mut worker,
        wire::to_net::Message::ExportImage(wire::ExportImage {
            digest: vec![9; 32],
            length: 4_096,
        }),
        0,
    );
    let served = AdmissionKey::of(&key(1));
    assert!(admitted(&said(&mut worker, stated(vec![export(0, "a")]))));
    let admission = Arc::clone(worker.admission(&served).unwrap());
    let both = vec![export(0, "a"), export(1, "b")];
    assert!(admitted(&said(&mut worker, stated(both))));
    assert_eq!(worker.exports.read().table(&served).entries().len(), 2);
    let refused = said(&mut worker, stated(vec![export(0, "a")]));
    assert!(
        matches!(&refused[..], [wire::from_net::Message::AdmitRefused(refused)] if refused.reason.contains("lacks the export entry")),
        "{refused:?}"
    );
    assert_eq!(worker.exports.read().table(&served).entries().len(), 2);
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
    assert!(admitted(&said(
        &mut worker,
        wire::to_net::Message::Admit(exported)
    )));
    let admission = Arc::clone(worker.admission(&AdmissionKey::of(&key(5))).unwrap());
    assert!(admission.servers().exports.is_some());
    // A forward's flow and an unproven one.
    let forward = flow_of(&admission, Some(Proof::Node));
    let unproven = flow_of(&admission, None);

    let identity = |mark: u32| wire::AdmissionIdentity {
        network_epoch: "e1".into(),
        sandbox_id: "sbx".into(),
        generation: 3,
        admission: mark.into(),
        mark,
        policy_digest: String::new(),
    };
    let transfer = |worker: &mut Worker<FakeBinder>, phase: wire::PolicyTransferPhase| {
        let answers = said(
            worker,
            wire::to_net::Message::PolicyTransfer(wire::PolicyTransfer {
                operation: vec![2],
                previous: Some(identity(5)),
                next: Some(identity(6)),
                phase: phase as i32,
                budget_ms: 100,
            }),
        );
        assert!(
            matches!(&answers[..], [wire::from_net::Message::PolicyTransferAck(ack)] if ack.error.is_none()),
            "{answers:?}"
        );
    };
    transfer(&mut worker, wire::PolicyTransferPhase::Prepare);
    assert_eq!(
        *tagged.lock(),
        vec![6, 6, 6],
        "both of the forward's sockets, and the other flow's one"
    );

    // Abandoned before its publication: the marks go back.
    transfer(&mut worker, wire::PolicyTransferPhase::Close);
    assert_eq!(*tagged.lock(), vec![6, 6, 6, 5, 5, 5]);
    assert!(!unproven.cut().is_cancelled());
    assert!(!forward.cut().is_cancelled());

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
    assert_eq!(exports.table(&AdmissionKey::of(&key(6))).entries().len(), 1);
    assert_eq!(exports.table(&AdmissionKey::of(&key(5))).entries().len(), 1);
    drop(exports);
    let replaced = worker.admission(&AdmissionKey::of(&key(6))).unwrap();
    assert!(replaced.servers().exports.is_some());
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

const OPERATION: [u8; 16] = [2; 16];

/// A flow of `admission` on a socket of its mark; one that proved something has an upstream
/// connection too.
fn flow_of(admission: &Admission, proof: Option<Proof>) -> LiveFlowGuard {
    let guest = Marked::new(socket(), admission.mark());
    let flow = admission
        .sockets
        .register(Some(guest), admission.cut.child_token());
    if let Some(proof) = proof {
        flow.prove(proof);
        let dial = flow.dial();
        dial.hold(Some(socket()), dial.mark()).connected();
    }
    flow
}

/// The admission of [`admit`] under another mark, of the next number and the policy `digest`.
fn replacement(mark: u32, digest: &str) -> wire::AdmissionIdentity {
    wire::AdmissionIdentity {
        admission: 5,
        mark,
        policy_digest: digest.into(),
        ..admit(mark).identity.unwrap()
    }
}

fn admit_of(identity: wire::AdmissionIdentity) -> wire::to_net::Message {
    wire::to_net::Message::Admit(wire::Admit {
        identity: Some(identity),
        ..admit(0)
    })
}

/// What the worker answers to `phase` of the transfer of the admission 5 to `next`.
fn step(
    worker: &mut Worker<FakeBinder>,
    phase: wire::PolicyTransferPhase,
    next: &wire::AdmissionIdentity,
    operation: &[u8],
) -> Option<String> {
    let transfer = wire::PolicyTransfer {
        operation: operation.to_vec(),
        previous: admit(5).identity,
        next: Some(next.clone()),
        phase: phase as i32,
        budget_ms: 100,
    };
    match &said(worker, wire::to_net::Message::PolicyTransfer(transfer))[..] {
        [wire::from_net::Message::PolicyTransferAck(ack)] => ack.error.clone(),
        other => panic!("{other:?}"),
    }
}

fn state(
    admissions: Vec<wire::AdmissionKey>,
    retiring: Vec<wire::AdmissionKey>,
) -> wire::to_net::Message {
    wire::to_net::Message::State(wire::State {
        routes: vec![],
        admissions,
        retiring,
    })
}

/// A worker serving the admission 5, whose listener and one flow are live, what their sockets
/// were tagged with, the flow, and the marks no socket takes.
struct Live {
    worker: Worker<FakeBinder>,
    tagged: Arc<parking_lot::Mutex<Vec<u32>>>,
    refused: Arc<parking_lot::Mutex<Vec<u32>>>,
    flow: LiveFlowGuard,
}

fn live() -> Live {
    let tagged = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let refused = Arc::new(parking_lot::Mutex::new(Vec::new()));
    let (recorder, refuses) = (Arc::clone(&tagged), Arc::clone(&refused));
    let mut worker = worker(50).with_tagger(move |_socket, mark| {
        if refuses.lock().contains(&mark) {
            return Err(std::io::Error::other("no mark"));
        }
        recorder.lock().push(mark);
        Ok(())
    });
    worker.binder.listens = true;
    assert!(admitted(&said(
        &mut worker,
        wire::to_net::Message::Admit(admit(5))
    )));
    let admission = worker.admission(&AdmissionKey::of(&key(5))).unwrap();
    let flow = flow_of(admission, None);
    Live {
        worker,
        tagged,
        refused,
        flow,
    }
}

fn marks_of(inventory: &[wire::from_net::Message]) -> Vec<u32> {
    let [wire::from_net::Message::Inventory(inventory)] = inventory else {
        panic!("{inventory:?}");
    };
    let mut marks: Vec<u32> = inventory
        .admissions
        .iter()
        .map(|owned| {
            assert_eq!((owned.sandbox_id.as_str(), owned.generation), ("sbx", 3));
            owned.key.as_ref().unwrap().mark
        })
        .collect();
    marks.sort_unstable();
    marks
}

#[test]
fn a_prepared_replacement_is_published_by_its_own_admit() {
    let Live {
        mut worker,
        tagged,
        flow,
        ..
    } = live();
    let next = replacement(6, "");
    assert_eq!(
        step(
            &mut worker,
            wire::PolicyTransferPhase::Prepare,
            &next,
            &OPERATION
        ),
        None
    );
    assert_eq!(*tagged.lock(), vec![6, 6], "the listener and the flow");
    // The control process starts again: it hears of both, and the kernel passes the replacement.
    let inventory = said(
        &mut worker,
        wire::to_net::Message::Inspect(wire::Inspect {}),
    );
    assert_eq!(marks_of(&inventory), vec![5, 6]);
    assert!(said(&mut worker, state(vec![key(6)], vec![])).is_empty());
    assert_eq!(
        worker.served(),
        1,
        "what waits for its replacement's admit is served on"
    );
    assert!(admitted(&said(&mut worker, admit_of(next.clone()))));
    assert!(!flow.cut().is_cancelled());
    assert_eq!(
        worker.binder.binds.load(Ordering::SeqCst),
        1,
        "nothing is bound"
    );
    let served = worker.admission(&AdmissionKey::of(&key(6))).unwrap();
    assert_eq!(served.binding().identity, next);
    assert_eq!(*tagged.lock(), vec![6, 6]);
    // The publication sent late, or a close, changes nothing; the previous key goes alone.
    for phase in [
        wire::PolicyTransferPhase::Publish,
        wire::PolicyTransferPhase::Close,
    ] {
        assert_eq!(step(&mut worker, phase, &next, &OPERATION), None);
    }
    let gone = said(&mut worker, state(vec![key(6)], vec![key(5)]));
    assert!(matches!(&gone[..], [wire::from_net::Message::Retired(_)]));
    assert_eq!(worker.served(), 1);
    assert!(!flow.cut().is_cancelled());
    let inventory = said(
        &mut worker,
        wire::to_net::Message::Inspect(wire::Inspect {}),
    );
    assert_eq!(marks_of(&inventory), vec![6]);
}

#[test]
fn another_admission_than_the_prepared_one_is_bound_anew() {
    let Live {
        mut worker, flow, ..
    } = live();
    let next = replacement(6, "");
    step(
        &mut worker,
        wire::PolicyTransferPhase::Prepare,
        &next,
        &OPERATION,
    );
    said(&mut worker, state(vec![key(6)], vec![]));
    let other = wire::AdmissionIdentity {
        admission: 9,
        ..next
    };
    assert!(admitted(&said(&mut worker, admit_of(other))));
    assert!(flow.cut().is_cancelled());
    assert_eq!(worker.binder.binds.load(Ordering::SeqCst), 2);
    assert_eq!(
        worker.served(),
        1,
        "its predecessor at the listeners is retired"
    );
}

#[test]
fn what_a_given_up_transfer_retagged_has_its_marks_back() {
    let next = replacement(6, "");
    type Said = fn(&mut Worker<FakeBinder>, &wire::AdmissionIdentity);
    let ways: [Said; 3] = [
        // A new connection's state permits the admission that stood alone.
        |worker, _| assert!(said(worker, state(vec![key(5)], vec![key(6)])).len() == 1),
        // Or both, and states the one that stood.
        |worker, _| {
            said(worker, state(vec![key(5), key(6)], vec![]));
            assert!(admitted(&said(
                worker,
                wire::to_net::Message::Admit(admit(5))
            )));
        },
        |worker, next| {
            let close = wire::PolicyTransferPhase::Close;
            let error = step(worker, close, next, &[9; 16]);
            assert!(error.unwrap().contains("another live update"));
            assert_eq!(step(worker, close, next, &OPERATION), None);
            assert_eq!(step(worker, close, next, &OPERATION), None, "sent twice");
        },
    ];
    for way in ways {
        let Live {
            mut worker,
            tagged,
            flow,
            ..
        } = live();
        step(
            &mut worker,
            wire::PolicyTransferPhase::Prepare,
            &next,
            &OPERATION,
        );
        way(&mut worker, &next);
        assert_eq!(*tagged.lock(), vec![6, 6, 5, 5]);
        assert!(!flow.cut().is_cancelled());
        assert_eq!(worker.binder.binds.load(Ordering::SeqCst), 1);
        let inventory = said(
            &mut worker,
            wire::to_net::Message::Inspect(wire::Inspect {}),
        );
        assert_eq!(marks_of(&inventory), vec![5]);
        // The kernel had committed after all: the publication prepares what it needs.
        assert_eq!(
            step(
                &mut worker,
                wire::PolicyTransferPhase::Publish,
                &next,
                &OPERATION
            ),
            None
        );
        assert_eq!(*tagged.lock(), vec![6, 6, 5, 5, 6, 6]);
        assert!(!flow.cut().is_cancelled());
    }
}

#[test]
fn a_listener_that_does_not_take_its_mark_back_is_bound_anew() {
    let Live {
        mut worker,
        refused,
        flow,
        ..
    } = live();
    let next = replacement(6, "");
    step(
        &mut worker,
        wire::PolicyTransferPhase::Prepare,
        &next,
        &OPERATION,
    );
    refused.lock().push(5);
    let error = step(
        &mut worker,
        wire::PolicyTransferPhase::Close,
        &next,
        &OPERATION,
    );
    assert!(error.unwrap().contains("listener"));
    assert!(
        flow.cut().is_cancelled(),
        "its socket has no mark that passes"
    );
    assert!(admitted(&said(
        &mut worker,
        wire::to_net::Message::Admit(admit(5))
    )));
    assert_eq!(worker.binder.binds.load(Ordering::SeqCst), 2);
    // And one that does not take the replacement's fails the preparation, every flow untouched.
    let Live {
        mut worker,
        refused,
        flow,
        ..
    } = live();
    refused.lock().push(6);
    let error = step(
        &mut worker,
        wire::PolicyTransferPhase::Prepare,
        &next,
        &OPERATION,
    );
    assert!(error.unwrap().contains("listener"));
    assert!(!flow.cut().is_cancelled());
}

/// What a guest opens while an update is under way waits for its end, and is judged then.
#[test]
fn a_flow_that_came_after_the_preparation_goes_on_under_the_replacement() {
    let Live {
        mut worker, tagged, ..
    } = live();
    let next = replacement(6, "");
    let prepare = wire::PolicyTransferPhase::Prepare;
    assert_eq!(step(&mut worker, prepare, &next, &OPERATION), None);
    let before = tagged.lock().len();
    let late = flow_of(worker.admission(&AdmissionKey::of(&key(5))).unwrap(), None);
    assert_eq!(tagged.lock()[before..], [6]);
    let publish = wire::PolicyTransferPhase::Publish;
    for _ in 0..2 {
        assert_eq!(step(&mut worker, publish, &next, &OPERATION), None);
        assert!(!late.cut().is_cancelled());
        assert_eq!(late.dial().mark(), 6);
    }
}

#[test]
fn a_live_update_takes_a_later_admission_of_the_same_execution_alone() {
    let Live { mut worker, .. } = live();
    let next = replacement(6, "");
    let prepare = wire::PolicyTransferPhase::Prepare;
    for other in [
        wire::AdmissionIdentity {
            admission: 4,
            ..next.clone()
        },
        wire::AdmissionIdentity {
            generation: 9,
            ..next.clone()
        },
        wire::AdmissionIdentity {
            sandbox_id: "other".into(),
            ..next.clone()
        },
    ] {
        let error = step(&mut worker, prepare, &other, &OPERATION).unwrap();
        assert!(error.contains("later admission"), "{error}");
    }
    // The control process gave the first up and could not say so: the next one stands.
    assert_eq!(step(&mut worker, prepare, &next, &OPERATION), None);
    let later = wire::AdmissionIdentity {
        admission: 6,
        ..replacement(7, "")
    };
    assert_eq!(step(&mut worker, prepare, &later, &[7; 16]), None);
    let publish = wire::PolicyTransferPhase::Publish;
    assert_eq!(step(&mut worker, publish, &later, &[7; 16]), None);
    let served = worker.admission(&AdmissionKey::of(&key(5))).unwrap();
    assert_eq!(served.mark(), 7);
}

/// What a sandbox's updates leave behind.
#[test]
fn a_thousand_updates_leave_one_policy() {
    let mut worker = worker(50);
    said(&mut worker, wire::to_net::Message::Admit(admit(5)));
    let admission = Arc::clone(worker.admission(&AdmissionKey::of(&key(5))).unwrap());
    let first = Arc::downgrade(&admission.binding());
    let mut previous = admit(5).identity.unwrap();
    for number in 6..1_006 {
        let next = wire::AdmissionIdentity {
            admission: u64::from(number),
            ..replacement(number, "")
        };
        for phase in [
            wire::PolicyTransferPhase::Prepare,
            wire::PolicyTransferPhase::Publish,
        ] {
            let transfer = wire::PolicyTransfer {
                operation: OPERATION.to_vec(),
                previous: Some(previous.clone()),
                next: Some(next.clone()),
                phase: phase as i32,
                budget_ms: 100,
            };
            let answers = said(&mut worker, wire::to_net::Message::PolicyTransfer(transfer));
            assert!(
                matches!(&answers[..], [wire::from_net::Message::PolicyTransferAck(ack)] if ack.error.is_none()),
                "{answers:?}"
            );
        }
        previous = next;
    }
    assert!(first.upgrade().is_none());
    assert_eq!(admission.mark(), 1_005);
    assert_eq!(worker.served(), 1);
}

#[tokio::test(start_paused = true)]
async fn an_admission_is_gone_once_what_ran_for_it_ended() {
    let mut worker = worker(50);
    said(&mut worker, wire::to_net::Message::Admit(admit(5)));
    replaced(&mut worker);
    let admission = Arc::clone(worker.admission(&AdmissionKey::of(&key(6))).unwrap());
    let (end, ended) = tokio::sync::oneshot::channel::<()>();
    admission.tasks.spawn(ended);
    let retire = || wire::to_net::Message::Retire(wire::Retire { key: Some(key(6)) });
    let gone = |replies: Vec<Reply>| {
        let mut replies = replies.into_iter();
        match (replies.next(), replies.next()) {
            (Some(Reply::Gone(ending)), None) => ending,
            other => panic!("{other:?}"),
        }
    };
    let first = tokio::spawn(gone(worker.apply(retire(), None, 0)).over());
    assert_eq!(worker.served(), 0);
    // A new connection asks again. Another slot's admission is served beside what ends; the one
    // that comes to the slot waits for its addresses, and not for ever.
    let again = tokio::spawn(gone(worker.apply(state(vec![], vec![key(6)]), None, 0)).over());
    let other = answered(&mut worker, at(15_002, admit(8))).await;
    assert!(admitted(&[other]));
    let began = tokio::time::Instant::now();
    match answered(&mut worker, admit(7)).await {
        wire::from_net::Message::AdmitRefused(refused) => {
            assert!(refused.reason.contains("earlier admission"), "{refused:?}");
        }
        other => panic!("{other:?}"),
    }
    assert_eq!(began.elapsed(), PREDECESSOR_WITHIN);
    assert!(!first.is_finished() && !again.is_finished());
    let binds = worker.binder.binds.load(Ordering::SeqCst);
    tokio::spawn(async move {
        tokio::time::sleep(PREDECESSOR_WITHIN / 2).await;
        end.send(()).unwrap();
    });
    assert!(admitted(&[answered(&mut worker, admit(7)).await]));
    assert_eq!(worker.binder.binds.load(Ordering::SeqCst), binds + 1);
    assert_eq!(
        (first.await.unwrap(), again.await.unwrap()),
        (key(6), key(6))
    );
    let now = said(&mut worker, state(vec![key(7)], vec![key(6)]));
    assert!(matches!(&now[..], [wire::from_net::Message::Retired(_)]));
}

#[test]
fn a_roster_tells_what_is_served_as_it_changes() {
    let mut worker = worker(4);
    let roster = worker.roster();
    let told = |generation| RosterEntry {
        sandbox: "sbx".into(),
        epoch: "e1".into(),
        generation,
    };
    let serving = roster.serving();
    assert_eq!(serving.worker.id, "01".repeat(16));
    assert_eq!(
        (
            serving.worker.max_executions,
            serving.pid,
            serving.admissions.len()
        ),
        (4, 42, 0)
    );
    said(&mut worker, wire::to_net::Message::Admit(admit(5)));
    assert_eq!(roster.serving().admissions, [told(3)]);
    // A live update is the same execution under another mark.
    replaced(&mut worker);
    assert_eq!(roster.serving().admissions, [told(3)]);
    worker.retire(&AdmissionKey::of(&key(6)));
    assert_eq!(roster.serving().admissions, []);
}

/// Replaces the admission 5 of `worker` by 6.
fn replaced(worker: &mut Worker<FakeBinder>) {
    let next = replacement(6, "");
    for phase in [
        wire::PolicyTransferPhase::Prepare,
        wire::PolicyTransferPhase::Publish,
    ] {
        assert_eq!(step(worker, phase, &next, &OPERATION), None);
    }
}

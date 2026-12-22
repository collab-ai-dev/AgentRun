#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::fs;
use std::sync::atomic::Ordering;

use agentrun_artifact_format::ObjectName;
use agentrun_identity::ObjectDigest;
use agentrun_node_store::NodeState;

use super::{CondemnationMode, object_name_of, untrusted};
use crate::metrics::METRICS;
use crate::testing::{FakeNode, sandbox};

fn name(bytes: &[u8]) -> String {
    ObjectName::Content(ObjectDigest::of_bytes(bytes)).to_string()
}

#[test]
fn a_condemnation_claims_what_the_node_holds_and_is_answered_again_as_recorded() {
    let node = FakeNode::new();
    let engine = node.engine();
    let data = engine.settings().data_dir.clone();
    let held = name(b"held");
    let decoded = name(b"decoded");
    let root = format!("sha256:{}", "ab".repeat(32));
    fs::create_dir_all(data.join("published/objects")).unwrap();
    fs::write(data.join("published/objects").join(&held), b"held").unwrap();
    let image = crate::entry::remote::decoded_image(&data, &decoded);
    fs::create_dir_all(image.parent().unwrap()).unwrap();
    fs::write(&image, b"decoded").unwrap();
    fs::create_dir_all(data.join("published/roots")).unwrap();
    fs::write(data.join("published/roots").join(&root), b"root").unwrap();
    let gone = name(b"gone");
    let candidates = vec![
        format!("blobs/{held}"),
        format!("blobs/{decoded}"),
        format!("roots/{root}"),
        format!("blobs/{gone}"),
        "roots/sha256:other".to_owned(),
        "blobs/../escape".to_owned(),
    ];
    let claimed = engine
        .hold_condemnation("drill", 7, CondemnationMode::Enforce, candidates.clone())
        .unwrap();
    assert_eq!(
        claimed,
        vec![
            format!("blobs/{held}"),
            format!("blobs/{decoded}"),
            format!("roots/{root}"),
        ]
    );
    // A second delivery answers what the first recorded, whatever changed since.
    fs::remove_file(data.join("published/objects").join(&held)).unwrap();
    let again = engine
        .hold_condemnation("drill", 7, CondemnationMode::Enforce, candidates)
        .unwrap();
    assert_eq!(again, claimed);
    let held_now = engine.condemnations().unwrap();
    assert_eq!(held_now.len(), 1);
    assert_eq!(held_now[0].origin, "drill");
    assert_eq!(held_now[0].mode, CondemnationMode::Enforce);
    assert_eq!((held_now[0].candidates, held_now[0].claimed), (6, 3));

    // The unclaimed candidates are untrusted; the claimed ones are not.
    let untrusted_now = untrusted(&engine.core, [gone.as_str(), held.as_str()]).unwrap();
    assert_eq!(untrusted_now, vec![gone.clone()]);

    // A purged condemnation is forgotten, and nothing is untrusted again.
    assert!(engine.forget_condemnation("drill", 7).unwrap());
    assert!(!engine.forget_condemnation("drill", 7).unwrap());
    assert!(untrusted(&engine.core, [gone.as_str()]).unwrap().is_empty());
}

#[test]
fn an_observed_condemnation_refuses_no_read() {
    let node = FakeNode::new();
    let engine = node.engine();
    let gone = name(b"gone");
    engine
        .hold_condemnation(
            "drill",
            1,
            CondemnationMode::Observe,
            vec![format!("blobs/{gone}")],
        )
        .unwrap();
    // The read is counted as a touch, and as no refusal. Other tests touch and refuse too: the
    // touches are read as a floor.
    let touches = METRICS.condemned_object_touches_total.value();
    assert!(untrusted(&engine.core, [gone.as_str()]).unwrap().is_empty());
    assert!(METRICS.condemned_object_touches_total.value() > touches);
}

#[test]
fn the_condemnations_held_are_counted_once_each_and_across_a_restart() {
    let mut node = FakeNode::new();
    let held = |node: &FakeNode| node.engine().core.condemnations.load(Ordering::Acquire);
    let hold = |node: &FakeNode, id: u64, mode: CondemnationMode| {
        node.engine()
            .hold_condemnation("drill", id, mode, vec![format!("blobs/{}", name(b"gone"))])
            .unwrap();
    };
    assert_eq!(held(&node), 0);
    hold(&node, 1, CondemnationMode::DryRun);
    hold(&node, 2, CondemnationMode::Enforce);
    hold(&node, 2, CondemnationMode::Enforce);
    assert_eq!(held(&node), 2);
    // A dry run touches nothing, an enforced one refuses: both reads name one object.
    let (touches, refused) = (
        METRICS.condemned_object_touches_total.value(),
        METRICS.condemned_reads_refused_total.value(),
    );
    let gone = name(b"gone");
    assert_eq!(
        untrusted(&node.engine().core, [gone.as_str(), "sha256:other"]).unwrap(),
        vec![gone.clone()]
    );
    assert!(METRICS.condemned_object_touches_total.value() > touches);
    assert!(METRICS.condemned_reads_refused_total.value() > refused);
    // The node database keeps them: a restarted node still refuses.
    node.restart();
    assert_eq!(held(&node), 2);
    assert_eq!(
        untrusted(&node.engine().core, [gone.as_str()]).unwrap(),
        vec![gone.clone()]
    );
    assert!(node.engine().forget_condemnation("drill", 2).unwrap());
    assert!(!node.engine().forget_condemnation("drill", 2).unwrap());
    assert_eq!(held(&node), 0);
    assert!(
        untrusted(&node.engine().core, [gone.as_str()])
            .unwrap()
            .is_empty()
    );
}

/// The collector tells the nodes the latest purged condemnation alone: one it gave up in the same
/// round, and one purged while the node was away, go with it. A later one, and another origin's,
/// stay.
#[test]
fn a_purged_condemnation_lets_every_earlier_one_of_its_origin_go() {
    let node = FakeNode::new();
    let engine = node.engine();
    let held = || {
        engine
            .condemnations()
            .unwrap()
            .into_iter()
            .map(|c| (c.origin, c.id))
            .collect::<Vec<_>>()
    };
    for (origin, id) in [
        ("drill", 1),
        ("drill", 2),
        ("drill", 3),
        ("drill", 4),
        ("other", 1),
    ] {
        engine
            .hold_condemnation(
                origin,
                id,
                CondemnationMode::Observe,
                vec![format!("blobs/{}", name(b"gone"))],
            )
            .unwrap();
    }
    assert!(engine.forget_condemnation("drill", 3).unwrap());
    assert_eq!(
        held(),
        vec![("drill".to_owned(), 4), ("other".to_owned(), 1)]
    );
    assert_eq!(engine.core.condemnations.load(Ordering::Acquire), 2);
}

#[test]
fn a_fetch_of_a_condemned_copy_is_refused_retryably_and_the_next_start_restores() {
    let node = FakeNode::new();
    let remote = node.publish_remote();
    let engine = node.engine();
    // Name each file by a copy key, as a root binds it.
    let mut keyed = remote.clone();
    for file in &mut keyed.files {
        let path = node
            .remote
            .objects
            .lock()
            .get(&file.digest)
            .cloned()
            .unwrap();
        let object = name(&fs::read(&path).unwrap());
        let key = format!("objects/{object}.0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3");
        node.remote.objects.lock().insert(key.clone(), path);
        file.digest = key;
    }
    let condemned = object_name_of(&keyed.files[0].digest).to_owned();
    engine
        .hold_condemnation(
            "drill",
            2,
            CondemnationMode::Enforce,
            vec![format!("blobs/{condemned}")],
        )
        .unwrap();
    let id = sandbox();
    let error = engine
        .create_from_remote(node.remote_request(id, &keyed), keyed.clone())
        .unwrap_err();
    assert!(agentrun_error::ErrorExt::is_retryable(&error), "{error}");
    // Once the collector purged it, the start reads the copy.
    engine.forget_condemnation("drill", 2).unwrap();
    let created = engine
        .create_from_remote(node.remote_request(id, &keyed), keyed)
        .unwrap();
    assert_eq!(created.sandbox.state(), NodeState::Running);
}

#[test]
fn a_fetch_key_names_its_object() {
    assert_eq!(
        object_name_of("objects/sha256:abc.0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3"),
        "sha256:abc"
    );
    assert_eq!(
        object_name_of("objects/uuid7:t0a1b2c3-01a22be7.0190f1e2-d3c4-7a5b-8c6d-7e8f90a1b2c3"),
        "uuid7:t0a1b2c3-01a22be7"
    );
    assert_eq!(object_name_of("sha256:abc"), "sha256:abc");
}

#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_identity::TenantId;
use serde_json::json;

use super::*;

fn class() -> NodeClass {
    NodeClass {
        cpu_templates: Some(vec!["t1".to_owned(), "t2".to_owned()]),
        restore_format: internal::RestoreFormat::new("fc".to_owned(), 3),
        agent_wires: vec!["2.4".to_owned()],
        origins: vec!["o".to_owned()],
        memory_plane: true,
        disk_plane: true,
    }
}

fn artifact_text(n: u8) -> String {
    ArtifactId::new_v7(true, TenantId::from_value(u64::from(n) + 1).unwrap()).to_string()
}

fn startup(artifact: &str, revision: u64) -> internal::RegisteredStartupRef {
    serde_json::from_value(json!({
        "artifact_id": artifact,
        "manifest_digest": format!("sha256:{}", "a".repeat(64)),
        "compatibility_fingerprint": format!("sha256:{}", "b".repeat(64)),
        "cpu_template": "t2",
        "restore_format": {"family": "fc", "revision": 2},
        "agent_wire": "2.1",
        "boot_fingerprint": format!("sha256:{}", "c".repeat(64)),
        "vcpus": 1,
        "mem_mib": 512,
        "disk_mib": 1024,
        "ready_revision": revision,
        "object_url": "origin://o/roots/r1",
        "memory_chain": {"document_digest": format!("sha256:{}", "d".repeat(64))},
        "rootfs_chain": {"document_digest": format!("sha256:{}", "e".repeat(64))},
    }))
    .unwrap()
}

fn template(
    level: &str,
    startups: Vec<internal::RegisteredStartupRef>,
) -> internal::RegisteredTemplateRef {
    serde_json::from_value(json!({
        "runtime": {},
        "artifact_id": artifact_text(9),
        "manifest_digest": format!("sha256:{}", "f".repeat(64)),
        "origin": "o",
        "backend": "simulated",
        "startups": startups,
        "level": level,
        "flat_disk": false,
        "flat_memory": true,
    }))
    .unwrap()
}

fn declined(startup: &internal::RegisteredStartupRef, class: &NodeClass) -> String {
    match classify(startup, class) {
        Verdict::Declined(reason) => reason,
        other => panic!("declined, not {other:?}"),
    }
}

#[test]
fn a_checkpoint_of_the_node_s_class_is_its_own() {
    assert_eq!(
        classify(&startup(&artifact_text(1), 1), &class()),
        Verdict::Own
    );
    // A newer revision of the same family reads an older checkpoint.
    let mut newer = class();
    newer.restore_format.revision = 9;
    assert_eq!(
        classify(&startup(&artifact_text(1), 1), &newer),
        Verdict::Own
    );
    // A node that names no agent wire restores every one.
    let mut any = class();
    any.agent_wires.clear();
    assert_eq!(classify(&startup(&artifact_text(1), 1), &any), Verdict::Own);
}

#[test]
fn a_checkpoint_of_another_class_is_ignored() {
    let mut other = startup(&artifact_text(1), 1);
    other.cpu_template = "t3".to_owned();
    assert_eq!(classify(&other, &class()), Verdict::Other);
    let mut family = startup(&artifact_text(1), 1);
    family.restore_format.family = "ch".to_owned();
    assert_eq!(classify(&family, &class()), Verdict::Other);
    let mut older = class();
    older.restore_format.revision = 1;
    assert_eq!(
        classify(&startup(&artifact_text(1), 1), &older),
        Verdict::Other
    );
}

#[test]
fn a_checkpoint_the_node_cannot_lay_out_is_declined_with_its_reason() {
    let one = startup(&artifact_text(1), 1);
    let mut no_class = class();
    no_class.cpu_templates = None;
    assert!(declined(&one, &no_class).contains("no class"));
    let mut wire = one.clone();
    wire.agent_wire = "3.0".to_owned();
    assert!(declined(&wire, &class()).contains("agent wire 3.0"));
    let mut url = one.clone();
    url.object_url = "https://example.invalid/roots/r1".to_owned();
    assert!(declined(&url, &class()).contains("durable origin"));
    let mut origin = one.clone();
    origin.object_url = "origin://p/roots/r1".to_owned();
    assert!(declined(&origin, &class()).contains("origin p"));
    let mut memory = class();
    memory.memory_plane = false;
    assert!(declined(&one, &memory).contains("remote memory plane"));
    let mut disk = class();
    disk.disk_plane = false;
    assert!(declined(&one, &disk).contains("remote disk plane"));
}

#[test]
fn a_push_keeps_where_each_checkpoint_stood_and_starts_over_at_a_new_revision() {
    let startups = PushedStartups::new();
    let (one, two) = (artifact_text(1), artifact_text(2));
    let now = Instant::now();
    let (held, start) = startups.apply(
        &[template("full", vec![startup(&one, 1), startup(&two, 1)])],
        &class(),
        now,
    );
    assert!(held.is_empty());
    assert!(
        start,
        "the first push with a wanted checkpoint starts the lay-out"
    );
    // The earliest due first, in push order among equals.
    let first = startups.next_due_at(now).unwrap();
    assert_eq!(first.startup.artifact_id, one);
    let artifact = ArtifactId::parse(&one).unwrap();
    let held = startups.laid(
        &first,
        StartupPhase::Held(HeldStartup::built_here(artifact, DistributionLevel::Full)),
    );
    assert_eq!(held.len(), 1);
    // It carries the flat forms its template asks.
    assert_eq!(
        held[0].flat,
        FlatAsk {
            disk: false,
            memory: true
        }
    );
    // The template's holdings read one held and one not.
    let by_template = startups.by_template();
    assert_eq!(
        by_template.into_values().collect::<Vec<_>>(),
        vec![TemplateStartups {
            level: DistributionLevel::Full,
            held: vec![artifact],
            unheld: 1,
        }]
    );

    // The same set at a lower level, asking a flat disk and no flat memory: held stays held, at
    // the new level and ask.
    let mut lower = template("head", vec![startup(&one, 1), startup(&two, 1)]);
    (lower.flat_disk, lower.flat_memory) = (true, false);
    let (held, start) = startups.apply(&[lower], &class(), now);
    assert!(!start, "the lay-out runs already");
    assert_eq!(held[0].level, DistributionLevel::Head);
    assert_eq!(
        held[0].flat,
        FlatAsk {
            disk: true,
            memory: false
        }
    );
    assert!(matches!(
        startups.phases()[1].1,
        StartupPhase::Wanted { .. }
    ));

    // A new ready revision starts over; one the push leaves is forgotten.
    let later = now + Duration::from_secs(1);
    let (held, _) = startups.apply(&[template("full", vec![startup(&one, 2)])], &class(), later);
    assert!(held.is_empty());
    assert_eq!(
        startups.phases(),
        vec![(one.clone(), StartupPhase::Wanted { due: later })]
    );
}

#[test]
fn a_lay_out_a_push_moved_on_meanwhile_is_dropped_and_a_failure_retries_later() {
    let startups = PushedStartups::new();
    let one = artifact_text(1);
    let now = Instant::now();
    startups.apply(&[template("full", vec![startup(&one, 1)])], &class(), now);
    let laying = startups.next_due_at(now).unwrap();
    assert_eq!(startups.phases()[0].1, StartupPhase::Laying);
    // A push of the same revision while it lays keeps it laying.
    startups.apply(&[template("full", vec![startup(&one, 1)])], &class(), now);
    assert_eq!(startups.phases()[0].1, StartupPhase::Laying);
    // A failure: wanted again, due later.
    let due = now + LAY_OUT_RETRY;
    startups.laid(&laying, StartupPhase::Wanted { due });
    assert_eq!(startups.phases()[0].1, StartupPhase::Wanted { due });

    // Laying at revision 1 while the push moves to revision 2: the end of the old lay-out
    // changes nothing.
    let laying = startups.next_due_at(due).unwrap();
    startups.apply(&[template("full", vec![startup(&one, 2)])], &class(), due);
    let artifact = ArtifactId::parse(&one).unwrap();
    let held = startups.laid(
        &laying,
        StartupPhase::Held(HeldStartup::built_here(artifact, DistributionLevel::Full)),
    );
    assert!(held.is_empty());
    assert_eq!(startups.phases()[0].1, StartupPhase::Wanted { due });
}

#[test]
fn a_declined_checkpoint_is_kept_with_its_reason_and_one_of_another_class_is_not() {
    let startups = PushedStartups::new();
    let (one, two) = (artifact_text(1), artifact_text(2));
    let mut other = startup(&two, 1);
    other.cpu_template = "t9".to_owned();
    let mut class = class();
    class.memory_plane = false;
    let (_, start) = startups.apply(
        &[template("full", vec![startup(&one, 1), other])],
        &class,
        Instant::now(),
    );
    assert!(!start, "nothing is wanted");
    let phases = startups.phases();
    assert_eq!(phases.len(), 1);
    assert!(matches!(&phases[0].1, StartupPhase::Declined(reason) if reason.contains("memory")));
}

#[test]
fn a_pushed_template_with_no_checkpoint_of_the_node_s_class_is_named_with_its_level() {
    let startups = PushedStartups::new();
    let now = Instant::now();
    // No checkpoint at all: the holdings still read the level the push names it at.
    let (held, start) = startups.apply(&[template("full", Vec::new())], &class(), now);
    assert!(held.is_empty());
    assert!(!start, "nothing is wanted");
    let named = TemplateStartups {
        level: DistributionLevel::Full,
        held: Vec::new(),
        unheld: 0,
    };
    assert_eq!(
        startups.by_template().into_values().collect::<Vec<_>>(),
        vec![named.clone()]
    );
    // Only a checkpoint of another class: nothing of it is kept, and the template is named.
    let mut other = startup(&artifact_text(1), 1);
    other.cpu_template = "t9".to_owned();
    startups.apply(&[template("full", vec![other])], &class(), now);
    assert_eq!(
        startups.by_template().into_values().collect::<Vec<_>>(),
        vec![named]
    );
    // The level follows the push, and a template that leaves it is forgotten.
    startups.apply(&[template("hot", Vec::new())], &class(), now);
    assert_eq!(
        startups
            .by_template()
            .into_values()
            .map(|template| template.level)
            .collect::<Vec<_>>(),
        vec![DistributionLevel::Hot]
    );
    startups.apply(&[], &class(), now);
    assert!(startups.by_template().is_empty());
}

#[test]
fn the_set_reports_its_checkpoints_by_state_as_they_move() {
    let startups = PushedStartups::new();
    let (one, two) = (artifact_text(1), artifact_text(2));
    let now = Instant::now();
    let mut class = class();
    let _ = startups.apply(
        &[template("full", vec![startup(&one, 1), startup(&two, 1)])],
        &class,
        now,
    );
    let reported = |startups: &PushedStartups| startups.state.lock().reported;
    let at = |state: StartupFillState| state.index();
    assert_eq!(reported(&startups)[at(StartupFillState::Wanted)], 2);
    let entry = startups.next_due_at(now).unwrap();
    assert_eq!(reported(&startups)[at(StartupFillState::Wanted)], 1);
    assert_eq!(reported(&startups)[at(StartupFillState::Laying)], 1);
    let _ = startups.laid(
        &entry,
        StartupPhase::Held(HeldStartup::built_here(
            agentrun_identity::ArtifactId::parse(&entry.startup.artifact_id).unwrap(),
            DistributionLevel::Full,
        )),
    );
    assert_eq!(reported(&startups)[at(StartupFillState::Held)], 1);
    assert_eq!(reported(&startups)[at(StartupFillState::Laying)], 0);
    // The node loses its memory plane: both are declined; none is ready.
    class.memory_plane = false;
    let _ = startups.apply(
        &[template("full", vec![startup(&one, 1), startup(&two, 1)])],
        &class,
        now,
    );
    assert_eq!(reported(&startups), {
        let mut counts = [0; StartupFillState::CARDINALITY];
        counts[at(StartupFillState::Declined)] = 2;
        counts
    });
}

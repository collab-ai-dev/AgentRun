use agentrun_scheduling::NodeSnapshot;

use super::*;
use crate::testkit::{class, facts, node, version};

/// `(checkpoint, nodes that restore it)` and `(class, its nodes, covered)`, as a read of `record`
/// by a tenant of any kind of node states them.
type Read = (Vec<(bool, Option<u64>)>, Vec<(String, u64, bool)>);

fn read(
    record: &internal::StoreTemplateRecord,
    nodes: &[(NodeEntry, Arc<NodeSnapshot>)],
    virt: VirtRequirement,
) -> Read {
    let facts: NodeList = nodes.iter().map(|(_, facts)| Arc::clone(facts)).collect();
    let census = Census::of(nodes.iter().map(|(node, _)| node), &facts, virt).unwrap();
    let version = crate::resources::template_version(record, Some(&census)).unwrap();
    let checkpoints = version.startups.iter().map(|s| (s.ready, s.nodes));
    let covered = version.coverage.unwrap().into_iter().map(|of| {
        let name = format!(
            "{} {} {}",
            of.class.restore_format.family, of.class.restore_format.revision, of.class.cpu_template
        );
        (name, of.nodes, of.covered)
    });
    (checkpoints.collect(), covered.collect())
}

/// `count` nodes of a class, each reading the origin of the versions.
fn nodes(
    name: &str,
    count: usize,
    revision: u64,
    templates: &[&str],
) -> Vec<(NodeEntry, Arc<NodeSnapshot>)> {
    (0..count)
        .map(|at| {
            let node = node(
                &format!("{name}{at}"),
                Some(("fc", revision)),
                templates,
                4096,
            );
            let facts = facts(&node, &["s3-main"], 4096, None);
            (node, facts)
        })
        .collect()
}

fn with(
    (node, facts): &(NodeEntry, Arc<NodeSnapshot>),
    change: impl FnOnce(&mut NodeSnapshot, &mut NodeTraits),
) -> (NodeEntry, Arc<NodeSnapshot>) {
    let mut facts = (**facts).clone();
    let mut traits = (*facts.traits).clone();
    change(&mut facts, &mut traits);
    facts.traits = Arc::new(traits);
    (node.clone(), Arc::new(facts))
}

#[test]
fn a_read_names_the_covered_classes() {
    let cell = [nodes("nodea", 3, 1, &["t1"]), nodes("nodeb", 2, 1, &["t2"])].concat();
    let record = version(&[(class("fc", 1, "t1"), 1, 1, true)]);
    let (checkpoints, classes) = read(&record, &cell, VirtRequirement::Any);
    assert_eq!(checkpoints, [(true, Some(3))]);
    assert_eq!(
        classes,
        [("fc 1 t1".into(), 3, true), ("fc 1 t2".into(), 2, false)]
    );
    // A version with no checkpoint covers none, and the read still names the classes to build for.
    let (_, classes) = read(&version(&[]), &cell, VirtRequirement::Any);
    assert_eq!(
        classes,
        [("fc 1 t1".into(), 3, false), ("fc 1 t2".into(), 2, false)]
    );
    // A replica that hears no node says nothing of nodes.
    assert!(Census::of([], &NodeList::default(), VirtRequirement::Any).is_none());
    let unknown = crate::resources::template_version(&record, None).unwrap();
    assert_eq!((unknown.startups[0].nodes, unknown.coverage), (None, None));
    assert!(unknown.startups[0].ready);
    assert_eq!(unknown.startups[0].class.cpu_template, "t1");
}

#[test]
fn an_older_checkpoint_covers_a_newer_revision() {
    let cell = [nodes("nodea", 1, 3, &["t1"]), nodes("nodeb", 1, 4, &["t1"])].concat();
    let covered = |revision| {
        let record = version(&[(class("fc", revision, "t1"), 1, 1, true)]);
        let (checkpoints, classes) = read(&record, &cell, VirtRequirement::Any);
        let covered: Vec<bool> = classes.iter().map(|(.., covered)| *covered).collect();
        (checkpoints[0].1.unwrap(), covered)
    };
    assert_eq!(covered(3), (2, vec![true, true]));
    assert_eq!(covered(4), (1, vec![false, true]));
    // A node that qualified another template restores it, and still builds for its own class.
    let cell = nodes("nodea", 1, 1, &["t2", "t1"]);
    let record = version(&[(class("fc", 1, "t1"), 1, 1, true)]);
    let read = read(&record, &cell, VirtRequirement::Any);
    assert_eq!(
        read,
        (vec![(true, Some(1))], vec![("fc 1 t2".into(), 1, true)])
    );
}

#[test]
fn a_class_whose_nodes_the_version_has_no_kernel_for_is_not_waited_for() {
    use internal::{TemplateTools, ToolsKernel, Virt};

    let of_kind = |name: &str, template: &str, kind| {
        let mut one = nodes(name, 1, 1, &[template]).remove(0);
        one.0.kind = Some(kind);
        with(&one, |_, traits| traits.kind = Some(kind))
    };
    let cell = [
        of_kind("nodea", "t1", NodeKind::Hardware),
        of_kind("nodeb", "t2", NodeKind::Pvm),
    ];
    let mut record = version(&[]);
    let pinned = |kinds: &[Virt]| {
        let kernel = |virt: &Virt| ToolsKernel {
            virt: *virt,
            ..Default::default()
        };
        let mut tools = TemplateTools::default();
        tools.image.agent_wire = "1.0".to_owned();
        tools.kernels = Some(kinds.iter().map(kernel).collect());
        tools
    };
    for (kinds, classes) in [
        (
            &[Virt::Hardware, Virt::Pvm][..],
            &["fc 1 t1", "fc 1 t2"][..],
        ),
        (&[Virt::Hardware], &["fc 1 t1"]),
        (&[Virt::Pvm], &["fc 1 t2"]),
    ] {
        record.tools = Some(pinned(kinds));
        let (_, named) = read(&record, &cell, VirtRequirement::Any);
        let named: Vec<_> = named.iter().map(|(class, ..)| class.as_str()).collect();
        assert_eq!(named, classes, "{kinds:?}");
    }
    let (_, named) = read(&record, &cell, VirtRequirement::Hardware);
    assert!(
        named.is_empty(),
        "no kernel of the version boots there: {named:?}"
    );
}

#[test]
fn a_checkpoint_that_is_not_ready_covers_nothing() {
    let cell = nodes("nodea", 2, 1, &["t1"]);
    let mut record = version(&[(class("fc", 1, "t1"), 1, 1, false)]);
    let none = (
        vec![(false, Some(0))],
        vec![("fc 1 t1".to_owned(), 2, false)],
    );
    assert_eq!(read(&record, &cell, VirtRequirement::Any), none);
    // Its artifact is gone altogether.
    record.startup_artifacts.clear();
    assert_eq!(read(&record, &cell, VirtRequirement::Any), none);
}

#[test]
fn only_a_node_that_would_take_the_create_is_counted() {
    let record = version(&[(class("fc", 1, "t1"), 1, 1, true)]);
    let cell = nodes("nodea", 4, 1, &["t1"]);
    let cell = [
        with(&cell[0], |facts, _| facts.placeable = false),
        with(&cell[1], |_, traits| traits.agent_wire_majors = vec![2]),
        with(&cell[2], |_, traits| {
            traits.origins = vec!["s3-other".to_owned()]
        }),
        cell[3].clone(),
    ];
    let (checkpoints, classes) = read(&record, &cell, VirtRequirement::Any);
    assert_eq!(checkpoints, [(true, Some(1))]);
    // The draining node is no node of the cell for now; the other two are of the class.
    assert_eq!(classes, [("fc 1 t1".into(), 3, true)]);

    // A tenant held to one kind of node is told of the nodes of that kind alone.
    let mut pvm = nodes("nodeb", 1, 1, &["t1"]).remove(0);
    pvm.0.kind = Some(NodeKind::Pvm);
    let pvm = with(&pvm, |_, traits| traits.kind = Some(NodeKind::Pvm));
    let (checkpoints, classes) = read(&record, &[pvm], VirtRequirement::Hardware);
    assert_eq!((checkpoints, classes), (vec![(true, Some(0))], vec![]));
}

#[test]
fn a_published_template_says_so() {
    let mut record = version(&[]);
    let published = |record: &internal::StoreTemplateRecord| {
        crate::resources::template_version(record, None)
            .unwrap()
            .published
    };
    assert!(!published(&record));
    record.artifact_id = "art1-pub-t0a1b2c3-0190f1e2d3c47a5b8c6d7e8f90a1b2c3".to_owned();
    assert!(published(&record));
}

/// Over cells of every mix, a class is covered exactly where a restore of a ready checkpoint finds
/// a node of it.
#[test]
fn a_read_and_the_placement_agree() {
    let mut seed = 7_u64;
    let mut next = |below: u64| {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % below
    };
    let mut restorable = 0;
    for _ in 0..200 {
        let cell: Vec<_> = (0..1 + next(6))
            .map(|at| {
                let template = ["t1", "t2"][next(2) as usize];
                let one = nodes(&format!("node{at}"), 1, 1 + next(3), &[template]).remove(0);
                let (open, wire) = (next(4) > 0, 1 + u32::from(next(5) == 0));
                with(&one, |facts, traits| {
                    facts.placeable = open;
                    traits.agent_wire_majors = vec![wire];
                })
            })
            .collect();
        let of = class("fc", 1 + next(3), ["t1", "t2"][next(2) as usize]);
        let record = version(&[(of, 1, 1, next(5) > 0)]);
        let list: NodeList = cell.iter().map(|(_, facts)| Arc::clone(facts)).collect();
        let picked = crate::create::pick_startup(
            &record,
            &crate::testkit::shape(1),
            VirtRequirement::Any,
            || list.clone(),
            |_| 0,
        );
        // One checkpoint is taken as it is, and whether a node restores it is the placement's.
        let placed = picked.is_ok_and(|(_, ready)| {
            let asks = Needs {
                origin: one_origin(Some(&ready), Some(&record)).unwrap(),
                memory: Some(Memory::of_ready(&ready)),
                ..Needs::default()
            };
            let allowed = Allowed {
                virt: VirtRequirement::Any,
                remote_memory: &[],
                rootfs: &[],
            };
            list.any_placeable(&asks.constraints(allowed).unwrap())
        });
        let (checkpoints, classes) = read(&record, &cell, VirtRequirement::Any);
        assert_eq!(classes.iter().any(|(.., covered)| *covered), placed);
        assert_eq!(checkpoints[0].1.unwrap() > 0, placed);
        restorable += usize::from(placed);
    }
    assert!((20..180).contains(&restorable), "{restorable}");
}

#[test]
fn the_templates_a_new_class_left_behind_are_counted() {
    let one = Arc::new(version(&[(class("fc", 1, "t1"), 1, 1, true)]));
    let both = Arc::new(version(&[
        (class("fc", 1, "t1"), 1, 1, true),
        (class("fc", 1, "t2"), 1, 2, true),
    ]));
    let count = |cell: &[(NodeEntry, Arc<NodeSnapshot>)]| {
        let facts: NodeList = cell.iter().map(|(_, facts)| Arc::clone(facts)).collect();
        let nodes = cell.iter().map(|(node, _)| node);
        let census = Census::of(nodes, &facts, VirtRequirement::Any).unwrap();
        census.uncovered(&[Arc::clone(&one), Arc::clone(&both)])
    };
    let old = nodes("nodea", 2, 1, &["t1"]);
    assert_eq!(count(&old), 0);
    let new = nodes("nodeb", 1, 1, &["t2"]);
    assert_eq!(count(&[old, new].concat()), 1);
}

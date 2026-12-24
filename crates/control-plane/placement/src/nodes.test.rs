use std::collections::BTreeMap;

use agentrun_scheduling::{HoldingFlags, NodeTraits};
use proptest::prelude::*;

use super::*;
use crate::testkit::key;

fn vector(entries: &[(&str, u64)]) -> ResourceVector {
    ResourceVector::of(entries).unwrap()
}

fn node(index: usize, sells: &[(&str, u64)], free: &[(&str, u64)]) -> NodeSnapshot {
    NodeSnapshot {
        free: vector(free),
        ..NodeSnapshot::open(
            key(&format!("node-{index:04}"), 1),
            agentrun_identity::NodeTag::from_value(1).unwrap(),
            Arc::new(NodeTraits::default()),
            vector(sells),
        )
    }
}

fn holding(realized: bool) -> Holding {
    Holding {
        flags: HoldingFlags {
            realized,
            ..HoldingFlags::default()
        },
        hash: u64::from(realized),
    }
}

fn plain(count: usize) -> NodeList {
    (0..count)
        .map(|index| Arc::new(node(index, &[("memory", 64)], &[("memory", 32)])))
        .collect()
}

#[test]
fn a_list_finds_its_nodes_by_key_and_by_place() {
    for count in [0, 1, 63, 64, 65, 200] {
        let list = plain(count);
        assert_eq!((list.len(), list.is_empty()), (count, count == 0));
        assert_eq!(list.iter().count(), count);
        for place in 0..count {
            let node = &list[place];
            assert_eq!(list.place(&node.key), Some(place));
            assert_eq!(list.places_of(&node.key.node_id), place..place + 1);
        }
        assert_eq!(list.place(&key("node-9999", 1)), None);
        assert_eq!(list.place(&key("a", 1)), None);
        assert!(list.places_of(&key("node-9999", 1).node_id).is_empty());
    }
    // Two incarnations of a node are two nodes.
    let twice: NodeList = [1, 2]
        .map(|incarnation| {
            Arc::new(NodeSnapshot {
                key: key("node-0", incarnation),
                ..node(0, &[("memory", 1)], &[])
            })
        })
        .into_iter()
        .collect();
    assert_eq!(twice.places_of(&key("node-0", 1).node_id), 0..2);
    assert_eq!(twice.place(&key("node-0", 2)), Some(1));
}

#[test]
fn a_list_handed_out_stays_as_it_was() {
    let mut list = plain(200);
    let before = list.clone();
    list.replace(70, Arc::new(node(70, &[("memory", 64)], &[("memory", 1)])));
    assert_eq!(before[70].free.get("memory"), 32);
    assert_eq!(list[70].free.get("memory"), 1);
    let request = vector(&[("memory", 1)]);
    let copies = |list: &NodeList| list.copies(70, &list.ask(&request));
    assert_eq!((copies(&before), copies(&list)), (Some(32), Some(1)));
    // Only the chunk of the node that changed is another.
    let shared = |chunk: usize| Arc::ptr_eq(&before.0.chunks[chunk], &list.0.chunks[chunk]);
    let changed: Vec<usize> = (0..before.0.chunks.len())
        .filter(|at| !shared(*at))
        .collect();
    assert_eq!(changed, [70 / CHUNK]);
}

#[test]
fn copies_are_those_the_free_room_holds_and_none_where_none_could_ever_be() {
    let list: NodeList = [
        node(
            0,
            &[("memory", 64), ("vcpu", 8)],
            &[("memory", 40), ("vcpu", 3)],
        ),
        node(
            1,
            &[("memory", 64), ("vcpu", 8)],
            &[("memory", 9), ("vcpu", 8)],
        ),
        // It never sold a resource the create asks.
        node(2, &[("memory", 64)], &[("memory", 64)]),
        // It drains.
        NodeSnapshot {
            placeable: false,
            ..node(3, &[("memory", 64), ("vcpu", 8)], &[("memory", 64)])
        },
    ]
    .into_iter()
    .map(Arc::new)
    .collect();
    let request = vector(&[("memory", 10), ("vcpu", 1)]);
    let ask = list.ask(&request);
    let copies: Vec<Option<u64>> = (0..4).map(|place| list.copies(place, &ask)).collect();
    assert_eq!(copies, [Some(3), Some(0), None, None]);
    // A resource nothing here sells.
    let other = vector(&[("gpu", 1)]);
    assert_eq!(list.copies(0, &list.ask(&other)), None);
    assert!(list.takes_creates());
    assert!(!NodeList::default().takes_creates());
}

#[test]
fn a_node_that_sells_more_than_the_columns_hold_is_read_whole() {
    let names: Vec<String> = (0..COLUMNS + 2).map(|name| format!("r{name}")).collect();
    let sells: Vec<(&str, u64)> = names.iter().map(|name| (name.as_str(), 10)).collect();
    let mut list: NodeList = [node(0, &sells, &sells)]
        .into_iter()
        .map(Arc::new)
        .collect();
    for name in &names {
        let request = vector(&[(name, 3)]);
        assert_eq!(list.copies(0, &list.ask(&request)), Some(3), "{name}");
    }
    // A plain node beside it is read from its columns, whatever took them.
    list.list([(0, Arc::new(node(1, &[("r7", 9)], &[("r7", 8)])))]);
    let request = vector(&[("r7", 4)]);
    assert_eq!(list.copies(0, &list.ask(&request)), Some(2));
}

/// A step of the holder index: a node publishes what it holds, or comes and goes.
#[derive(Clone, Debug)]
enum Step {
    Publish(usize, BTreeMap<u8, bool>),
    Rejoin(usize),
}

/// What a node of the model stated last.
#[derive(Clone, Debug)]
struct Stated {
    templates: SharedMap<Arc<str>, Holding>,
    images: Arc<BTreeMap<ArtifactId, bool>>,
}

fn held(stated: Option<&Stated>) -> OnNode<'_> {
    OnNode {
        templates: stated.map(|stated| &stated.templates),
        images: stated.map(|stated| &stated.images),
    }
}

fn image(n: u8) -> ArtifactId {
    ArtifactId::parse(&format!(
        "art1-abcd1234-0190f5a87c3e7d4a9b2c0000000000{n:02x}"
    ))
    .unwrap()
}

fn steps() -> impl Strategy<Value = Vec<Step>> {
    let holds = prop::collection::btree_map(0..6u8, any::<bool>(), 0..5);
    let step = prop_oneof![
        4 => (0..12usize, holds).prop_map(|(node, holds)| Step::Publish(node, holds)),
        1 => (0..12usize).prop_map(Step::Rejoin),
    ];
    prop::collection::vec(step, 1..80)
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    #[test]
    fn the_index_names_the_nodes_a_scan_finds(steps in steps()) {
        let mut index = HolderIndex::default();
        let mut nodes: Vec<(u32, Option<Stated>)> = (0..12).map(|_| (index.join(), None)).collect();
        for step in steps {
            let before = index.clone();
            let seen = (before.by_template.clone(), before.by_image.clone());
            match step {
                Step::Publish(at, holds) => {
                    let templates = holds
                        .iter()
                        .map(|(name, realized)| {
                            (Arc::from(format!("t{name}").as_str()), holding(*realized))
                        })
                        .collect();
                    // A mapped image and one that is not are both held.
                    let images = holds.iter().map(|(n, mapped)| (image(*n), *mapped)).collect();
                    let stated = Stated { templates, images: Arc::new(images) };
                    index.moved(nodes[at].0, held(nodes[at].1.as_ref()), held(Some(&stated)));
                    nodes[at].1 = Some(stated);
                }
                Step::Rejoin(at) => {
                    index.leave(nodes[at].0, held(nodes[at].1.as_ref()));
                    nodes[at] = (index.join(), None);
                }
            }
            for n in 0..6u8 {
                let name = format!("t{n}");
                let scan = |holds: &dyn Fn(&Stated) -> bool| {
                    let mut scan: Vec<u32> = nodes
                        .iter()
                        .filter(|(_, stated)| stated.as_ref().is_some_and(holds))
                        .map(|(ordinal, _)| *ordinal)
                        .collect();
                    scan.sort_unstable();
                    scan
                };
                let indexed = index.by_template.get(name.as_str()).map(|held| (**held).clone());
                let bytes = scan(&|stated| stated.templates.get(name.as_str()).is_some_and(is_local));
                prop_assert_eq!(indexed.unwrap_or_default(), bytes);
                let indexed = index.by_image.get(&image(n)).map(|held| (**held).clone());
                let memory = scan(&|stated| stated.images.contains_key(&image(n)));
                prop_assert_eq!(indexed.unwrap_or_default(), memory);
            }
            // Who read the index before the change still reads what it was.
            prop_assert_eq!((&before.by_template, &before.by_image), (&seen.0, &seen.1));
        }
    }
}

#[test]
fn holders_stand_where_the_list_says_and_registered_ones_are_none() {
    let mut index = HolderIndex::default();
    let ordinals: Vec<u32> = (0..4).map(|_| index.join()).collect();
    let mut takes = |ordinal, realized| {
        let templates = [(Arc::from("t"), holding(realized))].into_iter().collect();
        let templates = Some(&templates);
        index.moved(
            ordinal,
            OnNode::default(),
            OnNode {
                templates,
                images: None,
            },
        );
        index.clone()
    };
    takes(ordinals[1], true);
    takes(ordinals[2], false);
    let index = takes(ordinals[3], true);
    let of = |at: usize| (ordinals[at], Arc::new(node(at, &[("memory", 1)], &[])));
    let mut list = NodeList::default();
    list.list([of(0), of(1), of(2)]);
    list.hold(&index);
    let holders = list.holders("t");
    // The third holder has not opened its stream: it is in no list.
    let places: Vec<Option<usize>> = (0..holders.len()).map(|at| holders.place(at)).collect();
    assert_eq!(places, [Some(1), None]);
    assert!(list.holders("other").is_empty());
    // A node came in before them: the same index, other places.
    let index = takes(ordinals[0], true);
    let first = (ordinals[0], Arc::new(node(9, &[("memory", 1)], &[])));
    list.list([of(1), of(3), first]);
    list.hold(&index);
    let holders = list.holders("t");
    let places: Vec<Option<usize>> = (0..holders.len()).map(|at| holders.place(at)).collect();
    assert_eq!(places, [Some(2), Some(0), Some(1)]);
}

#[test]
fn nodes_alike_are_counted_together_and_those_that_take_nothing_not_at_all() {
    let wires = |majors: &[u32]| {
        Arc::new(NodeTraits {
            agent_wire_majors: majors.to_vec(),
            ..NodeTraits::default()
        })
    };
    let (old, new) = (wires(&[1]), wires(&[1, 2]));
    let list: NodeList = (0..70)
        .map(|at| {
            let mut node = node(at, &[("memory", 1)], &[]);
            node.traits = Arc::clone(if at < 60 { &old } else { &new });
            node.placeable = at != 65;
            Arc::new(node)
        })
        .collect();
    let speaks = |major| PlacementConstraints {
        agent_wire_major: Some(major),
        ..PlacementConstraints::default()
    };
    let asked = [speaks(1), speaks(2), speaks(3)];
    assert_eq!(list.placeable(&asked), [69, 9, 0]);
    assert_eq!(
        asked.each_ref().map(|asked| list.any_placeable(asked)),
        [true, true, false]
    );
    assert!(!NodeList::default().any_placeable(&PlacementConstraints::default()));
}

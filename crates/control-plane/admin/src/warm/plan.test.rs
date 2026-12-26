use std::sync::Arc;

use proptest::prelude::*;

use super::*;
use crate::testkit::{view, warm};

const NOW: i64 = 10_000_000;

const RULES: Rules = Rules {
    now_ms: NOW,
    max_idle_age_secs: 3_600,
    renewal_secs: 20,
};

/// A key that wants `count`, with its stock, that was as short in the round before.
fn inputs(count: u64, ready: u64, creating: u64, pending: u64) -> KeyInputs {
    KeyInputs {
        count,
        floor: count,
        ready,
        creating,
        pending,
        oldest_age_secs: Some(10),
        is_standing: true,
        ..KeyInputs::default()
    }
}

#[test]
fn a_shortfall_that_stands_is_created() {
    let mut i = inputs(4, 1, 0, 0);
    assert_eq!(plan_key(i, &RULES).create, 3);
    i.is_standing = false;
    assert_eq!(plan_key(i, &RULES).create, 0, "a refill may be under way");
    let covered = plan_key(inputs(4, 1, 1, 1), &RULES);
    assert_eq!(covered.create, 1, "creating and pending count as stock");
}

#[test]
fn stock_that_is_being_built_is_no_surplus() {
    let plan = plan_key(inputs(2, 2, 1, 0), &RULES);
    assert_eq!((plan.create, plan.surplus, plan.lists()), (0, 0, false));
    let plan = plan_key(inputs(2, 3, 0, 0), &RULES);
    assert_eq!((plan.create, plan.surplus, plan.lists()), (0, 1, true));
    let plan = plan_key(inputs(2, 2, 0, 1), &RULES);
    assert_eq!(plan.surplus, 1, "one that was answered is ready");
}

#[test]
fn a_profile_that_names_no_key_keeps_its_count_from_every_surplus() {
    let mut i = inputs(2, 7, 0, 0);
    i.floor = 7;
    assert!(!plan_key(i, &RULES).lists());
    i.ready = 9;
    assert_eq!(plan_key(i, &RULES).surplus, 2);
}

#[test]
fn a_full_aged_key_gets_its_replacement_first() {
    let aged = |count| KeyInputs {
        oldest_age_secs: Some(3_600),
        ..inputs(count, count, 0, 0)
    };
    let plan = plan_key(aged(2), &RULES);
    assert_eq!((plan.create, plan.renewal, plan.lists()), (1, true, false));
    // 400 sandboxes at one every 20 s would take over two hours.
    assert_eq!(plan_key(aged(400), &RULES).create, 3);
    let none = |i: KeyInputs, why: &str| {
        let plan = plan_key(i, &RULES);
        assert_eq!((plan.create, plan.renewal), (0, false), "{why}");
    };
    let mut i = aged(2);
    i.renewal_paused = true;
    none(i, "the quota or the room refused one lately");
    let mut i = aged(2);
    i.in_doubt = true;
    none(i, "one may be on its way");
    let mut i = aged(2);
    i.pending = 1;
    none(i, "one replacement at a time");
    let mut i = aged(2);
    i.backoff.fail(NOW);
    none(i, "the template fails");
    let never = Rules {
        max_idle_age_secs: 0,
        ..RULES
    };
    assert_eq!(plan_key(aged(2), &never).create, 0, "0 never renews");
    none(aged(0), "a key that wants nothing");
    let mut i = aged(3);
    i.creating = 1;
    none(i, "one is being built");
    let mut i = aged(2);
    i.oldest_age_secs = Some(3_599);
    none(i, "it is not old yet");
    i.oldest_age_secs = None;
    none(i, "no node states an age");
    let mut i = aged(3);
    i.ready = 2;
    let plan = plan_key(i, &RULES);
    assert_eq!((plan.create, plan.renewal), (1, false), "it is filled");
}

#[test]
fn an_age_is_never_younger_than_its_node_reported_it() {
    let mut views = [view("n1", 1, NOW), view("n2", 2, NOW)];
    views[0].warm = Arc::new(vec![warm("t", "k", 1, 0, Some(3_000))]);
    views[1].warm = Arc::new(vec![warm("t", "k", 0, 2, None)]);
    for (report_ms, age) in [(NOW - 700_000, 3_700), (NOW + 700_000, 3_000)] {
        views[0].report_ms = Some(report_ms);
        let table = StockTable::build(&views, NOW);
        let stock = table.get("t", "k").unwrap();
        assert_eq!((stock.ready, stock.creating), (1, 2));
        assert_eq!(stock.oldest_age_secs, Some(age));
    }
    let building = StockTable::build(&views[1..], NOW);
    assert_eq!(building.get("t", "k").unwrap().oldest_age_secs, None);
}

#[test]
fn stock_on_a_draining_node_is_ended_once_it_is_replaced() {
    let mut i = inputs(3, 0, 0, 0);
    i.drained = 3;
    let plan = plan_key(i, &RULES);
    assert_eq!((plan.create, plan.drained), (3, 0), "the replacement first");
    i.ready = 3;
    let plan = plan_key(i, &RULES);
    assert_eq!((plan.create, plan.surplus, plan.drained), (0, 0, 3));
    // The old stock counts against the quota, so nothing is built until it goes.
    i.ready = 1;
    i.at_quota = true;
    assert_eq!(plan_key(i, &RULES).drained, 2);
}

#[test]
fn stock_counts_live_nodes_and_grows_ages_by_the_time_since_the_report() {
    let mut a = view("n1", 1, NOW);
    a.report_ms = Some(NOW - 5_000);
    a.warm = Arc::new(vec![
        warm("t", "k", 2, 1, Some(100)),
        warm("t", "other", 9, 0, None),
    ]);
    let mut b = view("n2", 2, NOW);
    b.warm = Arc::new(vec![warm("t", "k", 1, 0, Some(200))]);
    let mut silent = view("n3", 3, NOW);
    silent.last_frame_ms = Some(NOW - 60_000);
    silent.warm = Arc::new(vec![warm("t", "k", 50, 0, Some(9999))]);
    let mut draining = view("n4", 4, NOW);
    draining.drain = Drain::Draining;
    draining.warm = Arc::new(vec![warm("t", "k", 4, 1, Some(9999))]);
    let views = [a, b, silent, draining];
    let mut table = StockTable::build(&views, NOW);
    let stock = table.get("t", "k").unwrap();
    assert_eq!((stock.ready, stock.creating, stock.drained), (3, 1, 4));
    assert_eq!(stock.oldest_age_secs, Some(200));
    assert_eq!(table.get("t", "other").unwrap().ready, 9);
    assert_eq!(table.keys_of("t").count(), 2);
    assert_eq!(table.tenants().collect::<Vec<_>>(), ["t"]);
    // A create that was answered may still show as being built, on its own node alone.
    let stock = table.get_mut("t", "k").unwrap();
    stock.made_on(1);
    assert_eq!(stock.creating, 1);
    stock.made_on(0);
    stock.made_on(0);
    assert_eq!(stock.creating, 0);
    let mut oldest = views[0].clone();
    Arc::make_mut(&mut oldest.warm)[0].oldest_ready_age_secs = Some(300);
    let table_of = [oldest];
    let table = StockTable::build(&table_of, NOW);
    assert_eq!(table.get("t", "k").unwrap().oldest_age_secs, Some(305));
}

#[test]
fn the_counts_of_profiles_that_name_one_key_add_up() {
    let profile = |count, frozen_count| StoreWarmProfile {
        count,
        frozen_count,
        ..StoreWarmProfile::default()
    };
    let mut wants = TenantWants::default();
    wants.add(0, &profile(2, None), Some(("k", "f")));
    wants.add(1, &profile(5, Some(5)), Some(("k", "f")));
    assert_eq!((wants.keys["k"].count, wants.keys["f"].count), (2, 5));
    assert_eq!(wants.keys["k"].owners, [0, 1]);
    assert_eq!(wants.keys["f"].owners, [1]);
    assert!(wants.attributable());
    wants.add(2, &profile(3, Some(9)), None);
    assert_eq!(wants.unresolved, 3);
    assert!(!wants.attributable());
    assert_eq!(
        tiers(&profile(1, Some(5))),
        (0, 1),
        "a frozen count is at most the count"
    );
}

fn listed(id: &str, node: &str, age: u64) -> WarmStockListed {
    WarmStockListed {
        sandbox_id: id.to_owned(),
        node: node.to_owned(),
        ready_age_secs: age,
        held_for_offer: false,
    }
}

fn floor(floor: u64) -> Trim {
    Trim {
        floor,
        ..Trim::default()
    }
}

fn judged(list: &[WarmStockListed], truncated: bool, trim: &Trim) -> Vec<String> {
    let judging = Judging {
        draining: &["drains"].into_iter().collect(),
        recent: &BTreeMap::from([("mine".to_owned(), 0)]),
        max_idle_age_secs: 3_600,
    };
    choose_kills(list, truncated, trim, &judging)
}

#[test]
fn the_list_says_how_many_go() {
    let list: Vec<_> = (0..11).map(|i| listed(&format!("s{i}"), "n", i)).collect();
    let mut trim = floor(10);
    trim.confirmed = 2;
    assert_eq!(
        judged(&list, false, &trim),
        ["s10"],
        "one of the two is gone"
    );
    assert!(judged(&list[..10], false, &trim).is_empty());
    // A create that was answered and is not on the list is stock all the same.
    trim.pending = vec!["s0".to_owned(), "new".to_owned()];
    assert_eq!(judged(&list, false, &trim).len(), 2);
    // A list that is not whole says nothing about the number.
    assert_eq!(judged(&list[..3], true, &trim), ["s2", "s1"]);
    trim.confirmed = 0;
    assert!(judged(&list[..3], true, &trim).is_empty());
}

#[test]
fn old_stock_goes_first_then_that_of_the_fullest_node_and_never_what_an_offer_holds() {
    let mut list = vec![
        listed("a1", "a", 10),
        listed("b1", "b", 50),
        listed("b2", "b", 90),
        listed("b3", "b", 70),
        listed("mine", "b", 99),
        listed("c1", "c", 3_700),
    ];
    list[3].held_for_offer = true;
    let go = |n: u64| judged(&list, false, &floor(6 - n));
    assert_eq!(go(1), ["c1"], "past the renewal age, on the emptiest node");
    assert_eq!(go(3), ["c1", "b2", "b1"], "the oldest of the fullest node");
    assert_eq!(
        judged(&list, false, &floor(0)),
        ["c1", "b2", "b1", "a1", "mine"],
        "what was made just now goes last, and what an offer holds stays"
    );
    let never_renewed = Judging {
        draining: &BTreeSet::new(),
        recent: &BTreeMap::new(),
        max_idle_age_secs: 0,
    };
    let go = choose_kills(&list, false, &floor(5), &never_renewed);
    assert_eq!(
        go,
        ["mine"],
        "with no renewal age the fullest node's oldest"
    );
}

#[test]
fn stock_nobody_names_goes_a_part_at_a_time() {
    let mut list: Vec<_> = (0..100).map(|i| listed(&format!("s{i}"), "n", i)).collect();
    list.push(listed("d", "drains", 0));
    let trim = Trim {
        unwanted: true,
        ..Trim::default()
    };
    let kills = judged(&list, true, &trim);
    assert_eq!(kills.len(), RETIRED_AT_ONCE);
    assert_eq!(kills[0], "d", "what nobody can take first");
}

#[test]
fn a_draining_node_keeps_its_stock_until_the_list_shows_the_replacement() {
    let list = [
        listed("d1", "drains", 5),
        listed("d2", "drains", 9),
        listed("a", "n", 1),
        listed("b", "n", 1),
    ];
    assert_eq!(judged(&list, false, &floor(2)), ["d2", "d1"]);
    let mut trim = floor(3);
    assert!(judged(&list, false, &trim).is_empty());
    trim.at_quota = true;
    assert_eq!(judged(&list, false, &trim), ["d2"], "one is to be built");
}

proptest! {
    /// The table holds what a walk over every node for each key would count.
    #[test]
    fn the_table_counts_as_a_walk_for_each_key_does(
        nodes in proptest::collection::vec(
            (
                any::<bool>(),
                any::<bool>(),
                0i64..14_000,
                proptest::collection::vec((0u8..3, 0u8..4, 0u64..5, 0u64..3, 0u64..100), 0..8),
            ),
            0..12,
        )
    ) {
        let views: Vec<NodeView> = (nodes.iter().enumerate())
            .map(|(at, (silent, drains, ago, stock))| {
                let mut node = view(&format!("n{at}"), at as u128, NOW);
                node.last_frame_ms = Some(if *silent { NOW - 60_000 } else { NOW });
                node.report_ms = Some(NOW - ago);
                node.drain = if *drains { Drain::Draining } else { Drain::Open };
                let stock = stock.iter().map(|(tenant, key, ready, creating, age)| {
                    let age = (*ready > 0).then_some(*age);
                    warm(&format!("t{tenant}"), &format!("k{key}"), *ready, *creating, age)
                });
                node.warm = Arc::new(stock.collect());
                node
            })
            .collect();
        let table = StockTable::build(&views, NOW);
        for tenant in (0..3).map(|t| format!("t{t}")) {
            for key in (0..4).map(|k| format!("k{k}")) {
                let mut walked = KeyStock::default();
                for node in views.iter().filter(|node| node.live(NOW)) {
                    let since = (NOW - node.report_ms.unwrap()) as u64 / 1_000;
                    let own = node.warm.iter().filter(|h| h.tenant_id == tenant && h.key == key);
                    for held in own {
                        if node.drain != Drain::Open {
                            walked.drained += held.ready;
                            continue;
                        }
                        walked.ready += held.ready;
                        walked.creating += held.creating;
                        let age = held.oldest_ready_age_secs.map(|age| age + since);
                        walked.oldest_age_secs = walked.oldest_age_secs.max(age);
                    }
                }
                let held = table.get(&tenant, &key).cloned().unwrap_or_default();
                let held = KeyStock { creating_on: Vec::new(), ..held };
                prop_assert_eq!(held, walked);
            }
        }
    }

    #[test]
    fn kills_keep_the_nodes_level(stock in proptest::collection::vec(1usize..12, 1..6), n in 0usize..30) {
        let mut list = Vec::new();
        for (node, held) in stock.iter().enumerate() {
            for i in 0..*held {
                list.push(listed(&format!("s{node}-{i}"), &format!("n{node}"), i as u64));
            }
        }
        let n = n.min(list.len());
        let floor = floor((list.len() - n) as u64);
        let gone = judged(&list, false, &floor);
        prop_assert_eq!(gone.len(), n);
        let left = |node: usize| {
            let of = |s: &&WarmStockListed| s.node == format!("n{node}") && !gone.contains(&s.sandbox_id);
            list.iter().filter(of).count()
        };
        let most = (0..stock.len()).map(left).max().unwrap_or(0);
        for (node, held) in stock.iter().enumerate() {
            // A node lost some only while it held as much as any other.
            prop_assert!(left(node) == *held || left(node) + 1 >= most);
        }
    }

    #[test]
    fn a_renewal_ends_the_oldest(ages in proptest::collection::vec(0u64..5_000, 1..20)) {
        let list: Vec<_> = (ages.iter().enumerate())
            .map(|(i, age)| listed(&format!("s{i}"), &format!("n{}", i % 3), *age))
            .collect();
        let oldest = ages.iter().max().copied().unwrap_or(0);
        prop_assume!(oldest >= 3_600);
        let gone = judged(&list, false, &floor(ages.len() as u64 - 1));
        prop_assert_eq!(gone.len(), 1);
        let killed = list.iter().find(|s| s.sandbox_id == gone[0]).map(|s| s.ready_age_secs);
        prop_assert_eq!(killed, Some(oldest));
    }
}

#[test]
fn backoff_doubles_to_ten_minutes_with_one_probe_a_window() {
    let mut b = Backoff::default();
    assert_eq!(b.allow(5, 0), 5);
    b.fail(0);
    assert_eq!(b.allow(5, 9_999), 0);
    assert_eq!(b.allow(5, 10_000), 1);
    for _ in 0..10 {
        b.fail(0);
    }
    assert_eq!(b.allow(5, BACKOFF_MAX_MS - 1), 0);
    assert_eq!(b.allow(5, BACKOFF_MAX_MS), 1);
    b.succeed();
    assert_eq!(b.allow(5, 0), 5);
}

#[test]
fn a_failure_message_is_clipped_on_a_character() {
    assert_eq!(clip("short"), "short");
    let long = "é".repeat(400);
    let c = clip(&long);
    assert!(c.len() <= 512);
    assert!(long.starts_with(&c));
}

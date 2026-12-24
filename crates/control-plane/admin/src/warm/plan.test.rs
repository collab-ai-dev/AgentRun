use std::sync::Arc;

use super::*;
use crate::testkit::{view, warm};

const NOW: i64 = 10_000_000;

fn inputs(count: u64, ready: u64, creating: u64, pending: u64, short_rounds: u32) -> ProfileInputs {
    ProfileInputs {
        count,
        stock: KeyStock {
            ready,
            creating,
            oldest_age_secs: Some(10),
        },
        pending,
        short_rounds,
        max_idle_age_secs: 3600,
        quota_blocked: false,
        max_creates: 32,
    }
}

#[test]
fn a_shortfall_is_created_on_the_second_round_that_sees_it() {
    assert_eq!(plan_profile(inputs(4, 1, 0, 0, 1)).create, 0);
    assert_eq!(plan_profile(inputs(4, 1, 0, 0, 2)).create, 3);
    assert_eq!(
        plan_profile(inputs(4, 1, 1, 1, 2)).create,
        1,
        "creating and pending count as stock"
    );
    assert_eq!(
        plan_profile(inputs(100, 0, 0, 0, 2)).create,
        32,
        "at most the per-profile bound"
    );
}

#[test]
fn a_surplus_is_trimmed_at_once() {
    let p = plan_profile(inputs(2, 3, 1, 0, 0));
    assert_eq!(p.trim, 2);
    assert_eq!(p.create, 0);
}

#[test]
fn a_full_aged_key_is_renewed_make_before_break() {
    let mut i = inputs(2, 2, 0, 0, 0);
    i.stock.oldest_age_secs = Some(3600);
    let p = plan_profile(i);
    assert_eq!((p.create, p.renewal, p.trim), (1, true, 0));
    i.quota_blocked = true;
    assert_eq!(
        plan_profile(i).create,
        0,
        "at a quota limit the renewal is skipped"
    );
    i.quota_blocked = false;
    i.max_idle_age_secs = 0;
    assert_eq!(plan_profile(i).create, 0, "0 never renews");
    i.max_idle_age_secs = 3600;
    i.pending = 1;
    assert_eq!(plan_profile(i).create, 0, "one replacement at a time");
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
    let s = stock(&[a.clone(), b, silent], NOW, "t", "k");
    assert_eq!(
        s,
        KeyStock {
            ready: 3,
            creating: 1,
            oldest_age_secs: Some(200)
        }
    );
    Arc::make_mut(&mut a.warm)[0].oldest_ready_age_secs = Some(300);
    assert_eq!(
        stock(&[a.clone()], NOW, "t", "k").oldest_age_secs,
        Some(305)
    );
    assert_eq!(stocked_keys(&[a], NOW, "t").len(), 2);
}

fn listed(id: &str, node: &str, age: u64, held: bool) -> WarmStockListed {
    WarmStockListed {
        sandbox_id: id.to_owned(),
        node: node.to_owned(),
        ready_age_secs: age,
        held_for_offer: held,
    }
}

#[test]
fn kills_rank_by_node_then_age_and_spare_offers_and_fresh_stock() {
    let list = vec![
        listed("a1", "a", 10, false),
        listed("b1", "b", 50, false),
        listed("b2", "b", 90, false),
        listed("b3", "b", 70, true),
        listed("b4", "b", 99, false),
    ];
    let just: BTreeSet<String> = ["b4".to_owned()].into_iter().collect();
    assert_eq!(rank_kills(&list, 3, &just), vec!["b2", "b1", "a1"]);
    assert_eq!(
        rank_kills(&list, 10, &just).len(),
        4,
        "never one an offer holds"
    );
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

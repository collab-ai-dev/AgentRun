use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::NodeTag;
use agentrun_internal_api::models::{
    BootStart, InternalErrorCode, TenantPolicy, WarmFailure, WarmResolution, WarmResolutionState,
    WarmSource, WarmStockListed, warm_failure,
};

use super::*;
use crate::clock::Clock;
use crate::testkit::{Fake, Rig, node_record, view, warm as holding};

const TENANT: &str = "tenant01";

fn profile(id: &str, template: &str, count: u32) -> StoreWarmProfile {
    profile_of(TENANT, id, template, count)
}

fn profile_of(tenant: &str, id: &str, template: &str, count: u32) -> StoreWarmProfile {
    StoreWarmProfile {
        tenant_id: tenant.to_owned(),
        id: id.to_owned(),
        source: WarmSource::BootStart(BootStart {
            template: template.to_owned(),
            ..BootStart::default()
        }),
        count,
        ..StoreWarmProfile::default()
    }
}

fn ready(key: &str) -> WarmResolution {
    WarmResolution {
        state: WarmResolutionState::Ready,
        key: Some(key.to_owned()),
        message: String::new(),
    }
}

async fn rig_with(profiles: Vec<StoreWarmProfile>) -> (Rig, WarmController<Fake>) {
    let mut settings = crate::config::Settings::default();
    settings.warm.resolve_spread = Duration::ZERO;
    controller_of(Rig::with(settings), profiles).await
}

async fn controller_of(rig: Rig, profiles: Vec<StoreWarmProfile>) -> (Rig, WarmController<Fake>) {
    rig.hold().await;
    rig.store.state.lock().policy.warm_profiles = profiles;
    rig.store.state.lock().policy.revision = 1;
    rig.api
        .state
        .lock()
        .resolutions
        .insert("tpl".to_owned(), ready("k1"));
    let c = WarmController::new(
        Arc::clone(&rig.ctx),
        Arc::new(Policies::default()),
        ProcessEpoch::new_v7(),
    );
    (rig, c)
}

fn stock_on_node(rig: &Rig, key: &str, ready: u64) {
    let now = rig.clock.now_ms();
    let mut v = view("n1", 1, now);
    v.warm = Arc::new(vec![holding("tenant01", key, ready, 0, Some(10))]);
    rig.facts.state.lock().views = vec![v];
}

/// A cell whose nodes keep what the controller makes and end what it kills, and report it before
/// each round.
#[derive(Default)]
struct Cell {
    /// By node: a sandbox, its tenant, its key and when it was ready.
    nodes: BTreeMap<&'static str, Vec<(String, String, String, i64)>>,
    draining: BTreeSet<&'static str>,
    held_for_offer: BTreeSet<String>,
    /// What the controller made and ended so far.
    made: usize,
    kills: usize,
    killed: Vec<String>,
}

fn tag_of(at: usize) -> String {
    format!("node{at:04}")
}

impl Cell {
    /// The cell of `nodes`, admitted in `rig`.
    async fn of(rig: &Rig, nodes: &[&'static str]) -> Self {
        let records = nodes.iter().enumerate().map(|(at, node)| {
            let mut record = node_record(node, at as u128 + 1, true);
            record.node_tag = tag_of(at);
            record
        });
        rig.store.state.lock().registry = records.collect();
        rig.ctx.registry.refresh(&rig.ctx.store).await.unwrap();
        Cell {
            nodes: nodes.iter().map(|node| (*node, Vec::new())).collect(),
            ..Cell::default()
        }
    }

    fn put(&mut self, node: &'static str, id: &str, tenant: &str, key: &str, ready_ms: i64) {
        let sandbox = (id.to_owned(), tenant.to_owned(), key.to_owned(), ready_ms);
        self.nodes.entry(node).or_default().push(sandbox);
    }

    fn held(&self, key: &str) -> usize {
        self.nodes.values().flatten().filter(|s| s.2 == key).count()
    }

    /// Takes what the controller did since the last report, and reports.
    fn report(&mut self, rig: &Rig) {
        let now = rig.clock.now_ms();
        let mut api = rig.api.state.lock();
        for (id, tenant, key) in &api.made[self.made..] {
            let tag = SandboxId::parse(id).unwrap().tag();
            let maker = (0..).find(|at| tag_of(*at) == tag.as_str()).unwrap();
            let stock = self.nodes.values_mut().nth(maker).unwrap();
            stock.push((id.clone(), tenant.clone(), key.clone(), now));
        }
        self.made = api.made.len();
        api.makers = (self.nodes.keys().enumerate())
            .filter(|(_, node)| !self.draining.contains(*node))
            .map(|(at, _)| NodeTag::parse(&tag_of(at)).unwrap())
            .collect();
        for kill in &api.kills[self.kills..] {
            for stock in self.nodes.values_mut() {
                stock.retain(|(id, ..)| !kill.sandbox_ids.contains(id));
            }
            self.killed.extend(kill.sandbox_ids.iter().cloned());
        }
        self.kills = api.kills.len();
        api.listed.clear();
        let mut views = Vec::new();
        for (at, (node, stock)) in self.nodes.iter().enumerate() {
            let mut view = view(node, at as u128 + 1, now);
            if self.draining.contains(node) {
                view.drain = Drain::Draining;
            }
            let mut holdings: BTreeMap<(&str, &str), (u64, u64)> = BTreeMap::new();
            for (id, tenant, key, ready_ms) in stock {
                let age = u64::try_from((now - ready_ms) / 1_000).unwrap();
                let held = holdings.entry((tenant, key)).or_default();
                *held = (held.0 + 1, held.1.max(age));
                let listed = WarmStockListed {
                    sandbox_id: id.clone(),
                    node: (*node).to_owned(),
                    ready_age_secs: age,
                    held_for_offer: self.held_for_offer.contains(id),
                };
                api.listed.entry(key.clone()).or_default().push(listed);
            }
            let holdings = holdings.iter();
            let holdings = holdings.map(|((t, k), (n, age))| holding(t, k, *n, 0, Some(*age)));
            view.warm = Arc::new(holdings.collect());
            views.push(view);
        }
        rig.facts.state.lock().views = views;
    }

    /// One period of the controller: the nodes report, and it runs a round.
    async fn round(&mut self, rig: &Rig, c: &WarmController<Fake>) -> WarmReport {
        rig.clock.advance(10_000);
        rig.hold().await;
        self.report(rig);
        let report = c.round().await.unwrap();
        self.report(rig);
        report
    }
}

fn set_resolution(rig: &Rig, template: &str, resolution: WarmResolution) {
    let mut api = rig.api.state.lock();
    api.resolutions.insert(template.to_owned(), resolution);
}

fn not_ready() -> WarmResolution {
    WarmResolution {
        state: WarmResolutionState::SnapshotNotReady,
        key: None,
        message: "not yet".to_owned(),
    }
}

#[test]
fn operation_ids_come_from_the_fence_the_process_and_a_counter() {
    let epoch = ProcessEpoch::new_v7();
    let op = |fence, counter| create_operation("tenant01", fence, epoch, counter).unwrap();
    assert_eq!(op(3, 1), op(3, 1));
    assert_ne!(op(3, 1), op(3, 2));
    assert_ne!(op(3, 1), op(4, 1));
    assert_ne!(
        op(3, 1),
        create_operation("tenant01", 3, ProcessEpoch::new_v7(), 1).unwrap()
    );
    assert!(create_operation("Not A Tenant", 3, epoch, 1).is_none());
}

#[tokio::test]
async fn a_shortfall_is_created_on_its_second_round_and_then_counts_as_stock() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    stock_on_node(&rig, "k1", 0);
    assert_eq!(c.round().await.unwrap().created, 0);
    assert_eq!(c.round().await.unwrap().created, 2);
    let creates = rig.api.state.lock().creates.clone();
    assert_ne!(creates[0].operation_id, creates[1].operation_id);
    assert!(
        creates
            .iter()
            .all(|r| r.key == "k1" && r.tenant_id == "tenant01")
    );
    // The creates count as stock until the node reports after them.
    assert_eq!(c.round().await.unwrap().created, 0);
}

#[tokio::test]
async fn a_surplus_is_trimmed_by_id_from_a_fresh_listing() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 3);
    rig.api.state.lock().listed.insert(
        "k1".to_owned(),
        (0..3)
            .map(|i| WarmStockListed {
                sandbox_id: format!("w{i}"),
                node: "n1".to_owned(),
                ready_age_secs: i,
                held_for_offer: false,
            })
            .collect(),
    );
    let report = c.round().await.unwrap();
    assert_eq!(report.killed, 2);
    let kills = rig.api.state.lock().kills.clone();
    assert_eq!(
        kills[0].sandbox_ids,
        vec!["w2".to_owned(), "w1".to_owned()],
        "the oldest first"
    );
}

#[tokio::test]
async fn stock_under_a_key_no_resolution_names_is_retired_after_two_rounds() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 0)]).await;
    stock_on_node(&rig, "old-key", 2);
    rig.api.state.lock().listed.insert(
        "old-key".to_owned(),
        vec![WarmStockListed {
            sandbox_id: "o1".to_owned(),
            node: "n1".to_owned(),
            ready_age_secs: 5,
            held_for_offer: false,
        }],
    );
    c.round().await.unwrap();
    assert!(rig.api.state.lock().kills.is_empty());
    c.round().await.unwrap();
    assert_eq!(
        rig.api.state.lock().kills[0].sandbox_ids,
        vec!["o1".to_owned()]
    );
}

#[tokio::test]
async fn the_stock_of_the_last_profile_a_tenant_removed_is_retired() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 1);
    rig.api.state.lock().listed.insert(
        "k1".to_owned(),
        vec![WarmStockListed {
            sandbox_id: "o1".to_owned(),
            node: "n1".to_owned(),
            ready_age_secs: 5,
            held_for_offer: false,
        }],
    );
    c.round().await.unwrap();
    c.round().await.unwrap();
    assert!(
        rig.api.state.lock().kills.is_empty(),
        "its profile names it"
    );
    // The tenant removes its only profile.
    let policies = Policies::default();
    rig.store.state.lock().policy.warm_profiles = Vec::new();
    let c = WarmController::new(
        Arc::clone(&rig.ctx),
        Arc::new(policies),
        ProcessEpoch::new_v7(),
    );
    c.round().await.unwrap();
    assert!(
        rig.api.state.lock().kills.is_empty(),
        "one round is no proof"
    );
    c.round().await.unwrap();
    let kills = rig.api.state.lock().kills.clone();
    assert_eq!(kills.len(), 1);
    assert_eq!(kills[0].tenant_id, "tenant01");
    assert_eq!(kills[0].sandbox_ids, vec!["o1".to_owned()]);
}

#[tokio::test]
async fn the_stock_of_a_revoked_tenant_is_retired_and_none_is_built() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    rig.store.state.lock().policy.policies = vec![TenantPolicy {
        tenant_id: "tenant01".to_owned(),
        revoked: true,
        ..TenantPolicy::default()
    }];
    stock_on_node(&rig, "k1", 1);
    rig.api.state.lock().listed.insert(
        "k1".to_owned(),
        vec![WarmStockListed {
            sandbox_id: "o1".to_owned(),
            node: "n1".to_owned(),
            ready_age_secs: 5,
            held_for_offer: false,
        }],
    );
    for _ in 0..3 {
        c.round().await.unwrap();
    }
    let state = rig.api.state.lock();
    assert!(state.creates.is_empty(), "the profile is one short");
    assert_eq!(state.kills[0].sandbox_ids, vec!["o1".to_owned()]);
}

#[tokio::test]
async fn a_refused_create_is_recorded_and_waits() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 0);
    rig.api.state.lock().create_error = Some((InternalErrorCode::QuotaExceeded, 429));
    c.round().await.unwrap();
    let report = c.round().await.unwrap();
    assert_eq!(report.failures, 1);
    let failures = rig.store.state.lock().warm_failures.clone();
    let f = failures.last().unwrap().2.failure.clone().unwrap();
    assert_eq!(f.reason, warm_failure::Reason::QuotaExhausted);
    // A round that sent creates waits its two rounds again.
    let before = rig.api.state.lock().creates.len();
    c.round().await.unwrap();
    assert_eq!(rig.api.state.lock().creates.len(), before);
}

#[tokio::test]
async fn an_unresolvable_source_records_its_failure_and_builds_nothing() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    rig.api.state.lock().resolutions.insert(
        "tpl".to_owned(),
        WarmResolution {
            state: WarmResolutionState::SnapshotNotReady,
            key: None,
            message: "not yet".to_owned(),
        },
    );
    stock_on_node(&rig, "k1", 0);
    c.round().await.unwrap();
    c.round().await.unwrap();
    assert!(rig.api.state.lock().creates.is_empty());
    let failures = rig.store.state.lock().warm_failures.clone();
    assert_eq!(
        failures[0].2.failure.as_ref().unwrap().reason,
        warm_failure::Reason::SnapshotNotReady
    );
}

#[tokio::test]
async fn nothing_runs_without_the_tenure() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    rig.clock.advance(16_000);
    assert_eq!(c.round().await.unwrap(), WarmReport::default());
    assert!(rig.api.state.lock().resolves.is_empty());
}

#[tokio::test]
async fn a_fresh_resolution_is_not_asked_again() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 1);
    c.round().await.unwrap();
    c.round().await.unwrap();
    assert_eq!(rig.api.state.lock().resolves.len(), 1);
}

#[tokio::test]
async fn a_create_in_doubt_is_asked_about_for_the_replay_window_from_its_first_send() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    rig.api.state.lock().create_unknown = true;
    stock_on_node(&rig, "k1", 0);
    c.round().await.unwrap();
    c.round().await.unwrap();
    let first = rig.api.state.lock().creates[0].operation_id;
    let asked = |rig: &Rig| {
        rig.api
            .state
            .lock()
            .creates
            .iter()
            .filter(|r| r.operation_id == first)
            .count()
    };
    assert_eq!(asked(&rig), 1);
    let warm = rig.ctx.settings.warm;
    let interval = i64::try_from(warm.interval.as_millis()).unwrap();
    let window = i64::try_from(warm.replay_window.as_millis()).unwrap();
    let round = |rig: &Rig| {
        rig.clock.advance(interval);
        stock_on_node(rig, "k1", 0);
    };
    // Each round inside the window asks the same operation again, and an unknown answer does
    // not restart its window.
    let mut elapsed = 0;
    while elapsed + interval < window {
        round(&rig);
        rig.hold().await;
        c.round().await.unwrap();
        elapsed += interval;
    }
    let within = asked(&rig);
    // A round that sent it waits its two rounds again.
    let every = 2 * interval;
    assert_eq!(within, usize::try_from(window / every).unwrap());
    for _ in 0..3 {
        round(&rig);
        rig.hold().await;
        c.round().await.unwrap();
    }
    assert_eq!(asked(&rig), within, "not asked once its window passed");
}

#[tokio::test]
async fn a_profile_keeps_its_frozen_count_under_the_frozen_key() {
    let mut frozen = profile("p1", "tpl", 3);
    frozen.frozen_count = Some(2);
    let (rig, c) = rig_with(vec![frozen]).await;
    stock_on_node(&rig, "k1", 0);
    assert_eq!(c.round().await.unwrap().created, 0);
    assert_eq!(c.round().await.unwrap().created, 3);
    let creates = rig.api.state.lock().creates.clone();
    let frozen_key = frozen_key("k1");
    assert_eq!(frozen_key, "k1:frozen", "a key that is not a domain key");
    assert_eq!(creates.iter().filter(|r| r.key == "k1").count(), 1);
    assert_eq!(creates.iter().filter(|r| r.key == frozen_key).count(), 2);
    // Frozen stock is not an orphan: nothing under the frozen key is retired.
    let now = rig.clock.now_ms();
    let mut v = view("n1", 1, now);
    v.warm = Arc::new(vec![
        holding("tenant01", "k1", 1, 0, Some(10)),
        holding("tenant01", &frozen_key, 2, 0, Some(10)),
    ]);
    rig.facts.state.lock().views = vec![v];
    for _ in 0..3 {
        let report = c.round().await.unwrap();
        assert_eq!((report.created, report.killed), (0, 0));
    }
}

#[test]
fn the_frozen_key_of_a_domain_key_is_its_digest_form() {
    let text = format!(
        "boot:{}:none:1x512:native.1:latency_sensitive:l0123456789abcdef",
        agentrun_identity::ArtifactId::new_v7(false, TenantId::parse("tenant01").unwrap())
    );
    let running = agentrun_domain::WarmKey::parse(&text).unwrap();
    assert_eq!(
        frozen_key(running.as_str()),
        running.frozen().unwrap().as_str()
    );
    assert!(frozen_key(running.as_str()).starts_with("frozen:"));
}

/// The controller sees nothing: every stock looks empty, and it must not fill it again.
#[tokio::test]
async fn with_no_node_to_be_heard_nothing_is_made_and_nothing_ends() {
    let profiles = (0..10)
        .map(|i| profile(&format!("p{i}"), "tpl", 2))
        .collect();
    let (rig, c) = rig_with(profiles).await;
    let mut cell = Cell::of(&rig, &[]).await;
    for _ in 0..20 {
        let report = cell.round(&rig, &c).await;
        assert!(report.blind);
    }
    assert_eq!(rig.ctx.metrics.warm_blind.get(()), 1);
    let api = rig.api.state.lock();
    assert!(api.creates.is_empty() && api.kills.is_empty());
}

#[tokio::test]
async fn a_controller_that_hears_a_few_nodes_waits_and_then_takes_the_rest_as_gone() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    let mut cell = Cell::of(&rig, &["n1"]).await;
    let silent = (2..=100).map(|i| node_record(&format!("n{i}"), i, true));
    rig.store.state.lock().registry.extend(silent);
    rig.ctx.registry.refresh(&rig.ctx.store).await.unwrap();
    for _ in 0..59 {
        assert!(cell.round(&rig, &c).await.blind);
    }
    assert!(rig.api.state.lock().creates.is_empty());
    for _ in 0..5 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(cell.held("k1"), 2, "half of the cell may be lost");
    assert_eq!(rig.ctx.metrics.warm_blind.get(()), 0);
}

#[tokio::test]
async fn profiles_that_share_a_key_keep_the_sum_of_their_counts() {
    for counts in [vec![2, 5], vec![3, 3], vec![2, 5, 5]] {
        let named = counts.iter().enumerate();
        let profiles = named.map(|(i, n)| profile(&format!("p{i}"), "tpl", *n));
        let (rig, c) = rig_with(profiles.collect()).await;
        let mut cell = Cell::of(&rig, &["n1", "n2"]).await;
        let sum: u32 = counts.iter().sum();
        for _ in 0..20 {
            cell.round(&rig, &c).await;
        }
        assert_eq!(cell.held("k1"), sum as usize, "{counts:?}");
        assert_eq!((cell.made, cell.killed.len()), (sum as usize, 0));
    }
}

/// A source that names another key each round: neither of them stands for two rounds.
#[tokio::test]
async fn a_source_that_goes_to_and_fro_builds_nothing_and_ends_nothing() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 4)]).await;
    let mut cell = Cell::of(&rig, &["n1"]).await;
    for i in 0..4 {
        cell.put("n1", &format!("s{i}"), TENANT, "k1", rig.clock.now_ms());
    }
    for round in 0..6 {
        let key = if round % 2 == 0 { "k2" } else { "k1" };
        set_resolution(&rig, "tpl", ready(key));
        let report = cell.round(&rig, &c).await;
        assert_eq!((report.created, report.killed), (0, 0), "round {round}");
    }
    // It stays: the new stock is made first, and the old is ended after two rounds.
    set_resolution(&rig, "tpl", ready("k2"));
    for _ in 0..4 {
        cell.round(&rig, &c).await;
    }
    assert_eq!((cell.held("k1"), cell.held("k2")), (0, 4));
}

/// Refills keep a busy key a little short: the controller stays out while its total moves.
#[tokio::test]
async fn a_key_whose_stock_moves_is_left_to_the_refills() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 5)]).await;
    for round in 0..10u64 {
        stock_on_node(&rig, "k1", 3 + round % 2);
        rig.hold().await;
        assert_eq!(c.round().await.unwrap().created, 0);
    }
    stock_on_node(&rig, "k1", 3);
    c.round().await.unwrap();
    assert_eq!(c.round().await.unwrap().created, 2);
}

#[tokio::test]
async fn a_profile_that_does_not_resolve_costs_its_tenant_nothing() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2), profile("p2", "other", 5)]).await;
    set_resolution(&rig, "other", ready("k1"));
    let mut cell = Cell::of(&rig, &["n1", "n2"]).await;
    for _ in 0..4 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(cell.held("k1"), 7);
    // Its source is asked about again only after a while.
    set_resolution(&rig, "other", not_ready());
    for _ in 0..9 {
        cell.round(&rig, &c).await;
    }
    cell.put("n1", "gone", TENANT, "k0", rig.clock.now_ms());
    for _ in 0..5 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(
        (cell.made, cell.killed.len()),
        (7, 0),
        "nobody's stock goes"
    );
    // Two more than everybody wants: exactly those go.
    for id in ["x1", "x2"] {
        cell.put("n2", id, TENANT, "k1", rig.clock.now_ms());
    }
    cell.round(&rig, &c).await;
    assert_eq!(cell.killed.len(), 2);
    // It resolves again: what nobody names goes after two rounds.
    set_resolution(&rig, "other", ready("k1"));
    cell.round(&rig, &c).await;
    assert_eq!(cell.held("k0"), 1);
    cell.round(&rig, &c).await;
    assert_eq!((cell.held("k0"), cell.held("k1")), (0, 7));
}

#[tokio::test]
async fn old_stock_is_renewed_once_and_the_old_one_is_what_ends() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 5)]).await;
    let mut cell = Cell::of(&rig, &["n1", "n2", "n3"]).await;
    let now = rig.clock.now_ms();
    for (node, id) in [("n1", "a1"), ("n1", "a2"), ("n2", "b1"), ("n2", "b2")] {
        cell.put(node, id, TENANT, "k1", now);
    }
    cell.put("n3", "old", TENANT, "k1", now - 3_600_000);
    for _ in 0..6 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(
        (cell.made, cell.killed.as_slice()),
        (1, &["old".to_owned()][..])
    );
    assert_eq!(rig.ctx.metrics.warm_actions_total.get(WarmAction::Trim), 1);
}

#[tokio::test]
async fn a_renewal_the_quota_refuses_waits_and_shows_no_failure() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    let mut cell = Cell::of(&rig, &["n1", "n2"]).await;
    cell.put("n1", "old", TENANT, "k1", rig.clock.now_ms() - 3_600_000);
    rig.api.state.lock().create_error = Some((InternalErrorCode::QuotaExceeded, 429));
    for _ in 0..12 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(rig.api.state.lock().creates.len(), 1, "one in the window");
    assert!(rig.store.state.lock().warm_failures.is_empty());
    rig.api.state.lock().create_error = None;
    for _ in 0..4 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(cell.killed, ["old"], "there is room again");
}

#[tokio::test]
async fn many_failures_of_one_round_are_one_step_and_a_refusal_drops_the_rest() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 32)]).await;
    let mut cell = Cell::of(&rig, &["n1"]).await;
    rig.api.state.lock().create_error = Some((InternalErrorCode::Internal, 500));
    cell.round(&rig, &c).await;
    cell.round(&rig, &c).await;
    let sent = |rig: &Rig| rig.api.state.lock().creates.len();
    assert_eq!(sent(&rig), 8, "those that ran when the first was refused");
    cell.round(&rig, &c).await;
    assert_eq!(sent(&rig), 9, "one probe after 10 s");
    cell.round(&rig, &c).await;
    assert_eq!(sent(&rig), 9, "the next one after 20 s");
    assert_eq!(rig.store.state.lock().warm_failures.len(), 1);
    // The template is repaired.
    rig.api.state.lock().create_error = None;
    for _ in 0..3 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(cell.held("k1"), 32);
    let failures = rig.store.state.lock().warm_failures.clone();
    assert_eq!(failures.len(), 2);
    assert!(
        failures[1].2.failure.is_none(),
        "and its failure is cleared"
    );
}

#[tokio::test]
async fn stock_that_somebody_else_filled_clears_the_failure() {
    let mut failed = profile("p1", "tpl", 1);
    failed.last_failure = Some(WarmFailure {
        reason: warm_failure::Reason::CreateFailed,
        ..WarmFailure::default()
    });
    let (rig, c) = rig_with(vec![failed]).await;
    stock_on_node(&rig, "k1", 1);
    for _ in 0..3 {
        c.round().await.unwrap();
    }
    let failures = rig.store.state.lock().warm_failures.clone();
    assert_eq!(failures.len(), 1, "written once");
    assert!(failures[0].2.failure.is_none());
    assert_eq!(
        rig.api.state.lock().resolves.len(),
        1,
        "it is not asked about each round"
    );
}

#[tokio::test]
async fn an_outcome_nobody_knows_is_asked_about_under_its_own_operation() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 0);
    rig.api.state.lock().create_error = Some((InternalErrorCode::CreateOutcomeAmbiguous, 503));
    for _ in 0..4 {
        c.round().await.unwrap();
    }
    let creates = rig.api.state.lock().creates.clone();
    assert_eq!(creates.len(), 2);
    assert_eq!(creates[0].operation_id, creates[1].operation_id);
    assert!(rig.store.state.lock().warm_failures.is_empty());
}

#[tokio::test]
async fn a_source_that_moved_under_a_create_is_asked_about_at_once() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 4)]).await;
    stock_on_node(&rig, "k1", 1);
    rig.api.state.lock().create_error = Some((InternalErrorCode::LifecycleConflict, 409));
    c.round().await.unwrap();
    c.round().await.unwrap();
    assert_eq!(rig.api.state.lock().creates.len(), 3);
    assert!(rig.store.state.lock().warm_failures.is_empty());
    // Full by now, so nothing else would ask.
    stock_on_node(&rig, "k1", 4);
    let before = rig.api.state.lock().resolves.len();
    c.round().await.unwrap();
    assert_eq!(rig.api.state.lock().resolves.len(), before + 1);
}

/// A create that was answered is stock until its own node reported after the answer, whatever the
/// other nodes do.
#[tokio::test]
async fn a_silent_node_does_not_keep_the_creates_of_others_pending() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    Cell::of(&rig, &["n1", "n2"]).await;
    rig.api.state.lock().makers = vec![NodeTag::parse(&tag_of(0)).unwrap()];
    // Reports of the two nodes, each so many seconds ago.
    let reports = |ago: [i64; 2]| {
        let now = rig.clock.now_ms();
        let mut views = vec![view("n1", 1, now), view("n2", 2, now)];
        for (view, ago) in views.iter_mut().zip(ago) {
            view.report_ms = Some(now - ago * 1_000);
        }
        rig.facts.state.lock().views = views;
    };
    let round = async || {
        rig.hold().await;
        c.round().await.unwrap().created
    };
    reports([0, 0]);
    round().await;
    assert_eq!(round().await, 1);
    rig.clock.advance(1_000);
    reports([5, 0]);
    round().await;
    assert_eq!(round().await, 0, "its node has not reported since");
    // The node reports: a create took it meanwhile. The other node is silent.
    rig.clock.advance(1_000);
    reports([0, 14]);
    round().await;
    assert_eq!(round().await, 1);
}

#[tokio::test]
async fn a_report_of_a_surplus_that_is_gone_ends_nothing() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 10)]).await;
    stock_on_node(&rig, "k1", 12);
    let stock = |n: usize| {
        (0..n).map(|i| WarmStockListed {
            sandbox_id: format!("s{i}"),
            node: "n1".to_owned(),
            ..WarmStockListed::default()
        })
    };
    let listed = stock(10).collect();
    rig.api.state.lock().listed.insert("k1".to_owned(), listed);
    assert_eq!(c.round().await.unwrap().killed, 0);
    let listed = stock(11).collect();
    rig.api.state.lock().listed.insert("k1".to_owned(), listed);
    assert_eq!(c.round().await.unwrap().killed, 1);
}

#[tokio::test]
async fn a_list_that_is_not_whole_ends_a_surplus_two_rounds_showed() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 3);
    let listed = (0..2).map(|i| WarmStockListed {
        sandbox_id: format!("s{i}"),
        node: "n1".to_owned(),
        ..WarmStockListed::default()
    });
    let listed = listed.collect();
    rig.api.state.lock().listed.insert("k1".to_owned(), listed);
    rig.api.state.lock().list_truncated = true;
    assert_eq!(c.round().await.unwrap().killed, 0);
    assert_eq!(c.round().await.unwrap().killed, 2);
}

#[tokio::test]
async fn stock_of_a_draining_node_is_built_elsewhere_and_then_ended() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 3)]).await;
    let mut cell = Cell::of(&rig, &["a", "b", "c"]).await;
    for i in 0..3 {
        cell.put("a", &format!("a{i}"), TENANT, "k1", rig.clock.now_ms());
    }
    cell.draining.insert("a");
    cell.round(&rig, &c).await;
    // Lifted within one round: nothing happens.
    cell.draining.clear();
    cell.round(&rig, &c).await;
    assert_eq!((cell.made, cell.killed.len()), (0, 0));
    cell.draining.insert("a");
    for _ in 0..2 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(
        (cell.made, cell.killed.len()),
        (3, 0),
        "the replacement first"
    );
    for _ in 0..3 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(cell.killed.len(), 3);
    assert!(cell.nodes["a"].is_empty());
    assert_eq!(cell.made, 3);
}

/// At its quota limit a tenant gets no replacement while the old stock counts: it is ended first.
#[tokio::test]
async fn at_the_quota_the_stock_of_a_draining_node_goes_first() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 3)]).await;
    let mut cell = Cell::of(&rig, &["a", "b"]).await;
    for i in 0..3 {
        cell.put("a", &format!("a{i}"), TENANT, "k1", rig.clock.now_ms());
    }
    cell.draining.insert("a");
    for _ in 0..12 {
        // The quota counts what is there.
        let full = cell.held("k1") >= 3;
        let refusal = full.then_some((InternalErrorCode::QuotaExceeded, 429));
        rig.api.state.lock().create_error = refusal;
        cell.round(&rig, &c).await;
        assert!(cell.held("k1") <= 3 + 3);
    }
    assert!(cell.nodes["a"].is_empty());
    assert_eq!(cell.nodes["b"].len(), 3);
}

fn live_rig() -> Rig {
    Rig::live(crate::config::Settings::default())
}

/// Tenants `t0000000` and on, with one profile each.
fn tenants(n: usize, count: u32) -> Vec<StoreWarmProfile> {
    let name = |i: usize| format!("t{i:07}");
    (0..n)
        .map(|i| profile_of(&name(i), "p", "tpl", count))
        .collect()
}

#[tokio::test(start_paused = true)]
async fn a_slow_create_holds_one_place_of_eight() {
    let mut profiles = tenants(21, 1);
    profiles[0].count = 1;
    let (rig, c) = controller_of(live_rig(), profiles).await;
    stock_on_node(&rig, "none", 0);
    c.round().await.unwrap();
    {
        let mut api = rig.api.state.lock();
        for i in 0..21 {
            let takes = if i == 0 { 60_000 } else { 100 };
            let tenant = format!("t{i:07}");
            api.creates_take
                .insert(tenant, Duration::from_millis(takes));
        }
        api.warm_calls.clear();
    }
    rig.hold().await;
    let start = tokio::time::Instant::now();
    let renewed = async {
        loop {
            tokio::time::sleep(Duration::from_secs(5)).await;
            rig.hold().await;
            stock_on_node(&rig, "none", 0);
        }
    };
    stock_on_node(&rig, "none", 0);
    let report = tokio::select! {
        report = c.round() => report.unwrap(),
        () = renewed => unreachable!(),
    };
    assert_eq!(
        (report.created, report.cut),
        (21, false),
        "while the lease is renewed"
    );
    let api = rig.api.state.lock();
    let last = api.warm_calls.iter().map(|(_, _, at)| *at - start).max();
    assert!(last.unwrap() < Duration::from_secs(1), "{last:?}");
    assert_eq!(api.in_flight[2].1, 8);
}

/// Two hundred creates of twenty tenants, each tenant's as slow as its node: no place waits for a
/// tenant whose calls are the slow ones.
#[tokio::test(start_paused = true)]
async fn a_large_fill_keeps_its_places_in_use() {
    let (rig, c) = controller_of(live_rig(), tenants(20, 10)).await;
    stock_on_node(&rig, "none", 0);
    c.round().await.unwrap();
    let mut work = Duration::ZERO;
    {
        let mut api = rig.api.state.lock();
        for i in 0..20 {
            let takes = Duration::from_millis(50 + 10 * i);
            work += takes * 10;
            api.creates_take.insert(format!("t{i:07}"), takes);
        }
    }
    rig.hold().await;
    stock_on_node(&rig, "none", 0);
    let start = tokio::time::Instant::now();
    let report = c.round().await.unwrap();
    assert_eq!((report.created, report.cut), (200, false));
    let taken = start.elapsed();
    assert!(work > taken * 7, "{work:?} of calls took {taken:?}");
}

/// The lease is not renewed: no call goes out in its last seconds, and what was sent and not
/// answered is asked about again under its operation.
#[tokio::test(start_paused = true)]
async fn a_round_ends_before_its_lease() {
    let (rig, c) = controller_of(live_rig(), vec![profile("p1", "tpl", 20)]).await;
    stock_on_node(&rig, "k1", 0);
    c.round().await.unwrap();
    let slow = Duration::from_secs(5);
    let tenant = TENANT.to_owned();
    rig.api
        .state
        .lock()
        .creates_take
        .insert(tenant.clone(), slow);
    let start = tokio::time::Instant::now();
    let report = c.round().await.unwrap();
    assert!(report.cut);
    assert_eq!(report.created, 16);
    assert!(
        start.elapsed() <= Duration::from_secs(13),
        "{:?}",
        start.elapsed()
    );
    let first: Vec<_> = rig.api.state.lock().creates.clone();
    assert_eq!(first.len(), 20);
    // Those that were answered count; the four in doubt are asked about first.
    rig.api.state.lock().creates_take.clear();
    rig.hold().await;
    stock_on_node(&rig, "k1", 0);
    c.round().await.unwrap();
    let again = rig.api.state.lock().creates[20..].to_vec();
    let of = |creates: &[WarmCreateRequest]| -> BTreeSet<_> {
        creates.iter().map(|create| create.operation_id).collect()
    };
    assert_eq!(of(&again), of(&first[16..]));
}

/// A new holder of a large cell does not get through its questions in one lease, and what it did
/// not hear of is not taken as stock nobody wants.
#[tokio::test(start_paused = true)]
async fn a_takeover_of_a_large_cell_ends_no_stock() {
    let (rig, c) = controller_of(live_rig(), tenants(2_000, 1)).await;
    let mut cell = Cell::of(&rig, &["n1", "n2"]).await;
    for i in 0..2_000 {
        let node = if i % 2 == 0 { "n1" } else { "n2" };
        cell.put(
            node,
            &format!("s{i}"),
            &format!("t{i:07}"),
            "k1",
            rig.clock.now_ms(),
        );
    }
    rig.api.state.lock().warm_calls_take = Duration::from_millis(50);
    for _ in 0..10 {
        tokio::time::sleep(Duration::from_secs(1)).await;
        rig.hold().await;
        cell.report(&rig);
        c.round().await.unwrap();
    }
    let api = rig.api.state.lock();
    assert!(api.kills.is_empty());
    assert!(api.creates.is_empty());
    assert!(api.in_flight[0].1 <= 4);
    let asked: BTreeSet<&String> = api.resolves.iter().map(|(tenant, _)| tenant).collect();
    assert_eq!(asked.len(), 2_000);
}

/// The surplus of 500 tenants does not hold back the one whose stock is empty.
#[tokio::test(start_paused = true)]
async fn an_empty_stock_does_not_wait_for_the_surplus_of_others() {
    let mut profiles = tenants(500, 1);
    profiles.push(profile_of("z0000000", "p", "tpl", 1));
    let mut settings = crate::config::Settings::default();
    settings.warm.resolve_spread = Duration::ZERO;
    let (rig, c) = controller_of(Rig::live(settings), profiles).await;
    let mut cell = Cell::of(&rig, &["n1"]).await;
    let round = async |cell: &mut Cell| {
        rig.hold().await;
        cell.report(&rig);
        let start = tokio::time::Instant::now();
        c.round().await.unwrap();
        start
    };
    round(&mut cell).await;
    for i in 0..500 {
        for n in 0..2 {
            cell.put(
                "n1",
                &format!("s{i}-{n}"),
                &format!("t{i:07}"),
                "k1",
                rig.clock.now_ms(),
            );
        }
    }
    {
        let mut api = rig.api.state.lock();
        api.warm_calls_take = Duration::from_millis(50);
        api.warm_calls.clear();
    }
    let start = round(&mut cell).await;
    let api = rig.api.state.lock();
    let first = |what: &str| {
        let of = api.warm_calls.iter().find(|(call, _, _)| *call == what);
        of.map(|(_, _, at)| *at - start)
    };
    let resolved = Duration::from_millis(50 * 501 / 4 + 50);
    assert!(first("create").unwrap() < resolved + Duration::from_secs(1));
    assert!(api.in_flight[1].1 <= 2 && api.in_flight[2].1 <= 8);
}

/// The questions of one tenant go to one server, and to another in a later round.
#[tokio::test]
async fn a_tenants_questions_go_to_one_server_a_round() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1), profile("p2", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 0);
    c.round().await.unwrap();
    c.round().await.unwrap();
    let pins: Vec<u64> = (rig.api.state.lock().resolves.iter())
        .map(|(_, pin)| *pin)
        .collect();
    assert_eq!(pins[0], pins[1]);
    assert_eq!(pins[2], pins[3]);
    assert_eq!(pins[2], pins[0].wrapping_add(1));
}

/// The cost of a plan is the sum of what the nodes report and the profiles want, not their
/// product: a product takes over a minute here.
#[tokio::test]
async fn a_large_cell_is_planned_in_a_moment() {
    let names = |i: usize| format!("t{:07}", i / 4);
    let profiles: Vec<_> = (0..2_000)
        .map(|i| profile_of(&names(i), &format!("p{i}"), &format!("tpl{i}"), 5))
        .collect();
    let (rig, c) = rig_with(profiles.clone()).await;
    let now = rig.clock.now_ms();
    let mut views: Vec<_> = (0..1_000)
        .map(|i| view(&format!("n{i:04}"), i, now))
        .collect();
    let mut state = WarmState::default();
    for (i, profile) in profiles.iter().enumerate() {
        let key = format!("a-key-as-long-as-a-digest-is-in-its-text-form-{i:020}");
        let answer = Ok(ready(&key));
        state.sources.answered(profile, answer, Duration::ZERO);
        for n in 0..5 {
            let held = holding(&profile.tenant_id, &key, 1, 0, Some(10));
            Arc::make_mut(&mut views[(i * 7 + n) % 1_000].warm).push(held);
        }
    }
    let own: Vec<_> = profiles.iter().collect();
    let mut tenants = Tenants::new();
    for (at, profile) in own.iter().copied().enumerate() {
        tenants
            .entry(&profile.tenant_id)
            .or_default()
            .push((at, profile));
    }
    let mut spent = Vec::new();
    for _ in 0..5 {
        let started = std::time::Instant::now();
        let mut calls = c.plan(1, &own, &tenants, &views, &mut state);
        spent.push(started.elapsed());
        assert!(
            calls.take(&mut state.turns).is_none(),
            "every stock is full"
        );
    }
    spent.sort();
    println!("a plan of 1,000 nodes, 2,000 profiles and 10,000 sandboxes: {spent:?}");
    assert!(spent[2] < Duration::from_secs(1), "{spent:?}");
    assert_eq!(rig.ctx.metrics.warm_blind.get(()), 0);
}

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use agentrun_identity::NodeTag;
use agentrun_internal_api::models::{
    BootStart, InternalErrorCode, StoreWarmFailureRecord, TenantPolicy, WarmFailure,
    WarmResolution, WarmResolutionState, WarmSource, WarmStockListed, warm_failure,
};

use super::*;
use crate::clock::Clock;
use crate::error::CallError;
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

/// The oldest sandbox of the node's first key is `secs` old.
fn set_age(rig: &Rig, secs: u64) {
    let mut state = rig.facts.state.lock();
    Arc::make_mut(&mut state.views[0].warm)[0].oldest_ready_age_secs = Some(secs);
}

/// The profiles are these from now on.
fn set_profiles(rig: &Rig, c: &WarmController<Fake>, profiles: Vec<StoreWarmProfile>) {
    let mut store = rig.store.state.lock();
    store.policy.warm_profiles = profiles;
    c.policies.set(store.policy.clone());
}

/// What a node reports of one key: the node, the tenant, the key, how many are ready and how many
/// it builds.
type Holding<'a> = (&'a str, &'a str, &'a str, u64, u64);

/// Each node named reports its stock now, the ready ones 10 s old.
fn report(rig: &Rig, holdings: &[Holding<'_>]) {
    let now = rig.clock.now_ms();
    let mut nodes: BTreeMap<&str, Vec<_>> = BTreeMap::new();
    for (node, tenant, key, ready, creating) in holdings {
        let age = (*ready > 0).then_some(10);
        let held = holding(tenant, key, *ready, *creating, age);
        nodes.entry(node).or_default().push(held);
    }
    let views = nodes.into_iter().zip(1..).map(|((node, held), at)| {
        let mut view = view(node, at, now);
        view.warm = Arc::new(held);
        view
    });
    rig.facts.state.lock().views = views.collect();
}

/// The list of a key names these, all of them ready on `n1`, the first the youngest.
fn list(rig: &Rig, key: &str, ids: &[&str]) {
    let listed = ids.iter().zip(1..).map(|(id, age)| WarmStockListed {
        sandbox_id: (*id).to_owned(),
        node: "n1".to_owned(),
        ready_age_secs: age,
        held_for_offer: false,
    });
    let listed = listed.collect();
    rig.api.state.lock().listed.insert(key.to_owned(), listed);
}

/// The creates of a round, each by its tenant and its key.
async fn created(rig: &Rig, c: &WarmController<Fake>) -> Vec<(String, String)> {
    rig.hold().await;
    let before = rig.api.state.lock().creates.len();
    c.round().await.unwrap();
    let creates = rig.api.state.lock().creates[before..].to_vec();
    let mut of: Vec<_> = creates.into_iter().map(|r| (r.tenant_id, r.key)).collect();
    of.sort();
    of
}

/// The failures that were written, each by its reason and what it says; none for one cleared.
fn written(rig: &Rig) -> Vec<Option<(warm_failure::Reason, String)>> {
    let failures = rig.store.state.lock().warm_failures.clone();
    let shown = |record: StoreWarmFailureRecord| record.failure.map(|f| (f.reason, f.message));
    failures.into_iter().map(|f| shown(f.2)).collect()
}

/// A cell whose nodes keep what the controller makes and end what it kills, and report it before
/// each round.
#[derive(Default)]
struct Cell {
    /// How long a node builds a sandbox before it is ready.
    build_ms: i64,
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

    /// How many of a key are ready at `now_ms`.
    fn ready(&self, key: &str, now_ms: i64) -> u64 {
        let of_key = self.nodes.values().flatten().filter(|s| s.2 == key);
        of_key.filter(|s| s.3 <= now_ms).count() as u64
    }

    /// Takes what the controller did since the last report, and reports.
    fn report(&mut self, rig: &Rig) {
        let now = rig.clock.now_ms();
        let mut api = rig.api.state.lock();
        for (id, tenant, key) in &api.made[self.made..] {
            let tag = SandboxId::parse(id).unwrap().tag();
            let maker = (0..).find(|at| tag_of(*at) == tag.as_str()).unwrap();
            let stock = self.nodes.values_mut().nth(maker).unwrap();
            let ready_ms = now + self.build_ms;
            stock.push((id.clone(), tenant.clone(), key.clone(), ready_ms));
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
            // By tenant and key: how many are ready, how many it builds, and the oldest age.
            let mut holdings: BTreeMap<_, (u64, u64, Option<u64>)> = BTreeMap::new();
            for (id, tenant, key, ready_ms) in stock {
                let held = holdings.entry((tenant, key)).or_default();
                let Ok(age) = u64::try_from((now - ready_ms).div_euclid(1_000)) else {
                    held.1 += 1;
                    continue;
                };
                *held = (held.0 + 1, held.1, held.2.max(Some(age)));
                let listed = WarmStockListed {
                    sandbox_id: id.clone(),
                    node: (*node).to_owned(),
                    ready_age_secs: age,
                    held_for_offer: self.held_for_offer.contains(id),
                };
                api.listed.entry(key.clone()).or_default().push(listed);
            }
            let holdings = holdings.iter();
            let holdings =
                holdings.map(|((t, k), (n, building, age))| holding(t, k, *n, *building, *age));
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
    let p = profile("p1", "tpl", 3);
    let (rig, c) = rig_with(vec![p.clone()]).await;
    stock_on_node(&rig, "k1", 0);
    assert_eq!(c.round().await.unwrap().created, 0);
    assert_eq!(c.round().await.unwrap().created, 3);
    {
        let api = rig.api.state.lock();
        let operations = api.creates.iter().map(|create| create.operation_id);
        assert_eq!(operations.collect::<BTreeSet<_>>().len(), 3);
        for create in &api.creates {
            assert_eq!((create.key.as_str(), &create.source), ("k1", &p.source));
            assert_eq!(create.tenant_id, TENANT);
        }
        assert_eq!((api.lists, api.kills.len()), (0, 0));
    }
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

#[tokio::test]
async fn a_shortfall_that_closes_between_two_rounds_is_not_filled() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    for (ready, creates) in [(1, 0), (2, 0), (1, 0), (1, 1)] {
        stock_on_node(&rig, "k1", ready);
        assert_eq!(c.round().await.unwrap().created, creates);
    }
}

#[tokio::test]
async fn what_the_nodes_that_speak_hold_or_build_is_no_shortfall() {
    let of = |node, ready, creating| (node, TENANT, "k1", ready, creating);
    let cases = [
        (3, [of("n1", 1, 1), of("n2", 1, 0)], None, 0),
        (4, [of("n1", 1, 0), of("n2", 0, 1)], None, 2),
        (2, [of("n1", 1, 0), of("n2", 1, 0)], None, 0),
        (2, [of("n1", 1, 0), of("n2", 1, 0)], Some(60_000), 1),
    ];
    for (count, holdings, silent_ms, creates) in cases {
        let (rig, c) = rig_with(vec![profile("p1", "tpl", count)]).await;
        report(&rig, &holdings);
        if let Some(silent_ms) = silent_ms {
            let silent = &mut rig.facts.state.lock().views[1];
            silent.last_frame_ms = Some(rig.clock.now_ms() - silent_ms);
        }
        assert_eq!(c.round().await.unwrap().created, 0);
        assert_eq!(c.round().await.unwrap().created, creates, "{holdings:?}");
    }
}

#[tokio::test]
async fn one_key_text_of_two_tenants_is_two_stocks() {
    let other = "tenant02";
    let profiles = vec![
        profile("p1", "tpl", 2),
        profile("p2", "second", 2),
        profile_of(other, "p1", "tpl", 2),
    ];
    let (rig, c) = rig_with(profiles).await;
    set_resolution(&rig, "second", ready("k2"));
    report(
        &rig,
        &[("n1", TENANT, "k1", 2, 0), ("n1", TENANT, "k2", 1, 0)],
    );
    assert!(created(&rig, &c).await.is_empty());
    let of = |tenant: &str, key: &str| (tenant.to_owned(), key.to_owned());
    let creates = created(&rig, &c).await;
    assert_eq!(
        creates,
        [of(TENANT, "k2"), of(other, "k1"), of(other, "k1")]
    );
}

#[tokio::test]
async fn the_bound_of_one_profile_s_creates_leaves_another_tenant_whole() {
    let mut settings = crate::config::Settings::default();
    settings.warm.resolve_spread = Duration::ZERO;
    settings.warm.max_creates_per_profile = 3;
    let profiles = vec![
        profile("p1", "tpl", 10),
        profile_of("tenant02", "p1", "tpl", 2),
    ];
    let (rig, c) = controller_of(Rig::with(settings), profiles).await;
    stock_on_node(&rig, "none", 0);
    created(&rig, &c).await;
    let creates = created(&rig, &c).await;
    let of = |tenant: &str| creates.iter().filter(|(t, _)| t == tenant).count();
    assert_eq!((of(TENANT), of("tenant02")), (3, 2));
}

#[tokio::test]
async fn a_round_plans_every_tenant_however_many_there_are() {
    let (rig, c) = rig_with(tenants(1_000, 2)).await;
    stock_on_node(&rig, "none", 0);
    let report = c.round().await.unwrap();
    assert_eq!((report.resolved, report.created), (1_000, 0));
    let report = c.round().await.unwrap();
    assert_eq!((report.created, report.cut), (2_000, false));
    let api = rig.api.state.lock();
    let served: BTreeSet<_> = api.creates.iter().map(|r| &r.tenant_id).collect();
    assert_eq!(served.len(), 1_000);
}

#[tokio::test]
async fn a_source_is_asked_about_only_for_a_profile_that_wants_stock() {
    let profiles = vec![
        profile("p1", "tpl", 2),
        profile_of("tenant02", "p1", "tpl", 0),
        profile_of("tenant03", "p1", "tpl", 2),
    ];
    let (rig, c) = rig_with(profiles).await;
    rig.store.state.lock().policy.policies = vec![TenantPolicy {
        tenant_id: "tenant03".to_owned(),
        revoked: true,
        ..TenantPolicy::default()
    }];
    stock_on_node(&rig, "none", 0);
    c.round().await.unwrap();
    let resolves = rig.api.state.lock().resolves.clone();
    let asked: Vec<_> = resolves.iter().map(|(tenant, _)| tenant.as_str()).collect();
    assert_eq!(asked, [TENANT]);
}

#[tokio::test]
async fn a_source_that_moved_is_filled_as_its_old_stock_is_retired() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    let holdings = [("n1", TENANT, "old", 2, 0), ("n1", TENANT, "k1", 0, 1)];
    report(&rig, &holdings);
    list(&rig, "old", &["o1", "o2"]);
    assert_eq!(c.round().await.unwrap().created, 0);
    assert_eq!(rig.api.state.lock().lists, 0);
    let report = c.round().await.unwrap();
    assert_eq!((report.created, report.killed), (1, 2));
    let api = rig.api.state.lock();
    assert_eq!((api.lists, api.creates[0].key.as_str()), (1, "k1"));
    assert_eq!(api.kills[0].sandbox_ids, ["o2", "o1"]);
}

/// Two rounds in a row have to show that nobody wants a key: one that could not tell is none.
#[tokio::test]
async fn a_round_that_cannot_judge_a_key_starts_its_wait_again() {
    for is_out_of_view in [true, false] {
        let mut settings = crate::config::Settings::default();
        settings.warm.resolve_ttl = Duration::ZERO;
        let profiles = vec![profile("p1", "tpl", 1), profile("p2", "other", 1)];
        let (rig, c) = controller_of(Rig::with(settings), profiles).await;
        let kept = [("n1", TENANT, "k1", 1, 0), ("n1", TENANT, "k2", 1, 0)];
        let with_old = [&kept[..], &[("n2", TENANT, "old", 1, 0)]].concat();
        list(&rig, "old", &["o1"]);
        set_resolution(&rig, "other", ready("k2"));
        let round = async |is_judged: bool| {
            let is_seen = is_judged || !is_out_of_view;
            report(&rig, if is_seen { &with_old } else { &kept });
            let is_named = is_judged || is_out_of_view;
            let other = if is_named { ready("k2") } else { not_ready() };
            set_resolution(&rig, "other", other);
            c.round().await.unwrap().killed
        };
        for (is_judged, killed) in [(true, 0), (false, 0), (true, 0), (true, 1)] {
            assert_eq!(round(is_judged).await, killed, "{is_out_of_view}");
        }
    }
}

#[tokio::test]
async fn a_count_of_zero_gives_the_stock_back() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    stock_on_node(&rig, "k1", 2);
    list(&rig, "k1", &["s1", "s2"]);
    c.round().await.unwrap();
    set_profiles(&rig, &c, vec![profile("p1", "tpl", 0)]);
    c.round().await.unwrap();
    assert_eq!(c.round().await.unwrap().killed, 2);
    let api = rig.api.state.lock();
    assert_eq!(api.kills.len(), 1);
    assert_eq!(api.kills[0].sandbox_ids, ["s2", "s1"]);
    assert!(api.creates.is_empty());
    assert_eq!(api.resolves.len(), 1, "it asks for no stock");
}

#[tokio::test]
async fn nothing_of_a_tenant_is_retired_while_one_of_its_sources_names_no_key() {
    let refusals = [
        None,
        Some(WarmResolutionState::SnapshotNotReady),
        Some(WarmResolutionState::TemplateUnavailable),
    ];
    for refusal in refusals {
        let profiles = vec![profile("p1", "tpl", 1), profile("p2", "other", 1)];
        let (rig, c) = rig_with(profiles).await;
        if let Some(state) = refusal {
            let resolution = WarmResolution {
                state,
                ..not_ready()
            };
            set_resolution(&rig, "other", resolution);
        }
        report(&rig, &[("n1", TENANT, "k2", 1, 0)]);
        list(&rig, "k2", &["s1"]);
        for _ in 0..3 {
            c.round().await.unwrap();
        }
        let api = rig.api.state.lock();
        assert_eq!((api.lists, api.kills.len()), (0, 0), "{refusal:?}");
        let keys: Vec<_> = api.creates.iter().map(|r| r.key.as_str()).collect();
        assert_eq!(keys, ["k1"], "the other source is filled");
        assert_eq!(written(&rig).len(), usize::from(refusal.is_some()));
    }
}

#[tokio::test]
async fn every_key_nobody_wants_is_retired_in_one_round() {
    let (rig, c) = rig_with(Vec::new()).await;
    let keys: Vec<_> = (0..40).map(|i| format!("old{i:02}")).collect();
    let holdings: Vec<_> = (keys.iter())
        .map(|key| ("n1", TENANT, key.as_str(), 1, 0))
        .collect();
    report(&rig, &holdings);
    for key in &keys {
        list(&rig, key, &[&format!("of-{key}")]);
    }
    assert_eq!(c.round().await.unwrap().killed, 0);
    assert_eq!(rig.api.state.lock().lists, 0);
    assert_eq!(c.round().await.unwrap().killed, 40);
    assert_eq!(rig.api.state.lock().lists, 40);
}

#[tokio::test]
async fn a_large_surplus_is_named_sixty_four_at_a_time() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 151);
    let ids: Vec<_> = (0..151).map(|i| format!("s{i:03}")).collect();
    let ids: Vec<_> = ids.iter().map(String::as_str).collect();
    list(&rig, "k1", &ids);
    assert_eq!(c.round().await.unwrap().killed, 150);
    let api = rig.api.state.lock();
    let mut named: Vec<_> = api.kills.iter().map(|k| k.sandbox_ids.len()).collect();
    named.sort();
    assert_eq!(named, [22, 64, 64]);
}

/// The nodes take several rounds to build one, and the controller's holder changes meanwhile.
#[tokio::test]
async fn a_key_that_is_renewed_never_has_less_than_its_count_ready() {
    for count in [1, 2] {
        let (rig, mut c) = rig_with(vec![profile("p1", "tpl", count)]).await;
        let mut cell = Cell::of(&rig, &["n1", "n2"]).await;
        cell.build_ms = 35_000;
        let old = ["old1", "old2"];
        let old = &old[..count as usize];
        for id in old {
            cell.put("n1", id, TENANT, "k1", rig.clock.now_ms() - 3_600_000);
        }
        for round in 0..40 {
            let is_built = cell.ready("k1", rig.clock.now_ms() + 10_000) > u64::from(count);
            let lists = rig.api.state.lock().lists;
            cell.round(&rig, &c).await;
            assert!(is_built || rig.api.state.lock().lists == lists, "{round}");
            if round == 1 {
                let policies = Arc::clone(&c.policies);
                c = WarmController::new(Arc::clone(&rig.ctx), policies, ProcessEpoch::new_v7());
            }
            let ready = cell.ready("k1", rig.clock.now_ms());
            assert!(ready >= u64::from(count), "round {round} of {count}");
        }
        assert_eq!(cell.killed, old, "each once, and no replacement");
        assert_eq!(cell.made, old.len());
    }
}

#[tokio::test]
async fn a_key_is_not_renewed_while_a_create_of_it_is_in_doubt() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    rig.api.state.lock().create_unknown = true;
    stock_on_node(&rig, "k1", 1);
    for _ in 0..2 {
        c.round().await.unwrap();
    }
    let sent = |rig: &Rig| rig.api.state.lock().creates.clone();
    let in_doubt = sent(&rig)[0].operation_id;
    rig.api.state.lock().create_unknown = false;
    let window = rig.ctx.settings.warm.replay_window;
    let rounds = window.as_secs() / 10;
    for round in 1..=rounds {
        rig.clock.advance(10_000);
        rig.hold().await;
        stock_on_node(&rig, "k1", 2);
        set_age(&rig, 3_600);
        c.round().await.unwrap();
        let creates = if round < rounds { 1 } else { 2 };
        assert_eq!(sent(&rig).len(), creates, "round {round} of {rounds}");
    }
    assert_ne!(sent(&rig)[1].operation_id, in_doubt);
    let actions = &rig.ctx.metrics.warm_actions_total;
    assert_eq!(actions.get(WarmAction::Renewal), 1);
}

#[tokio::test]
async fn a_renewed_key_is_left_alone_until_its_new_oldest_is_old() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 3)]).await;
    let mut cell = Cell::of(&rig, &["n1", "n2"]).await;
    let now = rig.clock.now_ms();
    cell.put("n1", "a", TENANT, "k1", now - 100_000);
    cell.put("n1", "b", TENANT, "k1", now - 100_000);
    cell.put("n2", "old", TENANT, "k1", now - 3_600_000);
    // The two others are 3,590 s old at the last of these rounds.
    for _ in 0..349 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(
        (cell.made, cell.killed.as_slice()),
        (1, &["old".to_owned()][..])
    );
    for _ in 0..8 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(cell.made, 3);
    cell.killed.sort();
    assert_eq!(cell.killed, ["a", "b", "old"]);
}

#[tokio::test]
async fn a_source_that_names_no_key_says_why_once() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    stock_on_node(&rig, "k1", 0);
    set_resolution(&rig, "tpl", not_ready());
    for _ in 0..5 {
        c.round().await.unwrap();
    }
    let reason = warm_failure::Reason::SnapshotNotReady;
    let first = Some((reason, "not yet".to_owned()));
    assert_eq!(written(&rig), std::slice::from_ref(&first));
    let mut other = not_ready();
    other.message = "it could not be built".to_owned();
    set_resolution(&rig, "tpl", other);
    for _ in 0..3 {
        c.round().await.unwrap();
    }
    let second = Some((reason, "it could not be built".to_owned()));
    assert_eq!(written(&rig), [first, second]);
    assert!(rig.api.state.lock().creates.is_empty());
}

#[tokio::test]
async fn a_source_nobody_answers_for_leaves_the_failure_as_it_is() {
    let mut failed = profile("p1", "tpl", 1);
    failed.last_failure = Some(WarmFailure {
        reason: warm_failure::Reason::TemplateUnavailable,
        message: "it is gone".to_owned(),
        at: 1,
    });
    let (rig, c) = rig_with(vec![failed]).await;
    rig.api.state.lock().resolutions.clear();
    stock_on_node(&rig, "k1", 1);
    for _ in 0..3 {
        c.round().await.unwrap();
    }
    assert_eq!(rig.api.state.lock().resolves.len(), 3);
    assert!(written(&rig).is_empty());
}

#[tokio::test]
async fn what_is_remembered_of_a_key_ends_with_it() {
    // The tenant's other profile stays, and its stock is full.
    let with = |profiles: &[StoreWarmProfile]| [&[profile("p0", "other", 1)], profiles].concat();
    let (rig, c) = rig_with(with(&[profile("p1", "tpl", 1)])).await;
    set_resolution(&rig, "other", ready("k0"));
    let mut cell = Cell::of(&rig, &["n1"]).await;
    cell.put("n1", "s0", TENANT, "k0", rig.clock.now_ms());
    let fails = Some((InternalErrorCode::Internal, 500));
    let sent = |rig: &Rig| rig.api.state.lock().creates.len();
    for _ in 0..2 {
        cell.round(&rig, &c).await;
    }
    assert_eq!((cell.made, cell.killed.len()), (1, 0));
    rig.api.state.lock().create_error = fails;
    set_profiles(&rig, &c, with(&[profile("p1", "tpl", 2)]));
    for _ in 0..8 {
        cell.round(&rig, &c).await;
    }
    let before = sent(&rig);
    cell.round(&rig, &c).await;
    assert_eq!(sent(&rig), before, "it waits");
    // Its last profile goes, and the stock after it.
    set_profiles(&rig, &c, with(&[]));
    for _ in 0..12 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(cell.held("k1"), 0);
    {
        let mut state = c.state.lock().await;
        let fence = rig.ctx.tenure.current().unwrap().fence;
        let (state, _) = state.under(fence);
        assert!(state.keys.is_empty(), "{:?}", state.keys);
        assert!(state.recent.is_empty(), "past the replay window");
    }
    rig.api.state.lock().create_error = None;
    set_profiles(&rig, &c, with(&[profile("p2", "tpl", 1)]));
    for _ in 0..2 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(cell.held("k1"), 1, "a new profile starts with no wait");
}

/// A cell of two nodes of which `n1` makes every sandbox, with a round that sees the reports as
/// they are.
async fn made_on_n1(count: u32) -> (Rig, WarmController<Fake>) {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", count)]).await;
    Cell::of(&rig, &["n1", "n2"]).await;
    rig.api.state.lock().makers = vec![NodeTag::parse(&tag_of(0)).unwrap()];
    (rig, c)
}

#[tokio::test]
async fn a_sandbox_that_its_node_builds_is_counted_once() {
    let (rig, c) = made_on_n1(3).await;
    report(
        &rig,
        &[("n1", TENANT, "k1", 0, 0), ("n2", TENANT, "k1", 1, 0)],
    );
    c.round().await.unwrap();
    assert_eq!(c.round().await.unwrap().created, 2);
    // Its node showed the two before they were answered, and has not reported since.
    let before = rig.clock.now_ms() - 1_000;
    rig.clock.advance(1_000);
    let rounds = [(1, 0), (0, 0), (0, 1)];
    for (ready, creates) in rounds {
        report(
            &rig,
            &[("n1", TENANT, "k1", 0, 2), ("n2", TENANT, "k1", ready, 0)],
        );
        rig.facts.state.lock().views[0].report_ms = Some(before);
        assert_eq!(c.round().await.unwrap().created, creates);
    }
}

#[tokio::test]
async fn a_sandbox_of_a_node_nobody_knows_counts_for_the_replay_window() {
    let (rig, c) = made_on_n1(1).await;
    rig.api.state.lock().makers.clear();
    stock_on_node(&rig, "k1", 0);
    c.round().await.unwrap();
    assert_eq!(c.round().await.unwrap().created, 1);
    let window = rig.ctx.settings.warm.replay_window.as_secs();
    let mut created = Vec::new();
    for _ in 0..window / 10 + 1 {
        rig.clock.advance(10_000);
        rig.hold().await;
        stock_on_node(&rig, "k1", 0);
        created.push(c.round().await.unwrap().created);
    }
    let last = created.pop();
    assert!(created.iter().all(|created| *created == 0), "{created:?}");
    assert_eq!(last, Some(1), "two rounds saw it short");
}

#[tokio::test]
async fn no_two_creates_have_one_operation() {
    let profiles = vec![
        profile("p1", "tpl", 3),
        profile_of("tenant02", "p1", "tpl", 3),
    ];
    let (rig, c) = rig_with(profiles).await;
    Cell::of(&rig, &["n1"]).await;
    rig.api.state.lock().makers = vec![NodeTag::parse(&tag_of(0)).unwrap()];
    let mut sending = 0;
    while sending < 6 {
        // Whatever was made is taken before the node reports.
        rig.clock.advance(1_000);
        rig.hold().await;
        stock_on_node(&rig, "k1", 0);
        let created = c.round().await.unwrap().created;
        assert!(created == 0 || created == 6);
        sending += usize::from(created == 6);
    }
    let creates = rig.api.state.lock().creates.clone();
    let operations: BTreeSet<_> = creates.iter().map(|r| r.operation_id).collect();
    assert_eq!((creates.len(), operations.len()), (36, 36));
}

#[tokio::test]
async fn a_create_in_doubt_that_is_answered_is_stock_and_is_not_sent_again() {
    let (rig, c) = made_on_n1(1).await;
    let unknown = VecDeque::from([Err(crate::testkit::unanswered())]);
    let answers = [("k1".to_owned(), unknown)];
    rig.api.state.lock().create_answers = answers.into_iter().collect();
    let round = async || {
        rig.hold().await;
        c.round().await.unwrap().created
    };
    stock_on_node(&rig, "k1", 0);
    for created in [0, 0, 0, 1, 0, 0] {
        assert_eq!(round().await, created);
    }
    // Its node reports, and somebody took it: the next one is another.
    rig.clock.advance(1_000);
    stock_on_node(&rig, "k1", 0);
    for created in [0, 1, 0] {
        assert_eq!(round().await, created);
    }
    let creates = rig.api.state.lock().creates.clone();
    assert_eq!(creates.len(), 3);
    assert_eq!(creates[0], creates[1], "asked about as it was sent");
    assert_ne!(creates[2].operation_id, creates[1].operation_id);
}

#[tokio::test]
async fn a_create_in_doubt_is_not_asked_about_once_its_profile_or_its_key_is_gone() {
    for is_removed in [true, false] {
        let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
        rig.api.state.lock().create_unknown = true;
        stock_on_node(&rig, "k1", 0);
        for _ in 0..2 {
            c.round().await.unwrap();
        }
        let first = rig.api.state.lock().creates[0].clone();
        rig.api.state.lock().create_unknown = false;
        if is_removed {
            set_profiles(&rig, &c, Vec::new());
        } else {
            set_resolution(&rig, "tpl", ready("k2"));
        }
        for _ in 0..4 {
            c.round().await.unwrap();
        }
        let creates = rig.api.state.lock().creates[1..].to_vec();
        assert_eq!(creates.len(), usize::from(!is_removed));
        for create in creates {
            assert_eq!(create.key, "k2");
            assert_ne!(create.operation_id, first.operation_id);
        }
    }
}

/// A controller of one profile whose creates go out one after the other, the first of them
/// answered by `answers`.
async fn one_at_a_time(
    count: u32,
    answers: Vec<CallResult<WarmCreated>>,
) -> (Rig, WarmController<Fake>) {
    let mut settings = crate::config::Settings::default();
    settings.warm.resolve_spread = Duration::ZERO;
    settings.warm.max_in_flight = 1;
    settings.warm.max_lists_in_flight = 1;
    let rig = Rig::with(settings);
    let answers = [("k1".to_owned(), answers.into())];
    rig.api.state.lock().create_answers = answers.into_iter().collect();
    let (rig, c) = controller_of(rig, vec![profile("p1", "tpl", count)]).await;
    stock_on_node(&rig, "k1", 0);
    (rig, c)
}

#[tokio::test]
async fn a_guest_that_does_not_become_ready_ends_the_creates_of_its_key() {
    let said = "the guest is not ready: no module named app";
    let not_ready = CallError::refused("create", 503, InternalErrorCode::WarmNotReady, said);
    let (rig, c) = one_at_a_time(4, vec![Err(not_ready)]).await;
    for _ in 0..2 {
        c.round().await.unwrap();
    }
    let sent = |rig: &Rig| rig.api.state.lock().creates.len();
    assert_eq!(sent(&rig), 1, "the three others would fare no better");
    let shown = (warm_failure::Reason::NotReady, said.to_owned());
    assert_eq!(written(&rig), [Some(shown)]);
    let moves = rig
        .ctx
        .metrics
        .warm_actions_total
        .get(WarmAction::SourceMove);
    assert_eq!(moves, 0);
    rig.clock.advance(9_000);
    stock_on_node(&rig, "k1", 0);
    c.round().await.unwrap();
    assert_eq!(sent(&rig), 1, "within its first 10 s");
    rig.clock.advance(1_000);
    c.round().await.unwrap();
    assert_eq!(sent(&rig), 2);
}

#[tokio::test]
async fn a_used_up_quota_ends_the_creates_of_its_profile() {
    let made = WarmCreated {
        sandbox_id: "w1".to_owned(),
    };
    let full = || crate::testkit::refused(InternalErrorCode::QuotaExceeded, 429);
    let (rig, c) = one_at_a_time(4, vec![Ok(made), Err(full()), Err(full())]).await;
    c.round().await.unwrap();
    assert_eq!(c.round().await.unwrap().created, 1);
    assert_eq!(rig.api.state.lock().creates.len(), 2, "two were not sent");
    assert!(written(&rig).is_empty(), "a round that made one shows none");
    for _ in 0..2 {
        c.round().await.unwrap();
    }
    assert_eq!(rig.api.state.lock().creates.len(), 3);
    let reasons: Vec<_> = written(&rig).into_iter().map(|f| f.unwrap().0).collect();
    assert_eq!(reasons, [warm_failure::Reason::QuotaExhausted]);
}

#[tokio::test]
async fn a_lifetime_of_zero_asks_in_every_round() {
    let mut settings = crate::config::Settings::default();
    settings.warm.resolve_spread = Duration::ZERO;
    settings.warm.resolve_ttl = Duration::ZERO;
    let (rig, c) = controller_of(Rig::with(settings), vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 1);
    for rounds in 1..=3 {
        c.round().await.unwrap();
        assert_eq!(rig.api.state.lock().resolves.len(), rounds);
    }
}

#[tokio::test]
async fn a_round_that_goes_by_memory_judges_every_key() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    let mut cell = Cell::of(&rig, &["n1"]).await;
    let now = rig.clock.now_ms();
    // The first round finds it 5 s from its renewal, and the second past it.
    cell.put("n1", "aged", TENANT, "k1", now - 3_585_000);
    cell.put("n1", "young", TENANT, "k1", now);
    cell.put("n1", "unnamed", TENANT, "old", now);
    let report = cell.round(&rig, &c).await;
    assert_eq!((report.resolved, report.created, report.killed), (1, 0, 0));
    let report = cell.round(&rig, &c).await;
    assert_eq!((report.resolved, report.created, report.killed), (0, 1, 1));
    assert_eq!(cell.killed, ["unnamed"]);
    let actions = &rig.ctx.metrics.warm_actions_total;
    assert_eq!(actions.get(WarmAction::Renewal), 1, "nothing was short");
}

#[tokio::test]
async fn a_take_right_after_the_first_fill_is_left_to_its_refill() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    let mut cell = Cell::of(&rig, &["n1"]).await;
    cell.round(&rig, &c).await;
    assert_eq!(cell.round(&rig, &c).await.created, 2);
    // A create takes one at once, and the server that served it has another built.
    cell.nodes.get_mut("n1").unwrap().pop();
    assert_eq!(cell.round(&rig, &c).await.created, 0);
    let ready_ms = rig.clock.now_ms() + 15_000;
    cell.put("n1", "refill", TENANT, "k1", ready_ms);
    for _ in 0..3 {
        let report = cell.round(&rig, &c).await;
        assert_eq!((report.created, report.killed), (0, 0));
    }
    assert_eq!(cell.held("k1"), 2);
}

#[tokio::test]
async fn a_renewal_is_a_create_like_any_other() {
    let p = profile("p1", "tpl", 1);
    let (rig, c) = rig_with(vec![p.clone()]).await;
    stock_on_node(&rig, "k1", 1);
    set_age(&rig, 3_601);
    c.round().await.unwrap();
    let api = rig.api.state.lock();
    assert_eq!(api.creates.len(), 1);
    let sent = (api.creates[0].key.as_str(), &api.creates[0].source);
    assert_eq!(sent, ("k1", &p.source));
    assert_eq!((api.lists, api.kills.len()), (0, 0));
    let actions = &rig.ctx.metrics.warm_actions_total;
    let count = |action| actions.get(action);
    assert_eq!(
        (count(WarmAction::Renewal), count(WarmAction::Create)),
        (1, 0)
    );
}

#[tokio::test]
async fn a_round_over_full_stock_asks_nobody() {
    let profiles = vec![
        profile("p1", "tpl", 2),
        profile_of("tenant02", "p1", "tpl", 1),
    ];
    let (rig, c) = rig_with(profiles).await;
    let holdings = [("n1", TENANT, "k1", 2, 0), ("n1", "tenant02", "k1", 1, 0)];
    report(&rig, &holdings);
    c.round().await.unwrap();
    let asked = |rig: &Rig| {
        let api = rig.api.state.lock();
        (
            api.resolves.len(),
            api.creates.len(),
            api.lists,
            api.kills.len(),
        )
    };
    assert_eq!(asked(&rig), (2, 0, 0, 0));
    for _ in 0..3 {
        c.round().await.unwrap();
    }
    assert_eq!(asked(&rig), (2, 0, 0, 0));
    assert!(written(&rig).is_empty());
}

#[tokio::test]
async fn a_surplus_and_a_key_nobody_wants_go_in_one_round_and_count_apart() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    list(&rig, "k1", &["s1", "s2"]);
    list(&rig, "old", &["o1", "o2", "o3"]);
    report(
        &rig,
        &[("n1", TENANT, "k1", 1, 0), ("n1", TENANT, "old", 3, 0)],
    );
    c.round().await.unwrap();
    assert_eq!(rig.api.state.lock().lists, 0);
    report(
        &rig,
        &[("n1", TENANT, "k1", 2, 0), ("n1", TENANT, "old", 3, 0)],
    );
    assert_eq!(c.round().await.unwrap().killed, 4);
    let api = rig.api.state.lock();
    assert_eq!(api.lists, 2);
    let mut kills: Vec<_> = api.kills.iter().map(|k| k.sandbox_ids.clone()).collect();
    kills.sort();
    assert_eq!(kills, [vec!["o3", "o2", "o1"], vec!["s2"]]);
    let count = |action| rig.ctx.metrics.warm_actions_total.get(action);
    assert_eq!((count(WarmAction::Trim), count(WarmAction::Retire)), (1, 3));
}

#[tokio::test]
async fn stock_that_somebody_took_or_holds_is_not_ended_and_is_judged_by_the_next_list() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 3);
    list(&rig, "k1", &["s1", "s2", "s3"]);
    let outcomes = [
        ("s2".to_owned(), WarmStockKillOutcome::HeldForOffer),
        ("s3".to_owned(), WarmStockKillOutcome::NotFound),
    ];
    rig.api.state.lock().kill_outcomes = outcomes.into_iter().collect();
    assert_eq!(c.round().await.unwrap().killed, 0);
    let trimmed = |rig: &Rig| rig.ctx.metrics.warm_actions_total.get(WarmAction::Trim);
    assert_eq!(trimmed(&rig), 0);
    // The report is still the old one; the list knows that one is gone.
    list(&rig, "k1", &["s1", "s2"]);
    rig.api.state.lock().kill_outcomes.clear();
    assert_eq!(c.round().await.unwrap().killed, 1);
    let api = rig.api.state.lock();
    let named: Vec<_> = api.kills.iter().map(|k| k.sandbox_ids.clone()).collect();
    assert_eq!(named, [vec!["s3", "s2"], vec!["s2"]]);
    assert_eq!(trimmed(&rig), 1);
}

#[tokio::test(start_paused = true)]
async fn a_new_holder_spreads_its_questions_over_the_time_it_is_given() {
    for spread in [Duration::from_secs(1), Duration::ZERO] {
        let mut settings = crate::config::Settings::default();
        settings.warm.resolve_spread = spread;
        let (rig, c) = controller_of(Rig::live(settings), tenants(4, 1)).await;
        stock_on_node(&rig, "none", 0);
        let start = tokio::time::Instant::now();
        c.round().await.unwrap();
        let taken = start.elapsed();
        let api = rig.api.state.lock();
        let at: Vec<_> = api.warm_calls.iter().map(|(_, _, at)| *at).collect();
        assert_eq!(at.len(), 4);
        let apart = at[3] - at[0];
        if spread.is_zero() {
            assert_eq!(apart, Duration::ZERO);
        } else {
            assert!(apart >= Duration::from_millis(600), "{apart:?}");
            assert!(taken < Duration::from_secs(3), "{taken:?}");
        }
    }
}

/// The key covers the network a sandbox is made with.
#[tokio::test]
async fn an_edit_of_the_network_asks_the_source_again_and_replaces_the_stock() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 2)]).await;
    let mut cell = Cell::of(&rig, &["n1"]).await;
    for id in ["a", "b"] {
        cell.put("n1", id, TENANT, "k1", rig.clock.now_ms());
    }
    for _ in 0..2 {
        cell.round(&rig, &c).await;
    }
    assert_eq!(rig.api.state.lock().resolves.len(), 1);
    let mut edited = profile("p1", "tpl", 2);
    edited.network = Some(Default::default());
    set_profiles(&rig, &c, vec![edited]);
    set_resolution(&rig, "tpl", ready("k2"));
    let report = cell.round(&rig, &c).await;
    assert_eq!((report.resolved, report.created), (1, 0));
    let report = cell.round(&rig, &c).await;
    assert_eq!((report.created, report.killed), (2, 2));
    assert_eq!((cell.held("k1"), cell.held("k2")), (0, 2));
}

/// A long time at the quota costs nothing once there is room: a refusal for want of room is no
/// failure of the key.
#[tokio::test]
async fn stock_is_filled_soon_after_the_quota_has_room_again() {
    for code in [
        InternalErrorCode::QuotaExceeded,
        InternalErrorCode::CapacityUnavailable,
    ] {
        let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
        let mut cell = Cell::of(&rig, &["n1"]).await;
        rig.api.state.lock().create_error = Some((code, 429));
        for _ in 0..60 {
            cell.round(&rig, &c).await;
        }
        assert!(rig.api.state.lock().creates.len() >= 20, "it is asked on");
        rig.api.state.lock().create_error = None;
        for _ in 0..2 {
            cell.round(&rig, &c).await;
        }
        assert_eq!(cell.held("k1"), 1, "{code:?}");
    }
}

/// Another worker takes the tenure while a create waits for its guest.
#[tokio::test(start_paused = true)]
async fn a_round_ends_with_its_tenure_and_does_not_wait_for_its_calls() {
    let (rig, c) = controller_of(live_rig(), vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 0);
    c.round().await.unwrap();
    let minute = Duration::from_secs(60);
    let takes = [(TENANT.to_owned(), minute)];
    rig.api.state.lock().creates_take = takes.into_iter().collect();
    let start = tokio::time::Instant::now();
    let loses = async {
        tokio::time::sleep(Duration::from_secs(5)).await;
        rig.ctx.tenure.drop_held();
    };
    let (report, ()) = tokio::join!(c.round(), loses);
    let report = report.unwrap();
    assert_eq!((report.created, report.cut), (0, true));
    assert_eq!(rig.api.state.lock().creates.len(), 1);
    assert!(
        start.elapsed() < Duration::from_secs(6),
        "{:?}",
        start.elapsed()
    );
}

/// The series of the warm profiles, each as `tenant/profile/state value`, the waits in seconds.
fn shown(rig: &Rig) -> [Vec<String>; 3] {
    use agentrun_metrics::{MetricFamily, Sample};

    let metrics = rig.ctx.metrics;
    let read = |family: &dyn MetricFamily| {
        let mut series = Vec::new();
        family.visit_labelled(&mut |labels, sample| {
            let Sample::Gauge(raw) = sample else {
                panic!("a gauge")
            };
            let scale = i64::try_from(family.descriptor().scale()).unwrap();
            series.push(format!("{} {}", labels.join("/"), raw / scale));
        });
        series
    };
    [
        read(&metrics.warm_target),
        read(&metrics.warm_stock),
        read(&metrics.warm_backoff_seconds),
    ]
}

const NOTHING: [Vec<String>; 3] = [Vec::new(), Vec::new(), Vec::new()];

#[tokio::test]
async fn each_profile_shows_what_it_asks_for_and_has_until_it_is_removed() {
    let both = vec![profile("p1", "tpl", 2), profile("p2", "tpl2", 3)];
    let (rig, c) = rig_with(both).await;
    set_resolution(&rig, "tpl2", ready("k2"));
    let mut cell = Cell::of(&rig, &["n1"]).await;
    cell.put("n1", "s0", TENANT, "k2", rig.clock.now_ms());
    assert_eq!(shown(&rig), NOTHING);
    cell.round(&rig, &c).await;
    let targets = ["tenant01/p1 2", "tenant01/p2 3"];
    let [target, stock, backoff] = shown(&rig);
    assert_eq!(target, targets);
    let first = [
        "tenant01/p1/ready 0",
        "tenant01/p1/creating 0",
        "tenant01/p2/ready 1",
        "tenant01/p2/creating 0",
    ];
    assert_eq!(stock, first);
    assert_eq!(backoff, ["tenant01/p1 0", "tenant01/p2 0"]);
    // What a round made shows as soon as it ends, and as ready once its node says so.
    cell.round(&rig, &c).await;
    let made = [
        "tenant01/p1/ready 0",
        "tenant01/p1/creating 2",
        "tenant01/p2/ready 1",
        "tenant01/p2/creating 2",
    ];
    assert_eq!(shown(&rig)[1], made);
    cell.round(&rig, &c).await;
    let full = [
        "tenant01/p1/ready 2",
        "tenant01/p1/creating 0",
        "tenant01/p2/ready 3",
        "tenant01/p2/creating 0",
    ];
    assert_eq!(shown(&rig)[1], full);
    set_profiles(&rig, &c, vec![profile("p2", "tpl2", 3)]);
    cell.round(&rig, &c).await;
    let [target, stock, backoff] = shown(&rig);
    assert_eq!(target, targets[1..]);
    assert_eq!(stock, full[2..]);
    assert_eq!(backoff, ["tenant01/p2 0"]);
}

#[tokio::test]
async fn a_create_that_fails_shows_its_reason_and_the_wait_after_it() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 0);
    rig.api.state.lock().create_error = Some((InternalErrorCode::SnapshotNotReady, 409));
    c.round().await.unwrap();
    c.round().await.unwrap();
    assert_eq!(shown(&rig)[2], ["tenant01/p1 10"]);
    let failures = |reason| rig.ctx.metrics.warm_create_failures_total.get(reason);
    assert_eq!(failures(WarmCreateFailure::SnapshotNotReady), 1);
    assert_eq!(failures(WarmCreateFailure::CreateFailed), 0);
    let failed = WarmAction::CreateFailure;
    assert_eq!(rig.ctx.metrics.warm_actions_total.get(failed), 1);
}

/// Stock that nobody can see is neither there nor missing: its series end, and the targets stay.
#[tokio::test]
async fn stock_that_is_not_known_has_no_series() {
    let both = vec![profile("p1", "tpl", 1), profile("p2", "tpl2", 1)];
    let (rig, c) = rig_with(both).await;
    set_resolution(&rig, "tpl2", not_ready());
    let mut cell = Cell::of(&rig, &["n1"]).await;
    cell.round(&rig, &c).await;
    let targets = ["tenant01/p1 1", "tenant01/p2 1"];
    let [target, stock, _] = shown(&rig);
    assert_eq!(target, targets);
    assert_eq!(stock, ["tenant01/p1/ready 0", "tenant01/p1/creating 0"]);
    rig.facts.state.lock().views = Vec::new();
    assert!(c.round().await.unwrap().blind);
    assert_eq!(
        shown(&rig),
        [targets.map(str::to_owned).to_vec(), vec![], vec![]]
    );
}

/// The round that was planning as the tenure went says nothing after the loss was seen.
#[tokio::test]
async fn a_replica_that_lost_the_tenure_shows_no_profile() {
    let (rig, c) = rig_with(vec![profile("p1", "tpl", 1)]).await;
    stock_on_node(&rig, "k1", 1);
    c.round().await.unwrap();
    assert_ne!(shown(&rig), NOTHING);
    let held = rig.ctx.tenure.current().unwrap();
    rig.ctx.tenure.drop_held();
    rig.ctx.metrics.forget_cell();
    assert_eq!(shown(&rig), NOTHING);
    let snapshot = c.snapshot().await.unwrap();
    let profiles = profiles_of(&snapshot);
    let mut state = WarmState::default();
    c.show(held.fence, &profiles, &Tenants::new(), None, &mut state);
    assert_eq!(shown(&rig), NOTHING);
    c.round().await.unwrap();
    assert_eq!(shown(&rig), NOTHING);
}

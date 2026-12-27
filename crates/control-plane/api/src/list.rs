//! The sandbox list: one page of a tenant's sandboxes, in the order of their IDs over the whole
//! cell.
//!
//! An ID starts with its tenant and a number of fixed width, so every node and the store answer
//! "the first records after this ID" alone, and a page is the merge of their answers. The cursor
//! is the last ID given: it does not grow with the cell, and a sandbox that moves between two
//! pages is on one of them. Only the nodes that may hold the tenant are asked, all under one
//! deadline; the archived sandboxes are read after them, so one that is archived meanwhile is
//! found where it went.

use std::collections::HashMap;
use std::collections::btree_map::{BTreeMap, Entry};
use std::sync::Arc;
use std::time::Duration;

use agentrun_api::models as public;
use agentrun_domain::PageLimit;
use agentrun_error::PublicCode;
use agentrun_identity::SandboxId;
use agentrun_internal_api::models as internal;
use agentrun_internal_api::path::InternalPath;
use base64::Engine as _;
use http::Method;
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio::time::{Instant, timeout_at};

use crate::convert;
use crate::error::{ApiError, Result};
use crate::facts::FactPlane;
use crate::metrics::REPLICA_METRICS;
use crate::nodes::{NodeClient, NodeEntry, NodeTable};
use crate::policy::TenantCaller;
use crate::store::{StoreClient, encode};

const B64: base64::engine::GeneralPurpose = base64::engine::general_purpose::URL_SAFE_NO_PAD;

/// The records a node or the store answers at once, at most.
const ASK_MAX: usize = 1_000;

/// What a page keeps of its deadline for the archived sandboxes, which are read last.
const ANCHORS_LEAD: Duration = Duration::from_millis(500);

/// The settings of a list.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ListSettings {
    /// Nodes asked at once.
    pub concurrency: usize,
    /// How long a page may take: its nodes and its archived sandboxes together.
    pub deadline: Duration,
    /// How long a node has been silent once its sandboxes read as lost.
    pub lost_after: Duration,
}

/// What a page may leave out without its caller being refused.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Gaps {
    /// Whatever did not answer: the page counts it.
    #[default]
    Any,
    /// The sandboxes of a node that is lost, or that this replica may not call. Any other that does not
    /// answer fails the list, as archived sandboxes that cannot be read do.
    Lost,
    /// Nothing: every node is asked.
    None,
}

/// How long ago a node was last heard, where it ever was.
type SilentFor<'a> = &'a (dyn Fn(&NodeEntry) -> Option<Duration> + Sync);

/// What the nodes left out of a page.
#[derive(Clone, Copy, Debug, Default)]
struct Missed {
    /// The nodes that did not answer, were not asked for they are lost, or may not be called.
    nodes: usize,
    /// Whether one of them is not lost, as far as is known.
    is_unexplained: bool,
}

/// A list query.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ListQuery {
    /// The page size.
    pub limit: Option<u32>,
    /// The page's cursor.
    pub cursor: Option<String>,
    /// The states listed; empty lists every state.
    pub states: Vec<public::SandboxState>,
    /// Label filters, each `key=value`.
    pub labels: Vec<(String, String)>,
    /// What the page may leave out.
    pub gaps: Gaps,
}

/// The cursor after `last`.
fn encode_cursor(last: &SandboxId) -> String {
    B64.encode(last.to_string())
}

/// The ID a cursor of `caller`'s stands at.
fn decode_cursor(caller: &TenantCaller, text: &str) -> Result<SandboxId> {
    B64.decode(text)
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .and_then(|id| SandboxId::parse(&id).ok())
        .filter(|id| id.tenant() == caller.tenant)
        .ok_or_else(|| {
            ApiError::refused(
                PublicCode::InvalidRequest,
                "the cursor is not one this API answered",
            )
        })
}

/// A record before it is shown.
#[derive(Debug)]
enum Found {
    Node(Box<internal::NodeSandboxRecord>),
    Archived(Box<internal::ArchivedAnchor>),
}

impl Found {
    /// Which of two records of one sandbox is newer. An archive ends the run of its tenancy, and
    /// the next run has a higher one.
    fn newness(&self) -> (u64, bool) {
        let (tenancy, archived) = match self {
            Found::Node(record) => (&record.tenancy, false),
            Found::Archived(anchor) => (&anchor.tenancy, true),
        };
        (tenancy.parse().unwrap_or(0), archived)
    }

    fn show(&self) -> Result<public::Sandbox> {
        match self {
            Found::Node(record) => convert::record(record, None),
            Found::Archived(anchor) => convert::archived(anchor),
        }
    }
}

/// One page while its sources answer: the lowest IDs of all of them, one more than it gives.
#[derive(Debug)]
struct Page {
    limit: usize,
    kept: BTreeMap<SandboxId, Found>,
    /// The end of what is known: a source has more after this ID, and did not say what.
    known_to: Option<SandboxId>,
}

impl Page {
    fn new(limit: usize) -> Self {
        Page {
            limit,
            kept: BTreeMap::new(),
            known_to: None,
        }
    }

    /// Whether a record at `id` would be given or would show that there are more.
    fn wants(&self, id: &SandboxId) -> bool {
        let full = self.kept.len() > self.limit;
        !(full
            && self
                .kept
                .last_key_value()
                .is_some_and(|(last, _)| id > last))
            && self.known_to.is_none_or(|end| *id <= end)
    }

    fn put(&mut self, id: SandboxId, found: Found) {
        match self.kept.entry(id) {
            Entry::Occupied(mut held) => {
                if found.newness() > held.get().newness() {
                    held.insert(found);
                }
            }
            Entry::Vacant(place) => {
                place.insert(found);
                if self.kept.len() > self.limit + 1 {
                    self.kept.pop_last();
                }
            }
        }
    }

    /// A source answered up to `id` and has more.
    fn known_only_to(&mut self, id: SandboxId) {
        self.known_to = Some(self.known_to.map_or(id, |end| end.min(id)));
    }

    /// The page's records, and the ID the next one starts after.
    fn finish(mut self) -> (Vec<Found>, Option<SandboxId>) {
        if let Some(end) = &self.known_to {
            self.kept.retain(|id, _| id <= end);
        }
        let mut next = self.known_to;
        if self.kept.len() > self.limit {
            while self.kept.len() > self.limit {
                self.kept.pop_last();
            }
            next = self.kept.last_key_value().map(|(last, _)| *last);
        }
        (self.kept.into_values().collect(), next)
    }
}

/// What a page asks of each source.
#[derive(Debug)]
struct Ask {
    after: Option<SandboxId>,
    records: usize,
    query: ListQuery,
}

/// Lists sandboxes.
#[derive(Debug)]
pub struct Lister {
    nodes: Arc<NodeTable>,
    client: Arc<NodeClient>,
    store: Arc<StoreClient>,
    facts: Arc<FactPlane>,
    settings: ListSettings,
}

impl Lister {
    /// A lister over the replica's nodes and store.
    pub fn new(
        nodes: Arc<NodeTable>,
        client: Arc<NodeClient>,
        store: Arc<StoreClient>,
        facts: Arc<FactPlane>,
        settings: ListSettings,
    ) -> Self {
        Lister {
            nodes,
            client,
            store,
            facts,
            settings,
        }
    }

    /// One page of the caller's sandboxes. `silent_for` says how long ago a node was heard.
    pub async fn list(
        &self,
        caller: &TenantCaller,
        query: ListQuery,
        silent_for: SilentFor<'_>,
    ) -> Result<public::SandboxList> {
        let refuse = |why: String| ApiError::refused(PublicCode::InvalidRequest, why);
        let limit = PageLimit::or_default(query.limit)
            .map_err(|e| refuse(e.to_string()))?
            .get() as usize;
        agentrun_domain::check_label_filters(query.labels.len())
            .map_err(|e| refuse(e.to_string()))?;
        // A sandbox has one value of a label, and a node is asked for one.
        let mut asked: HashMap<&str, &str> = HashMap::new();
        for (key, value) in &query.labels {
            if *asked.entry(key).or_insert(value) != value.as_str() {
                return Err(refuse(format!("the label {key:?} is given two values")));
            }
        }
        let ask = Ask {
            after: query
                .cursor
                .as_deref()
                .map(|text| decode_cursor(caller, text))
                .transpose()?,
            records: (limit + 1).min(ASK_MAX),
            query,
        };
        let deadline = Instant::now() + self.settings.deadline;
        let archived =
            ask.query.states.is_empty() || ask.query.states.contains(&public::SandboxState::Paused);
        let lead = if archived {
            ANCHORS_LEAD.min(self.settings.deadline / 2)
        } else {
            Duration::ZERO
        };
        let mut page = Page::new(limit);
        let missed = self
            .ask_nodes(caller, &ask, deadline - lead, &mut page, silent_for)
            .await?;
        let unread = archived && !self.read_archived(caller, &ask, deadline, &mut page).await;
        if unread {
            REPLICA_METRICS.list_anchors_unread_total.inc();
        }
        let is_refused = match ask.query.gaps {
            Gaps::Any => false,
            Gaps::Lost => missed.is_unexplained || unread,
            Gaps::None => missed.nodes > 0 || unread,
        };
        if is_refused {
            return Err(ApiError::refused(
                PublicCode::OwnerUnavailable,
                "a complete list could not reach every node or read the archived sandboxes",
            ));
        }
        let (found, next) = page.finish();
        let sandboxes = found
            .iter()
            .filter_map(|found| {
                found
                    .show()
                    .map_err(|error| dropped(&error.to_string()))
                    .ok()
            })
            .collect();
        Ok(public::SandboxList {
            sandboxes,
            next_cursor: next.as_ref().map(encode_cursor),
            unreached_nodes: u32::try_from(missed.nodes).unwrap_or(u32::MAX),
            anchors_unread: unread,
        })
    }

    /// Puts what the nodes answer until `until` into `page`, and answers what is missing of it.
    ///
    /// A node that has been silent for so long that its sandboxes read as lost is not asked: it would cost
    /// every page its deadline. A node that was never heard is asked, for a replica that hears no node knows
    /// nothing of any.
    async fn ask_nodes(
        &self,
        caller: &TenantCaller,
        ask: &Ask,
        until: Instant,
        page: &mut Page,
        silent_for: SilentFor<'_>,
    ) -> Result<Missed> {
        let view = self.nodes.view();
        // What runs at a node this replica may not call is missing from the page as well.
        let mut missed = Missed {
            nodes: view.unadmitted().count(),
            is_unexplained: false,
        };
        let may_hold = |node: &NodeEntry| match ask.query.gaps {
            Gaps::Any => self.facts.may_hold(node, &caller.tenant),
            Gaps::Lost => self.facts.may_hold_now(node, &caller.tenant),
            Gaps::None => true,
        };
        let is_everyone = ask.query.gaps == Gaps::None;
        let states: Vec<internal::NodeSandboxLifecycle> = ask
            .query
            .states
            .iter()
            .flat_map(|state| convert::node_states(*state).iter().copied())
            .collect();
        let labels: HashMap<String, String> = ask.query.labels.iter().cloned().collect();
        let body = encode(
            "query",
            &internal::NodeSandboxQueryRequest {
                tenant_id: caller.tenant.to_string(),
                cursor: ask.after.map(|id| id.to_string()),
                limit: ask.records as u32,
                labels: (!labels.is_empty()).then_some(labels),
                states: (!states.is_empty()).then_some(states),
            },
        )?;
        let places = Arc::new(Semaphore::new(self.settings.concurrency.max(1)));
        let mut calls = JoinSet::new();
        // Each node that is asked, and whether it is lost if it does not answer.
        let mut waits: BTreeMap<agentrun_identity::NodeId, bool> = BTreeMap::new();
        for node in view.nodes() {
            if !may_hold(node) {
                continue;
            }
            let silent = silent_for(node);
            if !is_everyone && silent.is_some_and(|silent| silent > self.settings.lost_after) {
                missed.nodes += 1;
                continue;
            }
            // One that was never heard is silent since it came.
            let is_lost = silent.is_none()
                && view
                    .known_since(&node.node_id)
                    .is_some_and(|since| since.elapsed() > self.settings.lost_after);
            waits.insert(node.node_id.clone(), is_lost);
            let (node, client) = (Arc::clone(node), Arc::clone(&self.client));
            let (places, body) = (Arc::clone(&places), body.clone());
            calls.spawn(async move {
                let _place = places.acquire_owned().await;
                let answer = client
                    .verb::<internal::NodeSandboxQueryResponse>(
                        &node,
                        Method::POST,
                        &InternalPath::new("/internal/v1/sandboxes/query"),
                        Some(body),
                        until.saturating_duration_since(Instant::now()),
                    )
                    .await;
                (node, answer)
            });
        }
        REPLICA_METRICS.list_nodes_asked.observe(waits.len() as u64);
        while let Ok(Some(joined)) = timeout_at(until, calls.join_next()).await {
            let Ok((node, answer)) = joined else { continue };
            match answer {
                Ok(answer) => {
                    waits.remove(&node.node_id);
                    put_answer(caller, page, answer.body);
                }
                Err(error) => {
                    tracing::info!(node = %node.node_id, %error, "a list did not reach a node");
                }
            }
        }
        if !waits.is_empty() {
            let first: Vec<&str> = waits.keys().take(8).map(|id| id.as_str()).collect();
            tracing::warn!(nodes = waits.len(), ?first, "a list is partial");
        }
        missed.nodes += waits.len();
        missed.is_unexplained = waits.values().any(|is_lost| !is_lost);
        REPLICA_METRICS
            .list_nodes_unreached_total
            .add(missed.nodes as u64);
        Ok(missed)
    }

    /// Puts the archived sandboxes into `page`; false when nothing of them was read. A reading
    /// that is cut short ends the page where it stood, and the next page goes on from there.
    async fn read_archived(
        &self,
        caller: &TenantCaller,
        ask: &Ask,
        deadline: Instant,
        page: &mut Page,
    ) -> bool {
        // The store does not look at labels: a filter that few match reads many anchors.
        let records = if ask.query.labels.is_empty() {
            ask.records
        } else {
            ASK_MAX
        };
        let mut after = ask.after;
        let mut read = false;
        loop {
            let mut path = InternalPath::new("/internal/v1/anchors/archived")
                .query("tenant_id", caller.tenant)
                .query("limit", records);
            if let Some(after) = &after {
                path = path.query("after", after);
            }
            let call = self
                .store
                .call::<internal::SandboxAnchorSnapshot>(Method::GET, &path, None);
            let (anchors, next) = match timeout_at(deadline, call).await {
                Ok(Ok((_, answer))) => (answer.anchors, answer.next),
                failed => {
                    let why = match failed {
                        Ok(Err(error)) => error.to_string(),
                        _ => "the page's deadline passed".to_owned(),
                    };
                    tracing::info!(read, why, "a list did not read all archived sandboxes");
                    if let (true, Some(after)) = (read, after) {
                        page.known_only_to(after);
                    }
                    return read;
                }
            };
            read = true;
            for anchor in anchors {
                let internal::SandboxAnchor::ArchivedAnchor(anchor) = anchor else {
                    continue;
                };
                let Some(id) = own_id(caller, &anchor.sandbox_id, &anchor.tenant_id) else {
                    continue;
                };
                if !page.wants(&id) {
                    return true;
                }
                let labels = &anchor.restore_spec.labels;
                if ask
                    .query
                    .labels
                    .iter()
                    .all(|(k, v)| labels.get(k) == Some(v))
                {
                    page.put(id, Found::Archived(Box::new(anchor)));
                }
            }
            match next.as_deref().map(SandboxId::parse) {
                None => return true,
                Some(Ok(next)) => after = Some(next),
                Some(Err(_)) => {
                    dropped("the store's next page starts after no sandbox ID");
                    return false;
                }
            }
        }
    }
}

/// The ID of a record of the caller's; a record that is not is dropped.
fn own_id(caller: &TenantCaller, sandbox: &str, tenant: &str) -> Option<SandboxId> {
    match SandboxId::parse(sandbox) {
        Ok(id) if id.tenant() == caller.tenant && tenant == caller.tenant.as_str() => Some(id),
        _ => {
            dropped("its ID is none of the caller's");
            None
        }
    }
}

fn dropped(why: &str) {
    REPLICA_METRICS.list_records_dropped_total.inc();
    tracing::warn!(why, "a list left out a record");
}

/// Puts a node's answer, which rises by ID, into `page`.
fn put_answer(caller: &TenantCaller, page: &mut Page, answer: internal::NodeSandboxQueryResponse) {
    let more = answer.next_cursor.is_some();
    let mut last = None;
    for record in answer.sandboxes {
        let Some(id) = own_id(caller, &record.sandbox_id, &record.tenant_id) else {
            continue;
        };
        last = Some(id);
        if !page.wants(&id) {
            // The rest is after it.
            break;
        }
        page.put(id, Found::Node(Box::new(record)));
    }
    if let (true, Some(last)) = (more, last) {
        page.known_only_to(last);
    }
}

#[cfg(test)]
#[path = "list.test.rs"]
mod tests;

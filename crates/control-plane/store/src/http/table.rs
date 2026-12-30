//! The route table: every route of the store API, once.
//!
//! A handler that no line names is not served. A line grants its route to the roles that have a
//! caller of it and to no other: a stolen token reaches what its process calls.

use agentrun_metrics::LabelSet;
use axum::routing::MethodFilter;

use super::body::Size;
use super::roles::AccessRole;
use super::{Call, Reply, routes};
use crate::call::CallClass;
use crate::error::Result;

/// One route of the store API.
#[derive(Clone, Copy, Debug)]
pub struct Route {
    /// What the metrics and the log call it.
    pub name: &'static str,
    /// Its method.
    pub method: &'static str,
    pub(super) filter: MethodFilter,
    /// Its path. The last parameter carries the verb, where the route has one.
    pub path: &'static str,
    /// The verb after the last parameter's `:`.
    pub verb: Option<&'static str>,
    /// The roles it admits.
    pub roles: &'static [AccessRole],
    /// The most its body holds.
    pub body: Size,
    /// Whose turns it takes.
    pub class: CallClass,
    /// What serves it on a call thread; the metrics are read with every thread taken too.
    pub(super) run: Option<fn(&Call<'_>) -> Result<Reply>>,
}

macro_rules! size {
    () => {
        Size::Nothing
    };
    ($size:ident) => {
        Size::$size
    };
}

macro_rules! verb {
    () => {
        None
    };
    ($verb:literal) => {
        Some($verb)
    };
}

macro_rules! class {
    () => {
        CallClass::Ordinary
    };
    (index) => {
        CallClass::Index
    };
}

macro_rules! run {
    (metrics) => {
        None
    };
    ($run:ident) => {
        Some(routes::$run)
    };
}

/// `METHOD "path" : "verb" => handler [roles] body, class;`
macro_rules! routes {
    ($($method:ident $path:literal $(: $verb:literal)? => $run:ident [$($role:ident)+] $($size:ident)?
        $(, $class:ident)?;)+) => {
        &[$(Route {
            name: stringify!($run),
            method: stringify!($method),
            filter: MethodFilter::$method,
            path: $path,
            verb: verb!($($verb)?),
            roles: &[$(AccessRole::$role),+],
            body: size!($($size)?),
            class: class!($($class)?),
            run: run!($run),
        }),+]
    };
}

/// Every route but the probes', which need no token.
pub const ROUTES: &[Route] = routes! {
    GET "/internal/v1/metrics" => metrics [Scraper];
    POST "/internal/v1/tenants" => post_tenant [ApiServer] Record;
    POST "/internal/v1/tenants/policies" => post_policy [ApiServer] Document;
    GET "/internal/v1/tenants/policies/snapshot" => get_snapshot [ApiServer AdminWorker];
    PUT "/internal/v1/tenants/{tenant_id}/warm-profiles/{profile_id}" => put_profile [ApiServer] Document;
    DELETE "/internal/v1/tenants/{tenant_id}/warm-profiles/{profile_id}" => delete_profile [ApiServer];
    PUT "/internal/v1/tenants/{tenant_id}/warm-profiles/{profile_id}/failure" => put_profile_failure [AdminWorker] Record;
    GET "/internal/v1/nodes/snapshot" => get_nodes_snapshot [ApiServer];
    GET "/internal/v1/nodes/watch" => get_nodes_watch [ApiServer AdminWorker Collector];
    POST "/internal/v1/nodes/contacts" => post_contacts [AdminWorker] Document;
    POST "/internal/v1/nodes/contacts:query" => post_contacts_query [AdminWorker] Document;
    POST "/internal/v1/registry/nodes" => post_registry_node [ApiServer] Document;
    DELETE "/internal/v1/registry/nodes/{node_id}/incarnations/{instance_uid}" => delete_incarnation [AdminWorker];
    POST "/internal/v1/registry/nodes/{node_id}/incarnations/{instance_uid}" : "settle" => settle_incarnation [AdminWorker] Record;
    GET "/internal/v1/registry/retired" => get_retired_incarnations [AdminWorker];
    PUT "/internal/v1/reap-leases/{cell_id}" => put_tenure [AdminWorker Collector] Record;
    POST "/internal/v1/operations" => post_operation [ApiServer] Document;
    POST "/internal/v1/operations:query" => post_operations_query [ApiServer] Document;
    GET "/internal/v1/operations/pending" => get_pending_operations [AdminWorker];
    GET "/internal/v1/operations/expired" => get_expired_operations [AdminWorker];
    GET "/internal/v1/operations/{operation_id}" => get_operation [ApiServer AdminWorker];
    PATCH "/internal/v1/operations/{operation_id}" => patch_operation [AdminWorker] Document;
    POST "/internal/v1/operations/{operation_id}/migration-failure" => post_migration_failure [ApiServer] Document;
    POST "/internal/v1/operations/{operation_id}/failure" => post_operation_failure [ApiServer AdminWorker] Record;
    POST "/internal/v1/operations/{operation_id}/lease" => post_operation_lease [AdminWorker] Record;
    GET "/internal/v1/anchors/pending" => get_pending_anchors [AdminWorker];
    GET "/internal/v1/anchors/replicated" => get_replicated_anchors [AdminWorker];
    GET "/internal/v1/anchors/archived" => get_archived_anchors [ApiServer];
    GET "/internal/v1/anchors/archived-counts" => get_archived_counts [AdminWorker];
    POST "/internal/v1/anchors/states" => post_anchor_states [AdminWorker] Document;
    POST "/internal/v1/anchors/prune" => post_anchor_prune [AdminWorker] Record;
    GET "/internal/v1/anchors/{sandbox_id}" => get_anchor [ApiServer AdminWorker];
    PUT "/internal/v1/anchors/{sandbox_id}" => put_anchor [ApiServer AdminWorker] Document;
    POST "/internal/v1/archives/commits" => post_archive_commit [ApiServer] Commit;
    POST "/internal/v1/archives/abandonments" => post_archive_abandon [ApiServer] Record;
    POST "/internal/v1/archives/handoffs" => post_handoff_commit [ApiServer] Commit;
    POST "/internal/v1/replicas/commits" => post_replica_commit [ApiServer] Commit;
    POST "/internal/v1/replicas/releases" => post_replica_release [ApiServer] Record;
    POST "/internal/v1/disk-versions/commits" => post_disk_version_commit [ApiServer] Document;
    POST "/internal/v1/disk-versions/expirations" => post_disk_version_expirations [AdminWorker] Record;
    GET "/internal/v1/disk-versions/{version}" => get_disk_version [ApiServer];
    POST "/internal/v1/disk-versions/{version}" : "amend" => amend_disk_version [ApiServer] Record;
    POST "/internal/v1/disk-versions/{version}" : "release" => release_disk_version [ApiServer] Record;
    POST "/internal/v1/disk-version-index/reports" => post_disk_version_report [ApiServer] Document, index;
    POST "/internal/v1/disk-version-index/rosters" => post_disk_version_roster [ApiServer] Document, index;
    POST "/internal/v1/disk-version-index:query" => post_disk_version_query [ApiServer] Record, index;
    GET "/internal/v1/disk-version-index/{version}" => get_disk_version_entry [ApiServer], index;
    GET "/internal/v1/disk-version-usage" => get_disk_version_usage [ApiServer], index;
    GET "/internal/v1/handoffs" => get_handoffs [AdminWorker];
    GET "/internal/v1/handoffs/{sandbox_id}" => get_handoff [ApiServer];
    POST "/internal/v1/handoffs/{sandbox_id}" : "assign" => assign_handoff [ApiServer] Record;
    POST "/internal/v1/handoffs/{sandbox_id}" : "confirm" => confirm_handoff [ApiServer] Record;
    POST "/internal/v1/handoffs/{sandbox_id}" : "exhaust" => exhaust_handoff [ApiServer];
    GET "/internal/v1/node-evacuations" => get_evacuations [AdminWorker];
    POST "/internal/v1/node-evacuations" => post_evacuation [ApiServer] Record;
    GET "/internal/v1/node-evacuations/{node_id}" => get_evacuation [ApiServer];
    POST "/internal/v1/node-evacuations/{node_id}" : "cancel" => cancel_evacuation [ApiServer];
    POST "/internal/v1/node-evacuations/{node_id}" : "progress" => progress_evacuation [AdminWorker] Document;
    GET "/internal/v1/node-notices" => get_notices [AdminWorker];
    POST "/internal/v1/node-notices" => post_notices [AdminWorker] Document;
    DELETE "/internal/v1/node-notices/{notice_id}" => delete_notice [AdminWorker];
    POST "/internal/v1/artifacts" => post_artifact [AdminWorker] Commit;
    POST "/internal/v1/artifacts/query" => post_artifact_query [ApiServer] Document;
    GET "/internal/v1/artifacts/{artifact_id}" => get_artifact [ApiServer AdminWorker];
    DELETE "/internal/v1/artifacts/{artifact_id}" => delete_artifact [ApiServer];
    POST "/internal/v1/artifacts/{artifact_id}" : "seal" => seal_artifact [AdminWorker] Commit;
    POST "/internal/v1/artifacts/{artifact_id}" : "ready" => ready_artifact [AdminWorker] Commit;
    POST "/internal/v1/origins/{origin_id}/reached" => post_reached [Collector] Round;
    POST "/internal/v1/origins/{origin_id}/present-copies" => post_present_copies [ApiServer] Commit;
    POST "/internal/v1/origins/{origin_id}/missing-copies" => post_missing_copies [ApiServer Collector] Record;
    GET "/internal/v1/origins/{origin_id}/copies" => get_copies [Collector];
    GET "/internal/v1/origins/{origin_id}/lost-artifacts" => get_lost_artifacts [Collector AdminWorker];
    GET "/internal/v1/origins/{origin_id}/condemnations" => get_condemnations [Collector];
    POST "/internal/v1/origins/{origin_id}/condemnations" => post_condemnation [Collector] Round;
    GET "/internal/v1/origins/{origin_id}/condemnations/{condemnation_id}" => get_condemnation [Collector];
    PUT "/internal/v1/origins/{origin_id}/condemnations/{condemnation_id}/decision" => put_decision [Collector] Round;
    PUT "/internal/v1/origins/{origin_id}/condemnations/{condemnation_id}/purge" => put_purge [Collector] Round;
    GET "/internal/v1/decided-condemnations" => get_decided [ApiServer];
    GET "/internal/v1/templates" => get_templates [ApiServer];
    POST "/internal/v1/templates" => post_template [ApiServer AdminWorker] Commit;
    POST "/internal/v1/templates:startup" => post_template_startup [AdminWorker] Document;
    GET "/internal/v1/templates/distributed" => get_distributed [AdminWorker];
    GET "/internal/v1/template-catalog" => get_catalog [ApiServer];
    GET "/internal/v1/template-catalog/changes" => get_catalog_changes [ApiServer];
    GET "/internal/v1/templates/{owner}/{name}" => get_template [ApiServer];
    DELETE "/internal/v1/templates/{owner}/{name}" => delete_template [ApiServer];
    GET "/internal/v1/template-versions/{artifact_id}" => get_template_version [ApiServer];
    GET "/internal/v1/templates/{owner}/{name}/versions" => get_template_versions [ApiServer];
    PUT "/internal/v1/templates/{owner}/{name}/distribution" => put_template_distribution [ApiServer] Record;
    GET "/internal/v1/toolkits" => get_toolkits [ApiServer];
    PUT "/internal/v1/toolkits/hosts" => put_toolkit_hosts [AdminWorker] Document;
    GET "/internal/v1/toolkits/pushed" => get_pushed_toolkits [AdminWorker];
    DELETE "/internal/v1/toolkits/{artifact_id}" => delete_toolkit [ApiServer];
    POST "/internal/v1/toolkits/{artifact_id}" : "ready" => ready_toolkit [AdminWorker] Document;
    PUT "/internal/v1/toolkits/{artifact_id}/distribution" => put_toolkit_distribution [ApiServer] Record;
    GET "/internal/v1/tools-releases" => get_tools_releases [ApiServer AdminWorker];
    PUT "/internal/v1/tools-releases/{name}" => put_tools_release [AdminWorker] Document;
    POST "/internal/v1/tools-releases/{name}" : "activate" => activate_tools_release [AdminWorker];
    POST "/internal/v1/tools-releases/{name}" : "retire" => retire_tools_release [AdminWorker];
    PUT "/internal/v1/tenants/{tenant_id}/network-policies/{policy_id}/versions/{version}" => put_policy_version [ApiServer] Document;
    GET "/internal/v1/tenants/{tenant_id}/network-policies/{policy_id}/versions/{version}" => get_policy_version [ApiServer];
    DELETE "/internal/v1/tenants/{tenant_id}/network-policies/{policy_id}/versions/{version}" => delete_policy_version [ApiServer];
    POST "/internal/v1/tenants/{tenant_id}/network-policies/{policy_id}/versions/{version}/revoke" => post_policy_revoke [ApiServer];
    POST "/internal/v1/network-policy-catalog:sync" => post_policy_sync [ApiServer] Document;
    GET "/internal/v1/tenants/{tenant_id}/network-policy-objects/{digest}" => get_policy_object [ApiServer];
};

/// A route by its place in the table, or a call that no route made (a tool's or the start's).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct CallName(Option<usize>);

impl CallName {
    /// A call that no route made.
    pub const INTERNAL: CallName = CallName(None);

    /// Whose turns its calls take: those of its route.
    pub(crate) fn class(self) -> CallClass {
        self.0
            .and_then(|at| ROUTES.get(at))
            .map_or(CallClass::Ordinary, |route| route.class)
    }

    /// Every route's.
    pub(super) fn all() -> impl Iterator<Item = (CallName, &'static Route)> {
        let named = |(i, route)| (CallName(Some(i)), route);
        ROUTES.iter().enumerate().map(named)
    }

    /// The name.
    pub fn as_str(self) -> &'static str {
        Self::value(self.index(), 0)
    }
}

impl LabelSet for CallName {
    const CARDINALITY: usize = ROUTES.len() + 1;
    const NAMES: &'static [&'static str] = &["call"];

    fn index(&self) -> usize {
        self.0.unwrap_or(ROUTES.len())
    }

    fn value(series: usize, _label: usize) -> &'static str {
        ROUTES.get(series).map_or("internal", |route| route.name)
    }
}

#[cfg(test)]
#[path = "table.test.rs"]
mod tests;

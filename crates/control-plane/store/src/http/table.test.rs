use std::collections::BTreeSet;

use super::*;

fn of(role: AccessRole) -> BTreeSet<&'static str> {
    let admits = |route: &&Route| route.roles.contains(&role);
    ROUTES.iter().filter(admits).map(|r| r.name).collect()
}

/// A stolen token reaches what its process calls: the small roles are written out, and of the two
/// large ones what both reach.
#[test]
fn a_role_is_granted_what_its_process_calls() {
    assert_eq!(of(AccessRole::Scraper), ["metrics"].into());
    let collector = [
        "get_condemnation",
        "get_condemnations",
        "get_copies",
        "get_lost_artifacts",
        "get_nodes_watch",
        "post_condemnation",
        "post_missing_copies",
        "post_reached",
        "put_decision",
        "put_purge",
        "put_tenure",
    ];
    assert_eq!(of(AccessRole::Collector), collector.into());
    let (api, admin) = (of(AccessRole::ApiServer), of(AccessRole::AdminWorker));
    let shared: Vec<&str> = api.intersection(&admin).copied().collect();
    let expected = [
        "get_anchor",
        "get_artifact",
        "get_nodes_watch",
        "get_operation",
        "get_snapshot",
        "get_tools_releases",
        "post_operation_failure",
        "post_template",
        "put_anchor",
    ];
    assert_eq!(shared, expected);
    // Only the API servers admit a node, name a policy or give out an artifact's objects; only the
    // admin worker ends an incarnation or forgets a record.
    for name in ["post_registry_node", "post_policy", "post_present_copies"] {
        assert!(api.contains(name) && !admin.contains(name), "{name}");
    }
    for name in [
        "delete_incarnation",
        "post_anchor_prune",
        "put_toolkit_hosts",
    ] {
        assert!(admin.contains(name) && !api.contains(name), "{name}");
    }
}

#[test]
fn a_call_is_named_after_its_route() {
    for (name, route) in CallName::all() {
        assert_eq!(name.as_str(), route.name);
        assert_eq!(CallName::value(name.index(), 0), route.name);
    }
    assert_eq!(CallName::INTERNAL.as_str(), "internal");
    assert_eq!(CallName::CARDINALITY, CallName::all().count() + 1);
}

/// Only a body that names many objects may be long.
#[test]
fn a_long_body_is_one_that_names_objects() {
    let long = |route: &&Route| route.body.bytes() > Size::Document.bytes();
    let names: BTreeSet<&str> = ROUTES.iter().filter(long).map(|r| r.name).collect();
    let expected = [
        "post_archive_commit",
        "post_artifact",
        "post_condemnation",
        "post_handoff_commit",
        "post_present_copies",
        "post_reached",
        "post_replica_commit",
        "post_template",
        "put_decision",
        "put_purge",
        "ready_artifact",
        "seal_artifact",
    ];
    assert_eq!(names, expected.into());
}

/// Which of the two large roles makes a call that both could think is theirs.
#[test]
fn a_call_is_granted_to_the_role_that_makes_it() {
    use AccessRole::{AdminWorker, ApiServer, Collector, Scraper};
    let names = |roles: &[AccessRole]| -> BTreeSet<&str> {
        roles.iter().map(|role| role.as_str()).collect()
    };
    let granted: &[(&str, &str, &str, &[AccessRole])] = &[
        ("POST", "/internal/v1/archives/handoffs", "", &[ApiServer]),
        (
            "POST",
            "/internal/v1/node-evacuations/{node_id}",
            "cancel",
            &[ApiServer],
        ),
        (
            "POST",
            "/internal/v1/node-evacuations/{node_id}",
            "progress",
            &[AdminWorker],
        ),
        (
            "DELETE",
            "/internal/v1/node-notices/{notice_id}",
            "",
            &[AdminWorker],
        ),
        (
            "PUT",
            "/internal/v1/reap-leases/{cell_id}",
            "",
            &[AdminWorker, Collector],
        ),
        (
            "GET",
            "/internal/v1/nodes/watch",
            "",
            &[ApiServer, AdminWorker, Collector],
        ),
        ("POST", "/internal/v1/replicas/commits", "", &[ApiServer]),
        ("POST", "/internal/v1/replicas/releases", "", &[ApiServer]),
        ("GET", "/internal/v1/anchors/replicated", "", &[AdminWorker]),
        ("GET", "/internal/v1/metrics", "", &[Scraper]),
        ("POST", "/internal/v1/tenants", "", &[ApiServer]),
    ];
    for (method, path, verb, roles) in granted {
        let of: Vec<_> = ROUTES
            .iter()
            .filter(|r| {
                r.method == *method && r.path == *path && r.verb.unwrap_or_default() == *verb
            })
            .map(|r| names(r.roles))
            .collect();
        let roles = names(roles);
        assert_eq!(of, [roles], "{method} {path}:{verb}");
    }
}

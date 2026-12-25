use agentrun_identity::SandboxId;

use super::E2bRoute;
use crate::backend::RateGroup;

#[test]
fn each_route_has_its_method_path_and_rate_group() {
    let sandbox = SandboxId::parse("ar1-tenant01-0000000000000000000000001-node0001").unwrap();
    let rows = [
        (
            E2bRoute::Create,
            "POST",
            "/sandboxes",
            Some(RateGroup::Create),
        ),
        (
            E2bRoute::CreateV2,
            "POST",
            "/v2/sandboxes",
            Some(RateGroup::Create),
        ),
        (
            E2bRoute::List,
            "GET",
            "/v2/sandboxes",
            Some(RateGroup::List),
        ),
        (
            E2bRoute::Get,
            "GET",
            "/sandboxes/{sandboxID}",
            Some(RateGroup::Read),
        ),
        (
            E2bRoute::Kill,
            "DELETE",
            "/sandboxes/{sandboxID}",
            Some(RateGroup::Delete),
        ),
        (
            E2bRoute::Pause,
            "POST",
            "/sandboxes/{sandboxID}/pause",
            Some(RateGroup::Pause(sandbox)),
        ),
        (
            E2bRoute::Connect,
            "POST",
            "/sandboxes/{sandboxID}/connect",
            Some(RateGroup::Ticket),
        ),
        (
            E2bRoute::ConnectV2,
            "POST",
            "/v2/sandboxes/{sandboxID}/connect",
            Some(RateGroup::Ticket),
        ),
        (
            E2bRoute::SetTimeout,
            "POST",
            "/sandboxes/{sandboxID}/timeout",
            Some(RateGroup::Mutate),
        ),
        (
            E2bRoute::Metrics,
            "GET",
            "/sandboxes/{sandboxID}/metrics",
            Some(RateGroup::Read),
        ),
    ];
    assert_eq!(rows.len(), E2bRoute::ALL.len());
    for (route, method, path, group) in rows {
        assert_eq!(route.method(), method);
        assert_eq!(route.path(), path);
        assert_eq!(route.rate_group(Some(sandbox)), group);
        assert_eq!(route.names_sandbox(), path.contains("{sandboxID}"));
    }
    assert_eq!(E2bRoute::Pause.rate_group(None), None);
}

#[test]
fn every_route_is_an_operation_of_the_document() {
    let document = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../specs/openapi/e2b.yaml"
    ))
    .unwrap();
    for route in E2bRoute::ALL {
        assert!(
            document.contains(&format!("  {}:\n", route.path())),
            "{} is not a path of the document",
            route.path()
        );
        assert!(
            document.contains(&format!("operationId: {}\n", route.operation_id())),
            "{} is not an operation of the document",
            route.operation_id()
        );
    }
}

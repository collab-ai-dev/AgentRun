use agentrun_api::models::{DataPlane, data_plane};

use super::*;

const SANDBOX: &str = "ar1-t0a1b2c3-0000000000000000000000001-n0000001";

fn record() -> Sandbox {
    Sandbox {
        sandbox_id: SANDBOX.to_string(),
        ..Sandbox::default()
    }
}

fn error_with(code: &str) -> Error {
    crate::client::answer_error(
        503,
        &http::HeaderMap::new(),
        serde_json::json!({"code": code, "message": "m", "retryable": true, "request_id": "r"})
            .to_string()
            .as_bytes(),
    )
}

#[test]
fn a_create_s_record_names_its_data_plane_and_first_ticket() {
    let mut sandbox = record();
    assert!(DataPlaneTarget::from_record(&sandbox).unwrap().is_none());
    sandbox.data_plane = Some(DataPlane::new(
        data_plane::Mode::Redirect,
        "http://10.0.0.7:8443".to_string(),
        data_plane::Protocol::SandboxVsockHttpUpgradeV1,
    ));
    assert!(DataPlaneTarget::from_record(&sandbox).unwrap().is_none());
    sandbox.connect_ticket = Some("atk1.payload.signature".to_string());
    sandbox.ticket_expires_at = Some(now_ms() + 300_000);
    let target = DataPlaneTarget::from_record(&sandbox).unwrap().unwrap();
    assert_eq!(target.sandbox_id.to_string(), SANDBOX);
    assert_eq!(target.endpoint.to_string(), "http://10.0.0.7:8443");
    assert_eq!(target.ticket(), "atk1.payload.signature");
    assert!(target.fresh());
    let text = format!("{target:?}");
    assert!(!text.contains("atk1"), "{text}");
}

#[test]
fn a_ticket_near_its_end_is_not_fresh() {
    let id = SandboxId::parse(SANDBOX).unwrap();
    let endpoint = Endpoint::parse("http://127.0.0.1:1").unwrap();
    let target = DataPlaneTarget::new(id, endpoint.clone(), "t", now_ms() + 10_000);
    assert!(!target.fresh());
    let target = DataPlaneTarget::new(id, endpoint, "t", 0);
    assert!(!target.fresh());
}

#[test]
fn a_record_without_a_data_plane_has_no_owner_endpoint() {
    let error = owner_endpoint(&record()).unwrap_err();
    assert!(error.to_string().contains("names no data plane"), "{error}");
    let mut sandbox = record();
    sandbox.sandbox_id = "not-an-id".to_string();
    sandbox.data_plane = Some(DataPlane::default());
    sandbox.connect_ticket = Some("t".to_string());
    sandbox.ticket_expires_at = Some(1);
    assert!(DataPlaneTarget::from_record(&sandbox).is_err());
}

#[test]
fn an_expired_ticket_and_an_unreachable_owner_are_refreshed() {
    assert_eq!(
        refresh_for(&error_with("capability_expired")),
        Refresh::Ticket
    );
    assert_eq!(
        refresh_for(&error_with("owner_unavailable")),
        Refresh::Owner
    );
    assert_eq!(refresh_for(&error_with("route_closed")), Refresh::Nothing);
    assert_eq!(
        refresh_for(&error_with("invalid_capability")),
        Refresh::Nothing
    );
}

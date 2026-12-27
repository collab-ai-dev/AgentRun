//! The public ingress end to end, against fake owners and a fake control plane: every data-plane
//! error answer, ticket checks, forwarding with signed metadata, `not_here` fallback, connection
//! limits, drain, and an upgrade relayed byte for byte.

#![allow(clippy::unwrap_used, clippy::expect_used)]

mod support;

use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use support::*;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::Notify;

const HOST: &str = "ingress.example.com";

fn sdk_host(port: u16) -> String {
    format!("{port}-{ID}.{SDK_DOMAIN}")
}

/// A cell with one owner the sandbox's tag names.
async fn one_owner(options: Options) -> (Harness, FakeOwner) {
    let owner = fake_owner().await;
    let control = FakeControl::default();
    control.route_tag_to(&owner.origin());
    (start(control, options).await, owner)
}

fn bounds(body_idle: u64, head: u64) -> agentrun_relay::HeadBounds {
    agentrun_relay::HeadBounds {
        body_idle: Duration::from_millis(body_idle),
        head: Duration::from_millis(head),
    }
}

fn assert_refusal(raw: &Raw, status: u16, code: &str) {
    let retryable = matches!(
        code,
        "connection_limit" | "restoring" | "owner_unavailable" | "route_closed"
    );
    assert_refused(raw, status, code, retryable);
}

/// A refusal on the SDK origin: in the SDK's words, with the native code beside.
fn assert_sdk_refusal(raw: &Raw, status: u16, code: serde_json::Value, native: &str) {
    assert_eq!(raw.status, status, "{raw:?}");
    let body = raw.json();
    assert_eq!(body["code"], code, "{raw:?}");
    assert_eq!(body["agentrun_code"], native, "{raw:?}");
    assert_eq!(raw.header("x-agentrun-code"), Some(native));
    assert_eq!(raw.header("content-type"), Some("application/json"));
    assert!(body["request_id"].is_string());
}

fn assert_refused(raw: &Raw, status: u16, code: &str, retryable: bool) {
    assert_eq!(raw.status, status, "{raw:?}");
    let body = raw.json();
    assert_eq!(body["code"], code, "{raw:?}");
    assert_eq!(body["retryable"], retryable, "{code}");
    assert!(
        body["request_id"]
            .as_str()
            .is_some_and(|id| id.len() == 32 && id.bytes().all(|b| b.is_ascii_hexdigit())),
        "{body}"
    );
    assert!(!body["message"].as_str().unwrap().is_empty());
    if retryable {
        assert_eq!(raw.header("retry-after"), Some("1"), "{code}");
        assert_eq!(body["retry_after_ms"], 1000);
    } else {
        assert_eq!(raw.header("retry-after"), None, "{code}");
    }
    assert_eq!(raw.header("content-type"), Some("application/json"));
}

#[tokio::test]
async fn the_path_origin_forwards_with_sealed_metadata_and_keeps_the_ticket_in_a_cookie() {
    let (h, owner) = one_owner(Options {
        trusted: vec!["127.0.0.0/8".parse().unwrap()],
        ..Options::default()
    })
    .await;
    let token = ticket(ID, 8080);
    let raw = get(
        h.address,
        HOST,
        &path_target(8080, "/api/items?x=1", &token),
        &[
            "Cookie: theme=dark",
            "Authorization: Bearer guest-app-token",
            "X-Forwarded-For: 198.51.100.7, 127.0.0.2",
            "X-Agentrun-Forwarded-For: 6.6.6.6",
            "X-Agentrun-Capability: forged",
        ],
    )
    .await;
    assert_eq!(raw.status, 200, "{raw:?}");
    let seen = owner.last();
    assert_eq!(
        seen.target,
        format!("/internal/v1/ingress/{ID}/8080/api/items?x=1")
    );
    assert!(
        seen.sealed,
        "the owner opens the metadata with the shared key"
    );
    let h_ = |name: &str| {
        seen.headers
            .get_all(name)
            .iter()
            .map(|v| v.to_str().unwrap().to_owned())
            .collect::<Vec<_>>()
    };
    assert_eq!(h_("x-agentrun-capability"), vec![token.clone()]);
    assert_eq!(
        h_("x-agentrun-forwarded-for"),
        vec!["198.51.100.7".to_owned()]
    );
    assert_eq!(h_("x-agentrun-forwarded-proto"), vec!["https".to_owned()]);
    assert_eq!(h_("x-agentrun-forwarded-at").len(), 1);
    assert_eq!(h_("x-agentrun-forwarded-signature").len(), 1);
    assert!(h_("cookie").is_empty(), "every cookie is removed");
    assert!(h_("x-forwarded-for").is_empty(), "the owner regenerates it");
    assert_eq!(
        h_("authorization"),
        vec!["Bearer guest-app-token".to_owned()]
    );
    assert_eq!(h_("host"), vec![HOST.to_owned()]);
    let cookie = raw.header("set-cookie").unwrap();
    assert!(cookie.starts_with(&format!(
        "__Secure-agentrun-cap={token}; Path=/sandbox/{ID}/8080/; Max-Age="
    )));
    for attribute in ["HttpOnly", "Secure", "SameSite=Lax"] {
        assert!(cookie.contains(attribute), "{cookie}");
    }
    // The cookie alone carries the ticket from then on.
    let raw = get(
        h.address,
        HOST,
        &format!("/sandbox/{ID}/8080/next"),
        &[&format!("Cookie: a=1; __Secure-agentrun-cap={token}")],
    )
    .await;
    assert_eq!(raw.status, 200);
    assert!(raw.header("set-cookie").is_none());
    assert_eq!(
        owner.last().target,
        format!("/internal/v1/ingress/{ID}/8080/next")
    );
    assert!(owner.last().headers.get("cookie").is_none());
}

#[tokio::test]
async fn the_sdk_origin_takes_its_ticket_from_x_access_token() {
    let (h, owner) = one_owner(Options::default()).await;
    let token = ticket(ID, 49983);
    let raw = post(
        h.address,
        &sdk_host(49983),
        "/files?path=/tmp/x",
        &[&format!("X-Access-Token: {token}"), "Cookie: c=1"],
        "payload",
    )
    .await;
    assert_eq!(raw.status, 200, "{raw:?}");
    assert_eq!(raw.body, b"payload");
    let seen = owner.last();
    assert_eq!(
        seen.target,
        format!("/internal/v1/ingress/{ID}/49983/files?path=/tmp/x")
    );
    assert!(seen.sealed);
    assert!(seen.headers.get("x-access-token").is_none());
    assert!(seen.headers.get("cookie").is_none());
    assert_eq!(
        seen.headers.get("x-agentrun-capability").unwrap(),
        token.as_str()
    );
    assert_eq!(seen.body, "payload");
    assert_eq!(
        seen.headers.get("x-agentrun-forwarded-for").unwrap(),
        "127.0.0.1",
        "an untrusted peer is the client"
    );
}

#[tokio::test]
async fn the_sdk_origin_keeps_its_ticket_to_its_header_and_its_port() {
    let (h, owner) = one_owner(Options::default()).await;
    let token = format!("X-Access-Token: {}", ticket(ID, 8080));
    let host = sdk_host(8080);

    // The guest's own credential is not the ingress's to judge: the node removes it.
    let raw = get(
        h.address,
        &host,
        "/",
        &[&token, "Authorization: Basic dTpw"],
    )
    .await;
    assert_eq!(raw.status, 200, "{raw:?}");
    assert_eq!(owner.last().headers["authorization"], "Basic dTpw");
    assert_eq!(raw.header("set-cookie"), None);

    let raw = get(h.address, &sdk_host(9090), "/", &[&token]).await;
    assert_sdk_refusal(
        &raw,
        403,
        "permission_denied".into(),
        "capability_scope_denied",
    );
    let cap = format!("/?cap={}", ticket(ID, 8080));
    for target in ["/a/../b", "/a/%2e%2e/b", &cap] {
        let raw = get(h.address, &host, target, &[&token]).await;
        assert_sdk_refusal(
            &raw,
            400,
            "invalid_argument".into(),
            "invalid_ingress_request",
        );
        assert_eq!(raw.header("set-cookie"), None);
    }
    assert_eq!(owner.count(), 1);
}

/// A length and a transfer coding on one request are how a request hides behind another. The
/// coding decides, and the connection ends with the answer, so that what follows is no request.
#[tokio::test]
async fn a_request_with_a_length_and_a_coding_is_the_last_of_its_connection() {
    let (h, owner) = one_owner(Options::default()).await;
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let (length, coding) = ("Content-Length: 5\r\n", "Transfer-Encoding: chunked\r\n");
    for (nth, framing) in [[length, coding].concat(), [coding, length].concat()]
        .iter()
        .enumerate()
    {
        let hidden = format!("GET {target} HTTP/1.1\r\nHost: {HOST}\r\n\r\n");
        let request = format!(
            "POST {target} HTTP/1.1\r\nHost: {HOST}\r\n{framing}\r\n3\r\nabc\r\n0\r\n\r\n{hidden}"
        );
        // Reads to the end of the connection.
        let raw = send_raw(h.address, request.as_bytes()).await;
        assert_eq!(raw.status, 200, "{raw:?}");
        assert_eq!(raw.body, b"abc", "the coding's body and no second answer");
        assert_eq!(owner.count(), nth + 1, "the owner sees one request");
        assert_eq!(owner.last().body, "abc");
        assert!(owner.last().headers.get("content-length").is_none());
    }
}

#[tokio::test]
async fn malformed_requests_answer_invalid_ingress_request() {
    let (h, owner) = one_owner(Options::default()).await;
    let token = ticket(ID, 8080);
    let cap = format!("cap={token}");
    let cases: Vec<String> = vec![
        format!("GET /nope HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"),
        format!("GET /sandbox/{ID}/0/?{cap} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"),
        format!(
            "GET /sandbox/bad-id/80/?{cap} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"
        ),
        format!(
            "GET /sandbox/{ID}/8080/../../x?{cap} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"
        ),
        format!(
            "GET /sandbox/{ID}/8080/?{cap}&{cap} HTTP/1.1\r\nHost: {HOST}\r\nConnection: close\r\n\r\n"
        ),
        format!(
            "GET /sandbox/{ID}/8080/?{cap} HTTP/1.1\r\nHost: {HOST}\r\nHost: other\r\nConnection: close\r\n\r\n"
        ),
        format!(
            "GET /sandbox/{ID}/8080/?{cap} HTTP/1.1\r\nHost: {HOST}\r\nAuthorization: a\r\nAuthorization: b\r\nConnection: close\r\n\r\n"
        ),
        format!(
            "GET /sandbox/{ID}/8080/?{cap} HTTP/1.1\r\nHost: {HOST}\r\nConnection: Upgrade, close\r\nUpgrade: websocket\r\n\r\n"
        ),
        format!(
            "GET /files?{cap} HTTP/1.1\r\nHost: {}\r\nX-Access-Token: {token}\r\nConnection: close\r\n\r\n",
            sdk_host(8080)
        ),
        format!(
            "GET /files HTTP/1.1\r\nHost: {}\r\nX-Access-Token: {token}\r\nX-Access-Token: {token}\r\nConnection: close\r\n\r\n",
            sdk_host(8080)
        ),
        format!(
            "GET /files HTTP/1.1\r\nHost: {}\r\nX-Access-Token: {}\r\nConnection: Upgrade, close\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n",
            sdk_host(49983),
            ticket(ID, 49983)
        ),
        format!(
            "GET /sandbox/{ID}/8080/?{cap} HTTP/1.1\r\nHost: {HOST}\r\nX-Big: {}\r\nConnection: close\r\n\r\n",
            "x".repeat(70 * 1024)
        ),
    ];
    for request in cases {
        let raw = send_raw(h.address, request.as_bytes()).await;
        if request.contains(SDK_DOMAIN) {
            assert_sdk_refusal(
                &raw,
                400,
                "invalid_argument".into(),
                "invalid_ingress_request",
            );
        } else {
            assert_refusal(&raw, 400, "invalid_ingress_request");
        }
    }
    assert_eq!(owner.count(), 0, "nothing malformed reaches an owner");
}

#[tokio::test]
async fn ticket_refusals_answer_their_codes() {
    let (h, owner) = one_owner(Options::default()).await;
    let path = format!("/sandbox/{ID}/8080/");
    // No ticket.
    assert_refusal(
        &get(h.address, HOST, &path, &[]).await,
        401,
        "invalid_capability",
    );
    let sdk = get(h.address, &sdk_host(8080), "/", &[]).await;
    assert_sdk_refusal(&sdk, 401, "unauthenticated".into(), "invalid_capability");
    // A URL the SDK signed for a caller without a token says what to do instead.
    let signed = "/files?path=/a&signature=v1_x&signature_expiration=9";
    let raw = get(h.address, &sdk_host(49983), signed, &[]).await;
    assert_sdk_refusal(&raw, 401, "unauthenticated".into(), "invalid_capability");
    let message = raw.json()["message"].as_str().unwrap().to_owned();
    assert!(message.contains("files.read"), "{message}");
    // A bad signature.
    let good = ticket(ID, 8080);
    let (head, signature) = good.rsplit_once('.').unwrap();
    let flipped = format!(
        "{head}.{}{}",
        if signature.starts_with('A') { "B" } else { "A" },
        &signature[1..]
    );
    assert_refusal(
        &get(h.address, HOST, &path_target(8080, "/", &flipped), &[]).await,
        401,
        "invalid_capability",
    );
    // An unknown key, and a token of the wrong shape.
    assert_refusal(
        &get(
            h.address,
            HOST,
            &path_target(8080, "/", &foreign_ticket(8080)),
            &[],
        )
        .await,
        401,
        "invalid_capability",
    );
    assert_refusal(
        &get(
            h.address,
            HOST,
            &path_target(8080, "/", "not-a-ticket"),
            &[],
        )
        .await,
        401,
        "invalid_capability",
    );
    // Expired, past the clock skew.
    assert_refusal(
        &get(
            h.address,
            HOST,
            &path_target(8080, "/", &expired_ticket(8080)),
            &[],
        )
        .await,
        401,
        "capability_expired",
    );
    // Another claims version.
    let b64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let claims = format!(
        r#"{{"exp":{},"iat":1,"kid":"k1","port":8080,"profile":"ingress","sandbox_id":"{ID}","tenant":"t0a1b2c3","ver":2}}"#,
        now() + 600
    );
    let v2 = format!("atk1.{}.{}", b64.encode(claims), b64.encode([0u8; 64]));
    assert_refusal(
        &get(h.address, HOST, &path_target(8080, "/", &v2), &[]).await,
        401,
        "unsupported_capability_version",
    );
    // Another profile, port or sandbox.
    for token in [connect_ticket(ID), ticket(ID, 9090), ticket(OTHER_ID, 8080)] {
        assert_refusal(
            &get(h.address, HOST, &path_target(8080, "/", &token), &[]).await,
            403,
            "capability_scope_denied",
        );
    }
    // The SDK daemon's port on the path origin, even with a ticket for it.
    assert_refusal(
        &get(
            h.address,
            HOST,
            &path_target(49983, "/", &ticket(ID, 49983)),
            &[],
        )
        .await,
        403,
        "sdk_port_needs_sdk_origin",
    );
    assert_eq!(owner.count(), 0, "no refused ticket reaches an owner");
}

#[tokio::test]
async fn api_refusals_answer_their_codes_and_are_remembered() {
    for (code, status, answer, answer_status) in [
        ("not_found", 404, "not_found", 404),
        ("attempt_cancelled", 404, "not_found", 404),
        ("explicit_resume_required", 409, "owner_unresolved", 409),
        ("gone", 410, "gone", 410),
        ("restoring", 503, "restoring", 503),
        ("owner_unavailable", 503, "owner_unavailable", 503),
    ] {
        // No node holds the tag: the API server is asked.
        let control = FakeControl::default();
        control.refuse(code, status);
        let h = start(control, Options::default()).await;
        let raw = get(
            h.address,
            HOST,
            &path_target(8080, "/", &ticket(ID, 8080)),
            &[],
        )
        .await;
        assert_refusal(&raw, answer_status, answer);
        let again = get(
            h.address,
            HOST,
            &path_target(8080, "/", &ticket(ID, 8080)),
            &[],
        )
        .await;
        assert_refusal(&again, answer_status, answer);
        assert_eq!(h.control.asked(), 1, "{code} is remembered");
    }
    // No API server answers: the owner is unavailable, and nothing is remembered.
    let h = start(FakeControl::default(), Options::default()).await;
    for _ in 0..2 {
        let raw = get(
            h.address,
            HOST,
            &path_target(8080, "/", &ticket(ID, 8080)),
            &[],
        )
        .await;
        assert_refusal(&raw, 503, "owner_unavailable");
    }
    assert_eq!(h.control.asked(), 2);
}

#[tokio::test]
async fn a_marked_not_here_passes_to_the_next_candidate_and_the_answer_is_cached() {
    let birth = fake_owner().await;
    let current = fake_owner().await;
    birth.set(Behavior::NotHere);
    let control = FakeControl::default();
    control.route_tag_to(&birth.origin());
    control.answer_owner(&current.origin());
    let h = start(control, Options::default()).await;
    let raw = get(
        h.address,
        HOST,
        &path_target(8080, "/x", &ticket(ID, 8080)),
        &[],
    )
    .await;
    assert_eq!(raw.status, 200, "{raw:?}");
    assert_eq!((birth.count(), current.count()), (1, 1));
    assert_eq!(h.control.asked(), 1);
    // The route cache sends the next request straight to the owner.
    let raw = get(
        h.address,
        HOST,
        &path_target(8080, "/y", &ticket(ID, 8080)),
        &[],
    )
    .await;
    assert_eq!(raw.status, 200);
    assert_eq!((birth.count(), current.count()), (1, 2));
    assert_eq!(h.control.asked(), 1);
    assert!(raw.header("x-agentrun-owner-not-here").is_none());
}

#[tokio::test]
async fn a_guests_own_421_reaches_the_client() {
    let (h, owner) = one_owner(Options::default()).await;
    owner.set(Behavior::GuestMisdirected);
    let raw = get(
        h.address,
        HOST,
        &path_target(8080, "/", &ticket(ID, 8080)),
        &[],
    )
    .await;
    assert_eq!(raw.status, 421);
    assert_eq!(raw.body, b"the guest's own");
    assert_eq!(h.control.asked(), 0, "an unmarked 421 is no not_here");
}

#[tokio::test]
async fn an_owners_answer_passes_through_unchanged() {
    let (h, owner) = one_owner(Options::default()).await;
    owner.set(Behavior::Status(
        409,
        r#"{"code":"explicit_resume_required","message":"paused","retryable":false,"request_id":"x"}"#,
    ));
    let raw = get(
        h.address,
        HOST,
        &path_target(8080, "/", &ticket(ID, 8080)),
        &[],
    )
    .await;
    assert_eq!(raw.status, 409);
    assert_eq!(raw.code(), "explicit_resume_required");
    assert_eq!(raw.header("set-by-guest"), Some("1"));
}

/// What each owner's refusal is on the SDK origin; a guest's answer of the same shape stays.
#[tokio::test]
async fn the_sdk_origin_says_an_owners_refusal_in_the_sdks_words() {
    let (h, owner) = one_owner(Options::default()).await;
    let token = format!("X-Access-Token: {}", ticket(ID, 49983));
    let paused = r#"{"code":"explicit_resume_required","message":"paused","retryable":false,"request_id":"x"}"#;
    owner.set(Behavior::Refusal(409, "explicit_resume_required", paused));
    let raw = get(h.address, &sdk_host(49983), "/health", &[&token]).await;
    assert_sdk_refusal(&raw, 502, 502.into(), "explicit_resume_required");
    assert_eq!(raw.json()["message"], "The sandbox was not found: paused");
    assert_eq!(raw.header("x-agentrun-refused"), None);

    let closed = r#"{"code":"route_closed","message":"closed","retryable":true,"request_id":"x","retry_after_ms":1000}"#;
    owner.set(Behavior::Refusal(503, "route_closed", closed));
    let raw = get(h.address, &sdk_host(49983), "/files", &[&token]).await;
    assert_sdk_refusal(&raw, 503, "unavailable".into(), "route_closed");
    assert_eq!(raw.header("retry-after"), Some("1"));

    let refused = r#"{"code":"owner_unavailable","message":"no","retryable":true,"request_id":"01a2b31f27927657b9cac47b987b9940","retry_after_ms":1000}"#;
    owner.set(Behavior::Refusal(503, "port_closed", refused));
    let app = format!("X-Access-Token: {}", ticket(ID, 8080));
    let raw = get(h.address, &sdk_host(8080), "/", &[&app]).await;
    assert_sdk_refusal(&raw, 502, 502.into(), "owner_unavailable");

    // The path origin keeps the native body, and the mark stays between the hops.
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let raw = get(h.address, HOST, &target, &[]).await;
    assert_refusal(&raw, 503, "owner_unavailable");
    assert_eq!(raw.header("x-agentrun-refused"), None);

    owner.set(Behavior::Status(409, paused));
    let raw = get(h.address, &sdk_host(49983), "/files", &[&token]).await;
    assert_eq!(raw.status, 409);
    assert_eq!(raw.body, paused.as_bytes(), "the guest's own");
}

/// Whether a node remembers the sandbox or an API server says it: the SDK hears the same.
#[tokio::test]
async fn a_sandbox_that_is_gone_is_not_a_missing_file_on_the_sdk_origin() {
    let control = FakeControl::default();
    control.refuse("not_found", 404);
    let h = start(control, Options::default()).await;
    let token = format!("X-Access-Token: {}", ticket(ID, 49983));
    let raw = get(h.address, &sdk_host(49983), "/files?path=/a", &[&token]).await;
    assert_sdk_refusal(&raw, 502, 502.into(), "not_found");
    let message = raw.json()["message"].as_str().unwrap().to_owned();
    assert!(
        message.starts_with("The sandbox was not found"),
        "{message}"
    );
}

/// A command of the SDK to a sandbox that this replica saw archived, and that is restored on another
/// node now: the node of its ID says that it is not there, and the command goes on to the other.
#[tokio::test]
async fn a_small_body_that_went_to_the_wrong_node_goes_on_to_the_right_one() {
    let birth = fake_owner().await;
    let current = fake_owner().await;
    birth.set(Behavior::NotHereAfterBody);
    let control = FakeControl::default();
    control.route_tag_to(&birth.origin());
    control.refuse("explicit_resume_required", 409);
    let h = start(control, Options::default()).await;
    let target = path_target(8080, "/run", &ticket(ID, 8080));
    let refused = get(h.address, HOST, &target, &[]).await;
    assert_refused(&refused, 409, "owner_unresolved", false);
    h.control.answer_owner(&current.origin());
    tokio::time::sleep(agentrun_dp_ingress::ARCHIVED_MEMORY).await;
    let raw = post(h.address, HOST, &target, &[], "a command").await;
    assert_eq!(raw.status, 200, "{raw:?}");
    assert_eq!((birth.count(), current.count()), (2, 1));
    assert_eq!(birth.last().body, "a command");
    assert_eq!(current.last().body, "a command");
}

#[tokio::test]
async fn a_large_body_that_went_to_the_wrong_node_is_not_sent_again() {
    let birth = fake_owner().await;
    let current = fake_owner().await;
    birth.set(Behavior::NotHereAfterBody);
    let control = FakeControl::default();
    control.route_tag_to(&birth.origin());
    control.answer_owner(&current.origin());
    let h = start(control, Options::default()).await;
    let large = "a".repeat(agentrun_dp_ingress::KEPT_BYTES + 1);
    let raw = post(
        h.address,
        HOST,
        &path_target(8080, "/upload", &ticket(ID, 8080)),
        &[],
        &large,
    )
    .await;
    assert_refusal(&raw, 503, "owner_unavailable");
    assert_eq!(birth.count(), 1);
    assert_eq!(birth.last().body, large);
    assert_eq!(current.count(), 0, "the request is never sent again");
    assert_eq!(
        h.control.asked(),
        1,
        "the owner is found for the client's retry"
    );
    // The retry goes to the owner the API server named, and asks it no second time.
    let raw = post(
        h.address,
        HOST,
        &path_target(8080, "/upload", &ticket(ID, 8080)),
        &[],
        "again",
    )
    .await;
    assert_eq!(raw.status, 200);
    assert_eq!(current.count(), 1);
    assert_eq!(h.control.asked(), 1);
}

#[tokio::test]
async fn an_unreachable_owner_passes_to_the_next_candidate() {
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_origin = format!("http://{}", dead.local_addr().unwrap());
    drop(dead);
    let current = fake_owner().await;
    let control = FakeControl::default();
    control.route_tag_to(&dead_origin);
    control.answer_owner(&current.origin());
    let h = start(control, Options::default()).await;
    let raw = post(
        h.address,
        HOST,
        &path_target(8080, "/", &ticket(ID, 8080)),
        &[],
        "kept",
    )
    .await;
    assert_eq!(raw.status, 200, "{raw:?}");
    assert_eq!(current.last().body, "kept", "the body was taken back whole");
}

/// The origin of a port that nothing listens on.
fn dead_origin() -> String {
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    format!("http://{}", dead.local_addr().unwrap())
}

#[tokio::test]
async fn a_kept_route_to_a_dead_owner_gives_way_to_what_the_api_server_says() {
    let (birth, first, second) = (fake_owner().await, dead_origin(), fake_owner().await);
    birth.set(Behavior::NotHere);
    let control = FakeControl::default();
    control.route_tag_to(&birth.origin());
    control.answer_owner(&first);
    let h = start(control, Options::default()).await;
    let target = path_target(8080, "/", &ticket(ID, 8080));
    // The API server's answer is out of date.
    assert_eq!(get(h.address, HOST, &target, &[]).await.status, 503);
    h.control.answer_owner(&second.origin());
    let raw = get(h.address, HOST, &target, &[]).await;
    assert_eq!(raw.status, 200, "{raw:?}");
    let asked = h.control.asked();
    for _ in 0..3 {
        assert_eq!(get(h.address, HOST, &target, &[]).await.status, 200);
    }
    assert_eq!(h.control.asked(), asked, "the new route is kept");
    assert_eq!(second.count(), 4);
}

#[tokio::test]
async fn a_node_that_drops_every_packet_costs_one_connect_bound() {
    // A listener whose backlog is full answers no handshake.
    let socket = tokio::net::TcpSocket::new_v4().unwrap();
    socket.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let full = socket.listen(1).unwrap();
    let address = full.local_addr().unwrap();
    let mut waiting = Vec::new();
    while let Ok(Ok(stream)) = tokio::time::timeout(
        Duration::from_millis(200),
        tokio::net::TcpStream::connect(address),
    )
    .await
    {
        waiting.push(stream);
        assert!(waiting.len() < 1_000, "the backlog has no end here");
    }
    let current = fake_owner().await;
    let control = FakeControl::default();
    control.route_tag_to(&format!("http://{address}"));
    control.answer_owner(&current.origin());
    let options = Options {
        connect_timeout: Duration::from_millis(500),
        ..Options::default()
    };
    let h = start(control, options).await;
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let began = std::time::Instant::now();
    assert_eq!(get(h.address, HOST, &target, &[]).await.status, 200);
    let first = began.elapsed();
    assert!(
        first >= Duration::from_millis(500) && first < Duration::from_millis(1_000),
        "{first:?}"
    );
    let began = std::time::Instant::now();
    assert_eq!(get(h.address, HOST, &target, &[]).await.status, 200);
    assert!(began.elapsed() < Duration::from_millis(250));
}

#[tokio::test]
async fn a_failure_after_the_request_went_is_an_unknown_outcome_and_not_repeated() {
    let (h, owner) = one_owner(Options::default()).await;
    owner.set(Behavior::Hangup);
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let raw = post(h.address, HOST, &target, &[], "an order").await;
    assert_refused(&raw, 504, "outcome_unknown", false);
    assert_eq!(owner.count(), 1);
    // A method with no effect by contract may be asked again, and the client is told so.
    let raw = get(h.address, HOST, &target, &[]).await;
    assert_refused(&raw, 504, "outcome_unknown", true);
    assert_eq!(owner.count(), 2);
    assert_eq!(
        h.control.asked(),
        1,
        "an owner that did not answer is asked about before it is used again"
    );
}

#[tokio::test]
async fn a_settled_refusal_after_the_body_went_is_the_answer() {
    for (code, status, answered) in [
        ("gone", 410, "gone"),
        ("not_found", 404, "not_found"),
        ("explicit_resume_required", 409, "owner_unresolved"),
    ] {
        let (h, birth) = one_owner(Options::default()).await;
        birth.set(Behavior::NotHereAfterBody);
        h.control.refuse(code, status);
        let target = path_target(8080, "/upload", &ticket(ID, 8080));
        let raw = post(h.address, HOST, &target, &[], "the body went").await;
        assert_refused(&raw, status, answered, false);
        assert_eq!((birth.count(), h.control.asked()), (1, 1), "{code}");
    }
}

#[tokio::test]
async fn a_client_hears_that_its_sandbox_is_being_restored_and_how_long_to_wait() {
    let control = FakeControl::default();
    control.refuse("restoring", 503);
    *control.retry_after.lock() = Some(Duration::from_secs(5));
    let h = start(control, Options::default()).await;
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let raw = get(h.address, HOST, &target, &[]).await;
    assert_eq!((raw.status, raw.code().as_str()), (503, "restoring"));
    assert_eq!(raw.header("retry-after"), Some("5"));
    assert_eq!(raw.json()["retry_after_ms"], 5_000);
    tokio::time::sleep(Duration::from_millis(1_100)).await;
    let raw = get(h.address, HOST, &target, &[]).await;
    assert_eq!(
        (raw.code().as_str(), raw.header("retry-after")),
        ("restoring", Some("4"))
    );
    assert_eq!(h.control.asked(), 1);
}

/// An owner that took a request and never answered it.
async fn silent_owner() -> (Harness, FakeOwner, String) {
    let (h, owner) = one_owner(Options {
        head_bounds: bounds(1_000, 150),
        ..Options::default()
    })
    .await;
    owner.set(Behavior::Never);
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let raw = get(h.address, HOST, &target, &[]).await;
    assert_refused(&raw, 504, "outcome_unknown", true);
    assert_eq!((owner.count(), h.control.asked()), (1, 0));
    (h, owner, target)
}

#[tokio::test]
async fn a_sandbox_restored_elsewhere_is_found_after_one_silent_answer() {
    let (h, hung, target) = silent_owner().await;
    let current = fake_owner().await;
    h.control.answer_owner(&current.origin());
    for n in 1..=3 {
        let raw = get(h.address, HOST, &target, &[]).await;
        assert_eq!(raw.status, 200, "{raw:?}");
        assert_eq!((hung.count(), current.count()), (1, n));
        assert_eq!(h.control.asked(), 1, "the new owner is kept as the route");
    }
}

#[tokio::test]
async fn a_silent_owner_that_still_holds_the_sandbox_is_asked_about_once_and_used() {
    let (h, owner, target) = silent_owner().await;
    h.control.answer_owner(&owner.origin());
    for n in 2..=3 {
        let raw = get(h.address, HOST, &target, &[]).await;
        assert_refused(&raw, 504, "outcome_unknown", true);
        assert_eq!((owner.count(), h.control.asked()), (n, 1));
    }
    // One answer clears the mark, for every sandbox of the node.
    owner.set(Behavior::Echo);
    assert_eq!(get(h.address, HOST, &target, &[]).await.status, 200);
    let sibling = target_of(&sibling(1));
    assert_eq!(get(h.address, HOST, &sibling, &[]).await.status, 200);
    assert_eq!(h.control.asked(), 1);
}

#[tokio::test]
async fn a_refusal_of_the_api_server_spares_a_silent_owner_the_request() {
    let (h, owner, target) = silent_owner().await;
    h.control.refuse("gone", 410);
    let raw = get(h.address, HOST, &target, &[]).await;
    assert_refused(&raw, 410, "gone", false);
    assert_eq!(owner.count(), 1);
}

#[tokio::test]
async fn a_client_that_breaks_its_upload_is_not_held_against_the_owner() {
    let (h, owner) = one_owner(Options::default()).await;
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let mut client = tokio::net::TcpStream::connect(h.address).await.unwrap();
    let head =
        format!("POST {target} HTTP/1.1\r\nHost: {HOST}\r\nTransfer-Encoding: chunked\r\n\r\n");
    client.write_all(head.as_bytes()).await.unwrap();
    client
        .write_all(b"4\r\ndata\r\nnot a length\r\n")
        .await
        .unwrap();
    let raw = read_raw(&mut client).await;
    assert!(raw.status >= 400, "{raw:?}");
    assert!(h.ingress.owners().peers().is_empty());
    assert_eq!(get(h.address, HOST, &target, &[]).await.status, 200);
    assert_eq!(h.control.asked(), 0);
    drop(owner);
}

#[tokio::test]
async fn a_late_owner_answer_times_out() {
    let (h, owner) = one_owner(Options {
        head_bounds: bounds(1_000, 200),
        ..Options::default()
    })
    .await;
    owner.set(Behavior::Slow(Duration::from_secs(3)));
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let raw = get(h.address, HOST, &target, &[]).await;
    assert_refused(&raw, 504, "outcome_unknown", true);
    let raw = post(h.address, HOST, &target, &[], "an order").await;
    assert_refused(&raw, 504, "outcome_unknown", false);
}

/// Sends a request head and a body of `frames` pieces, one each `every`, of `declared` bytes.
async fn slow_upload(
    address: std::net::SocketAddr,
    declared: usize,
    frames: usize,
    every: Duration,
) -> (Raw, Duration) {
    let started = std::time::Instant::now();
    let target = path_target(8080, "/upload", &ticket(ID, 8080));
    let mut stream = tokio::net::TcpStream::connect(address).await.unwrap();
    let head = format!(
        "POST {target} HTTP/1.1\r\nHost: {HOST}\r\nContent-Length: {declared}\r\nConnection: close\r\n\r\n"
    );
    stream.write_all(head.as_bytes()).await.unwrap();
    for _ in 0..frames {
        tokio::time::sleep(every).await;
        stream.write_all(b"0123456789").await.unwrap();
    }
    let raw = read_raw(&mut stream).await;
    (raw, started.elapsed())
}

#[tokio::test]
async fn an_upload_longer_than_every_bound_gets_its_answer() {
    // The upload takes two seconds. Each bound is as near to that as it can be, so that a host
    // that stands still for a moment is no failure.
    let (h, owner) = one_owner(Options {
        head_bounds: bounds(1_700, 1_700),
        connect_timeout: Duration::from_millis(1_700),
        ..Options::default()
    })
    .await;
    owner.set(Behavior::Slow(Duration::from_millis(100)));
    let (raw, _) = slow_upload(h.address, 100, 10, Duration::from_millis(200)).await;
    assert_eq!(raw.status, 200, "{raw:?}");
    assert_eq!(raw.body.len(), 100);
}

#[tokio::test]
async fn an_upload_that_stands_still_ends_one_idle_bound_after_its_last_piece() {
    let (h, _owner) = one_owner(Options {
        head_bounds: bounds(500, 5_000),
        ..Options::default()
    })
    .await;
    let (raw, elapsed) = slow_upload(h.address, 100, 3, Duration::from_millis(100)).await;
    assert_refused(&raw, 504, "outcome_unknown", false);
    assert!(
        raw.json()["message"]
            .as_str()
            .unwrap()
            .contains("stood still")
    );
    assert!(elapsed >= Duration::from_millis(800), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(1_500), "{elapsed:?}");
}

#[tokio::test]
async fn an_owner_that_never_answers_ends_at_the_head_bound() {
    let (h, owner) = one_owner(Options {
        head_bounds: bounds(5_000, 300),
        connect_timeout: Duration::from_millis(100),
        ..Options::default()
    })
    .await;
    owner.set(Behavior::Never);
    let started = std::time::Instant::now();
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let raw = get(h.address, HOST, &target, &[]).await;
    assert_refused(&raw, 504, "outcome_unknown", true);
    let elapsed = started.elapsed();
    assert!(elapsed >= Duration::from_millis(300), "{elapsed:?}");
    assert!(elapsed < Duration::from_millis(900), "{elapsed:?}");
    assert_eq!(owner.count(), 1);
}

#[tokio::test]
async fn a_not_here_before_the_first_piece_of_a_slow_body_passes_the_whole_body_on() {
    let birth = fake_owner().await;
    let current = fake_owner().await;
    birth.set(Behavior::NotHere);
    let control = FakeControl::default();
    control.route_tag_to(&birth.origin());
    control.answer_owner(&current.origin());
    let h = start(control, Options::default()).await;
    let (raw, _) = slow_upload(h.address, 10, 1, Duration::from_millis(200)).await;
    assert_eq!(raw.status, 200, "{raw:?}");
    assert_eq!((birth.count(), current.count()), (1, 1));
    assert_eq!(current.last().body, "0123456789");
}

#[tokio::test]
async fn a_post_that_reached_no_owner_may_be_sent_again() {
    let dead = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let dead_origin = format!("http://{}", dead.local_addr().unwrap());
    drop(dead);
    let control = FakeControl::default();
    control.route_tag_to(&dead_origin);
    let h = start(control, Options::default()).await;
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let raw = post(h.address, HOST, &target, &[], "an order").await;
    assert_refusal(&raw, 503, "owner_unavailable");
}

#[tokio::test]
async fn the_connection_limit_answers_429() {
    let (h, owner) = one_owner(Options {
        admission: relays(1),
        ..Options::default()
    })
    .await;
    let release = Arc::new(Notify::new());
    owner.set(Behavior::Held(Arc::clone(&release)));
    let address = h.address;
    let first = tokio::spawn(async move {
        get(
            address,
            HOST,
            &path_target(8080, "/", &ticket(ID, 8080)),
            &[],
        )
        .await
    });
    while owner.count() == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let refused = get(
        h.address,
        HOST,
        &path_target(8080, "/", &ticket(ID, 8080)),
        &[],
    )
    .await;
    assert_refusal(&refused, 429, "connection_limit");
    release.notify_one();
    assert_eq!(first.await.unwrap().status, 200);
    owner.set(Behavior::Echo);
    // The permit comes back with the answer's end.
    let mut status = 0;
    for _ in 0..100 {
        status = get(
            h.address,
            HOST,
            &path_target(8080, "/", &ticket(ID, 8080)),
            &[],
        )
        .await
        .status;
        if status != 429 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    assert_eq!(status, 200);
}

#[tokio::test]
async fn health_answers_on_the_public_listener_but_not_on_the_sdk_origin() {
    let (h, owner) = one_owner(Options::default()).await;
    assert_eq!(get(h.address, HOST, "/livez", &[]).await.status, 200);
    assert_eq!(get(h.address, HOST, "/readyz", &[]).await.status, 200);
    let token = ticket(ID, 8080);
    let raw = get(
        h.address,
        &sdk_host(8080),
        "/readyz",
        &[&format!("X-Access-Token: {token}")],
    )
    .await;
    assert_eq!(raw.status, 200);
    assert_eq!(
        owner.last().target,
        format!("/internal/v1/ingress/{ID}/8080/readyz")
    );
}

#[tokio::test]
async fn the_ingress_counts_its_requests_and_exports_its_events_from_the_start() {
    static REGISTRY: agentrun_metrics::Registry = agentrun_metrics::Registry::new();
    agentrun_dp_ingress::register_metrics(&REGISTRY);
    let text = agentrun_metrics::TextEncoder::encode_to_string(&REGISTRY);
    for line in [
        "agentrun_events_total{event=\"invalid_request_id\"} ",
        "agentrun_http_requests_total{status_class=\"5xx\"} ",
        "agentrun_http_request_duration_seconds_count ",
        "agentrun_log_events_dropped_total ",
        "agentrun_ingress_refusals_total{code=\"not_found\"} ",
    ] {
        assert!(text.contains(line), "{line:?} is missing of:\n{text}");
    }
    let (h, _owner) = one_owner(Options::default()).await;
    let events = &agentrun_dp_ingress::EVENTS;
    let replaced = agentrun_dp_ingress::IngressEvent::InvalidRequestId;
    let requests = &agentrun_dp_ingress::REQUESTS;
    let (invalid, answered, refused, timed) = (
        events.count(replaced),
        requests.answered(agentrun_telemetry::StatusClass::Success),
        requests.answered(agentrun_telemetry::StatusClass::ClientError),
        requests.timed(),
    );
    assert_eq!(get(h.address, HOST, "/livez", &[]).await.status, 200);
    // No ticket: the ingress answers the request itself.
    let raw = get(
        h.address,
        &sdk_host(8080),
        "/",
        &["X-AgentRun-Request-Id: not-a-uuid"],
    )
    .await;
    assert!((400..500).contains(&raw.status), "{raw:?}");
    // Other tests of this binary answer requests too: the series only grow.
    assert!(events.count(replaced) > invalid);
    assert!(requests.answered(agentrun_telemetry::StatusClass::Success) > answered);
    assert!(requests.answered(agentrun_telemetry::StatusClass::ClientError) > refused);
    assert!(requests.timed() >= timed + 2);
}

#[tokio::test]
async fn a_draining_replica_lets_relays_finish_and_refuses_new_requests() {
    let (h, owner) = one_owner(Options::default()).await;
    let release = Arc::new(Notify::new());
    owner.set(Behavior::Held(Arc::clone(&release)));
    let address = h.address;
    let in_flight = tokio::spawn(async move {
        get(
            address,
            HOST,
            &path_target(8080, "/", &ticket(ID, 8080)),
            &[],
        )
        .await
    });
    while owner.count() == 0 {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let drain = Arc::clone(&h.drain);
    let stopping =
        tokio::spawn(async move { drain.stop(stop(0, 10_000), std::future::pending()).await });
    while h.drain.is_open() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    release.notify_one();
    assert_eq!(
        in_flight.await.unwrap().status,
        200,
        "a relay finishes during the drain"
    );
    let stopped = stopping.await.unwrap();
    assert_eq!(stopped.ended, 0);
    assert!(
        tokio::net::TcpStream::connect(h.address).await.is_err(),
        "admission is closed"
    );
}

#[tokio::test]
async fn an_upgrade_is_relayed_end_to_end() {
    let (h, owner) = one_owner(Options::default()).await;
    owner.set(Behavior::Upgrade);
    let token = ticket(ID, 8080);
    let mut stream = tokio::net::TcpStream::connect(h.address).await.unwrap();
    let request = format!(
        "GET /sandbox/{ID}/8080/ws?cap={token} HTTP/1.1\r\nHost: {HOST}\r\nConnection: Upgrade\r\nUpgrade: websocket\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n"
    );
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut head = Vec::new();
    let mut byte = [0u8; 1];
    while !head.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut byte).await.unwrap();
        head.push(byte[0]);
    }
    let head = String::from_utf8(head).unwrap();
    assert!(head.starts_with("HTTP/1.1 101"), "{head}");
    let lower = head.to_ascii_lowercase();
    assert!(lower.contains("upgrade: websocket"), "{head}");
    assert!(
        lower.contains("sec-websocket-accept: s3pplmbitxaq9kygzzhzrbk+xoo="),
        "{head}"
    );
    assert!(
        lower.contains("set-cookie: __secure-agentrun-cap="),
        "{head}"
    );
    let seen = owner.last();
    assert_eq!(seen.target, format!("/internal/v1/ingress/{ID}/8080/ws"));
    assert!(seen.sealed);
    let id = seen.headers[REQUEST_ID].to_str().unwrap();
    assert!(lower.contains(&format!("{REQUEST_ID}: {id}")), "{head}");
    assert_eq!(seen.headers.get("upgrade").unwrap(), "websocket");
    assert_eq!(
        seen.headers.get("sec-websocket-key").unwrap(),
        "dGhlIHNhbXBsZSBub25jZQ=="
    );
    for message in [&b"hello"[..], &b"over the bridge"[..]] {
        stream.write_all(message).await.unwrap();
        let mut echoed = vec![0u8; message.len()];
        tokio::time::timeout(Duration::from_secs(5), stream.read_exact(&mut echoed))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(echoed, message);
    }
    drop(stream);
}

#[tokio::test]
async fn every_answer_names_the_request_the_owner_saw() {
    let (h, owner) = one_owner(Options::default()).await;
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let given = "0190f000aaaa7bbb8ccc000000000009";
    let mut seen = Vec::new();
    for asked in [None, Some(given), Some("not-an-id")] {
        let header = asked.map(|id| format!("{REQUEST_ID}: {id}"));
        let headers: Vec<&str> = header.iter().map(String::as_str).collect();
        let raw = get(h.address, HOST, &target, &headers).await;
        assert_eq!(raw.status, 200, "{raw:?}");
        let id = owner.last().headers[REQUEST_ID]
            .to_str()
            .unwrap()
            .to_owned();
        assert_eq!(
            raw.all(REQUEST_ID),
            [id.as_str()],
            "one, and not the guest's"
        );
        seen.push(id);
    }
    assert_eq!(seen[1], given);
    assert_ne!(seen[2], "not-an-id");
    // A refusal names it in its header as in its body.
    let refused = get(h.address, HOST, "/nope", &[]).await;
    assert_eq!(
        refused.all(REQUEST_ID),
        [refused.json()["request_id"].as_str().unwrap()]
    );
}

#[tokio::test]
async fn a_question_for_http2_is_answered_over_http1() {
    let (h, owner) = one_owner(Options::default()).await;
    let request = format!(
        "GET {} HTTP/1.1\r\nHost: {HOST}\r\nConnection: Upgrade, HTTP2-Settings, close\r\nUpgrade: h2c\r\nHTTP2-Settings: AAMAAABkAAQAAP__\r\n\r\n",
        path_target(8080, "/", &ticket(ID, 8080))
    );
    let raw = send_raw(h.address, request.as_bytes()).await;
    assert_eq!(raw.status, 200, "{raw:?}");
    for name in ["upgrade", "http2-settings"] {
        assert!(!owner.last().headers.contains_key(name), "{name}");
    }
    let connection = owner.last().headers.get("connection").cloned();
    assert!(connection.is_none(), "{connection:?}");
}

#[tokio::test]
async fn two_ticket_cookies_reach_no_owner() {
    let (h, owner) = one_owner(Options::default()).await;
    let cookies = format!(
        "Cookie: __Secure-agentrun-cap={}; __Secure-agentrun-cap={}",
        ticket(ID, 8080),
        connect_ticket(ID)
    );
    let raw = get(
        h.address,
        HOST,
        &format!("/sandbox/{ID}/8080/"),
        &[&cookies],
    )
    .await;
    assert_refusal(&raw, 400, "invalid_ingress_request");
    assert_eq!(owner.count(), 0);
}

#[tokio::test]
async fn a_proxy_that_names_no_client_is_counted_and_served() {
    let (h, owner) = one_owner(Options {
        trusted: vec!["127.0.0.0/8".parse().unwrap()],
        ..Options::default()
    })
    .await;
    let events = &agentrun_dp_ingress::EVENTS;
    let ambiguous = agentrun_dp_ingress::IngressEvent::AmbiguousForwardedFor;
    let before = events.count(ambiguous);
    let target = path_target(8080, "/", &ticket(ID, 8080));
    let raw = get(h.address, HOST, &target, &[]).await;
    assert_eq!(raw.status, 200, "{raw:?}");
    let client = owner.last().headers["x-agentrun-forwarded-for"].clone();
    assert_eq!(client, "127.0.0.1");
    assert!(events.count(ambiguous) > before);
}

/// A `GET` as a browser sends it when a person opens the URL.
async fn open(address: std::net::SocketAddr, host: &str, target: &str) -> Raw {
    get(address, host, target, &["Sec-Fetch-Mode: navigate"]).await
}

#[tokio::test]
async fn a_browser_gets_an_origin_for_each_port_and_keeps_no_ticket_in_its_address_bar() {
    let (h, owner) = one_owner(Options {
        browser_domain: Some("apps.example.net".to_owned()),
        ..Options::default()
    })
    .await;
    let cap = ticket(ID, 8080);
    let host = format!("8080-{ID}.apps.example.net");

    let first = open(h.address, &host, &format!("/?cap={cap}&a=1")).await;
    assert_eq!(first.status, 303, "{first:?}");
    assert_eq!(first.header("location"), Some("/?a=1"));
    assert_eq!(first.header("cache-control"), Some("no-store"));
    let cookie = first.header("set-cookie").unwrap().to_owned();
    assert!(
        cookie.starts_with(&format!("__Host-agentrun-cap={cap}; Path=/; ")),
        "{cookie}"
    );
    assert!(!cookie.contains("Domain"), "{cookie}");
    assert_eq!(owner.count(), 0);

    // The page itself, and what a program sends without a redirect.
    let kept = format!("Cookie: {}", cookie.split(';').next().unwrap());
    let page = get(
        h.address,
        &host,
        "/?a=1",
        &["Sec-Fetch-Mode: navigate", &kept],
    )
    .await;
    assert_eq!(page.status, 200);
    let program = get(h.address, &host, &format!("/?cap={cap}&a=2"), &[]).await;
    assert_eq!(program.status, 200);
    let seen: Vec<_> = owner
        .seen
        .lock()
        .iter()
        .map(|seen| seen.target.clone())
        .collect();
    assert_eq!(
        seen,
        [1, 2].map(|a| format!("/internal/v1/ingress/{ID}/8080/?a={a}"))
    );

    // Neither another port's ticket nor the daemon's port is served there.
    let other = format!("8081-{ID}.apps.example.net");
    let refused = open(h.address, &other, &format!("/?cap={cap}")).await;
    assert_refusal(&refused, 403, "capability_scope_denied");
    let daemon = format!("49983-{ID}.apps.example.net");
    let refused = open(h.address, &daemon, "/").await;
    assert_refusal(&refused, 403, "sdk_port_needs_sdk_origin");

    // A URL of the path origin leads a browser there, and only with a valid ticket.
    let moved = open(h.address, HOST, &path_target(8080, "/x", &cap)).await;
    assert_eq!(moved.status, 303, "{moved:?}");
    assert_eq!(
        moved.header("location"),
        Some(format!("https://{host}/x?cap={cap}").as_str())
    );
    assert_eq!(moved.header("set-cookie"), None);
    let expired = open(
        h.address,
        HOST,
        &path_target(8080, "/x", &expired_ticket(8080)),
    )
    .await;
    assert_refusal(&expired, 401, "capability_expired");
    assert_eq!(owner.count(), 2);
}

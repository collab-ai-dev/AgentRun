use agentrun_error::DataPlaneCode;
use agentrun_ticket::ForwardingKey;
use http::{HeaderValue, Method};

use super::*;
use crate::request::Target;
use crate::support::sandbox;

const KEY: [u8; 32] = [9; 32];

fn parsed() -> Parsed {
    Parsed {
        sandbox_id: sandbox(1),
        sandbox_text: sandbox(1).to_string(),
        target: Target::Internal {
            port: 8080,
            path_and_query: "/api?x=1".into(),
        },
        upgrade: None,
        method: Method::GET,
    }
}

fn sealed(at: i64) -> HeaderMap {
    let key = ForwardingKey::new(&KEY);
    let text = sandbox(1).to_string();
    let metadata = ForwardedMetadata {
        at,
        client: "203.0.113.7",
        scheme: ForwardedScheme::Https,
        sandbox_id: &text,
        port: 8080,
        method: "GET",
        path: "/api?x=1",
        host: "app.example.com",
        ticket: "atk1.t.s",
    };
    let mut headers = HeaderMap::new();
    headers.insert(
        FORWARDED_FOR_HEADER,
        HeaderValue::from_static("203.0.113.7"),
    );
    headers.insert(FORWARDED_PROTO_HEADER, HeaderValue::from_static("https"));
    headers.insert(
        FORWARDED_AT_HEADER,
        HeaderValue::from_str(&at.to_string()).unwrap(),
    );
    headers.insert(
        FORWARDED_SIGNATURE_HEADER,
        HeaderValue::from_str(metadata.sign(&key).as_str()).unwrap(),
    );
    headers.insert(
        http::header::HOST,
        HeaderValue::from_static("app.example.com"),
    );
    headers
}

fn opened(headers: &HeaderMap, now: i64) -> Result<OpenedForwarded, Refusal> {
    open(
        headers,
        &Uri::from_static("/internal"),
        &parsed(),
        8080,
        "/api?x=1",
        "atk1.t.s",
        &ForwardingKey::new(&KEY).into(),
        now,
        30,
    )
}

#[test]
fn sealed_metadata_opens() {
    let opened = opened(&sealed(1_000), 1_010).unwrap();
    assert_eq!(opened.client, "203.0.113.7");
    assert_eq!(opened.scheme, ForwardedScheme::Https);
    assert_eq!(opened.host, "app.example.com");
}

#[test]
fn metadata_out_of_time_changed_or_repeated_is_refused() {
    let invalid = |refusal: Refusal| {
        assert_eq!(
            refusal.data_plane_code(),
            Some(DataPlaneCode::InvalidIngressRequest)
        );
    };
    invalid(opened(&sealed(1_000), 1_031).unwrap_err());
    invalid(opened(&sealed(1_000), 969).unwrap_err());
    let mut changed = sealed(1_000);
    changed.insert(
        http::header::HOST,
        HeaderValue::from_static("evil.example.com"),
    );
    invalid(opened(&changed, 1_000).unwrap_err());
    let mut repeated = sealed(1_000);
    repeated.append(FORWARDED_FOR_HEADER, HeaderValue::from_static("10.0.0.1"));
    invalid(opened(&repeated, 1_000).unwrap_err());
    let mut missing = sealed(1_000);
    missing.remove(FORWARDED_SIGNATURE_HEADER);
    invalid(opened(&missing, 1_000).unwrap_err());
    let mut scheme = sealed(1_000);
    scheme.insert(FORWARDED_PROTO_HEADER, HeaderValue::from_static("ftp"));
    invalid(opened(&scheme, 1_000).unwrap_err());
}

use http::{HeaderValue, Request, Version};

use super::*;
use crate::support::sandbox;

fn get(uri: &str) -> Request<()> {
    Request::builder().uri(uri).body(()).unwrap()
}

fn upgrade(uri: &str, protocol: &str) -> Request<()> {
    Request::builder()
        .uri(uri)
        .header("connection", "keep-alive, Upgrade")
        .header("upgrade", protocol)
        .body(())
        .unwrap()
}

#[test]
fn the_routes_parse() {
    let id = sandbox(1).to_string();
    let agent = parse(&upgrade(
        &format!("/v1/sandboxes/{id}/agent"),
        "agentrun-vsock",
    ))
    .unwrap();
    assert_eq!(agent.target, Target::Agent);
    assert_eq!(agent.sandbox_id, sandbox(1));
    let port = parse(&upgrade(
        &format!("/v1/sandboxes/{id}/ports/8080"),
        "AgentRun-Vsock",
    ))
    .unwrap();
    assert_eq!(port.target, Target::Port(8080));
    let screen = parse(&get(&format!("/v1/sandboxes/{id}/screen"))).unwrap();
    assert_eq!(screen.target, Target::Screen);
    let pointer = parse(
        &Request::post(format!("/v1/sandboxes/{id}/pointer"))
            .body(())
            .unwrap(),
    )
    .unwrap();
    assert_eq!(pointer.target, Target::Pointer);
    let internal = parse(&get(&format!(
        "/internal/v1/ingress/{id}/3000/api/items?x=1"
    )))
    .unwrap();
    assert_eq!(
        internal.target,
        Target::Internal {
            port: 3000,
            path_and_query: "/api/items?x=1".into()
        }
    );
    let root = parse(&get(&format!("/internal/v1/ingress/{id}/3000"))).unwrap();
    assert_eq!(
        root.target,
        Target::Internal {
            port: 3000,
            path_and_query: "/".into()
        }
    );
    let socket = parse(&upgrade(
        &format!("/internal/v1/ingress/{id}/3000/ws"),
        "websocket",
    ))
    .unwrap();
    assert_eq!(socket.upgrade.as_deref(), Some("websocket"));
}

#[test]
fn malformed_routes_are_invalid_requests() {
    let id = sandbox(1).to_string();
    for request in [
        get("/v1/sandboxes/nope/agent"),
        get(&format!("/v1/sandboxes/{id}/agent")),
        upgrade(&format!("/v1/sandboxes/{id}/agent"), "websocket"),
        upgrade(&format!("/v1/sandboxes/{id}/ports/0"), "agentrun-vsock"),
        upgrade(&format!("/v1/sandboxes/{id}/ports/65536"), "agentrun-vsock"),
        upgrade(&format!("/v1/sandboxes/{id}/ports/080"), "agentrun-vsock"),
        get(&format!("/v1/sandboxes/{id}/pointer")),
        upgrade(&format!("/v1/sandboxes/{id}/screen"), "agentrun-vsock"),
        upgrade(&format!("/internal/v1/ingress/{id}/80/x"), "h2c"),
        get(&format!("/v1/sandboxes/{id}/agent/extra")),
        get("/healthz"),
    ] {
        let refusal = parse(&request).unwrap_err();
        assert_eq!(
            refusal.data_plane_code(),
            Some(DataPlaneCode::InvalidIngressRequest),
            "{}",
            request.uri()
        );
    }
}

#[test]
fn an_extended_connect_stands_for_a_get_with_upgrade() {
    let id = sandbox(1).to_string();
    let mut request = Request::builder()
        .method(Method::CONNECT)
        .version(Version::HTTP_2)
        .uri(format!("https://owner/v1/sandboxes/{id}/agent"))
        .body(())
        .unwrap();
    request
        .extensions_mut()
        .insert(hyper::ext::Protocol::from_static("agentrun-vsock"));
    let parsed = parse(&request).unwrap();
    assert_eq!(parsed.method, Method::GET);
    assert_eq!(parsed.upgrade.as_deref(), Some(VSOCK_UPGRADE));

    let plain_connect = Request::builder()
        .method(Method::CONNECT)
        .uri(format!("https://owner/v1/sandboxes/{id}/agent"))
        .body(())
        .unwrap();
    assert!(parse(&plain_connect).is_err());
}

#[test]
fn the_ticket_comes_from_its_carrier() {
    let mut headers = HeaderMap::new();
    assert_eq!(
        ticket(&headers, &Target::Agent)
            .unwrap_err()
            .data_plane_code(),
        Some(DataPlaneCode::InvalidCapability)
    );
    headers.insert(AUTHORIZATION, HeaderValue::from_static("Bearer atk1.a.b"));
    assert_eq!(ticket(&headers, &Target::Agent).unwrap(), "atk1.a.b");
    headers.append(AUTHORIZATION, HeaderValue::from_static("Bearer atk1.c.d"));
    assert_eq!(
        ticket(&headers, &Target::Agent)
            .unwrap_err()
            .data_plane_code(),
        Some(DataPlaneCode::InvalidIngressRequest)
    );
    let mut basic = HeaderMap::new();
    basic.insert(AUTHORIZATION, HeaderValue::from_static("Basic abc"));
    assert_eq!(
        ticket(&basic, &Target::Screen)
            .unwrap_err()
            .data_plane_code(),
        Some(DataPlaneCode::InvalidCapability)
    );

    let internal = Target::Internal {
        port: 80,
        path_and_query: "/".into(),
    };
    let mut forwarded = basic.clone();
    assert_eq!(
        ticket(&forwarded, &internal).unwrap_err().data_plane_code(),
        Some(DataPlaneCode::InvalidCapability)
    );
    forwarded.insert(CAPABILITY_HEADER, HeaderValue::from_static("atk1.e.f"));
    assert_eq!(ticket(&forwarded, &internal).unwrap(), "atk1.e.f");
    forwarded.append(CAPABILITY_HEADER, HeaderValue::from_static("atk1.g.h"));
    assert_eq!(
        ticket(&forwarded, &internal).unwrap_err().data_plane_code(),
        Some(DataPlaneCode::InvalidIngressRequest)
    );
}

#[test]
fn what_two_servers_could_read_differently_goes_no_further_than_the_owner() {
    let at = |path: &str| {
        let uri = format!("/internal/v1/ingress/{}/8080/{path}", sandbox(1));
        Request::builder().uri(uri)
    };
    let read = |request: http::request::Builder| parse(&request.body(()).unwrap());
    for path in ["", "a/b?x=1&capability=2", "a%2Fb?q=cap", "..a/b"] {
        assert!(read(at(path)).is_ok(), "{path}");
    }
    for path in ["../9090/", "a/%2e%2E/b", ".", "a?cap=x", "a?b=1&cap"] {
        assert!(read(at(path)).is_err(), "{path}");
    }
    let twice = at("").header("content-length", "1");
    assert!(read(twice.header("content-length", "1")).is_err());
    let both = at("").header("content-length", "1");
    assert!(read(both.header("transfer-encoding", "chunked")).is_err());
}

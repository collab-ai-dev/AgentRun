use agentrun_error::{BodyCode, DataPlaneCode as C};

use super::*;

fn refused(code: C) -> Refused {
    Refused {
        code,
        message: "why".to_owned(),
        retryable: code.retryable(),
        retry_after: code.fixed_retry_after_secs().map(HeaderValue::from),
        port_closed: false,
    }
}

async fn said(refused: Refused, port: u16) -> (u16, Value, Response<()>) {
    let (parts, body) = refused.answer(Some(port), RequestId::new_v7()).into_parts();
    let body = body.collect().await.unwrap().to_bytes();
    let body: Value = serde_json::from_slice(&body).unwrap();
    (parts.status.as_u16(), body, Response::from_parts(parts, ()))
}

#[tokio::test]
async fn each_code_is_said_in_the_sdks_words() {
    for code in C::ALL {
        let (status, body, answer) = said(refused(*code), SDK_DAEMON_PORT).await;
        let (expected, spoken, begins) = match code {
            C::NotFound | C::Gone | C::OwnerUnresolved | C::ExplicitResumeRequired => {
                (502, json!(502), "The sandbox was not found: why")
            }
            C::OwnerUnavailable | C::RouteClosed | C::Restoring => {
                (503, json!("unavailable"), "why")
            }
            C::OutcomeUnknown => (504, json!("unavailable"), "why"),
            C::ConnectionLimit => (429, json!("resource_exhausted"), "why"),
            C::InvalidCapability | C::CapabilityExpired | C::UnsupportedCapabilityVersion => {
                (401, json!("unauthenticated"), "why; connect")
            }
            C::CapabilityScopeDenied | C::SdkPortNeedsSdkOrigin => {
                (403, json!("permission_denied"), "why")
            }
            C::InvalidIngressRequest => (400, json!("invalid_argument"), "why"),
            C::Unsupported | C::GuestRefused => (409, json!("failed_precondition"), "why"),
        };
        assert_eq!((status, &body["code"]), (expected, &spoken), "{code}");
        assert!(body["message"].as_str().unwrap().starts_with(begins));
        assert_eq!(body["agentrun_code"], code.as_str());
        assert_eq!(answer.headers()[CODE_HEADER], code.as_str());
        assert_eq!(
            answer.headers().contains_key(RETRY_AFTER),
            code.fixed_retry_after_secs().is_some()
        );
        let native = answer.extensions().get::<NativeStatus>().unwrap();
        assert_eq!(native.0.as_u16(), code.status().0);
    }
}

#[tokio::test]
async fn a_port_on_which_nothing_listens_is_the_guests_own_except_the_daemons() {
    let closed = Refused {
        port_closed: true,
        ..refused(C::OwnerUnavailable)
    };
    let (status, body, _) = said(closed.clone(), 8080).await;
    assert_eq!((status, &body["code"]), (502, &json!(502)));
    assert_eq!(
        body["message"],
        "The sandbox is running but port is not open"
    );
    let (status, body, _) = said(closed, SDK_DAEMON_PORT).await;
    assert_eq!((status, &body["code"]), (503, &json!("unavailable")));
}

fn owners(mark: &'static str, body: Vec<u8>) -> Response<Full<Bytes>> {
    let mut response = Response::new(Full::new(Bytes::from(body)));
    let headers = response.headers_mut();
    headers.insert(REFUSED_HEADER, HeaderValue::from_static(mark));
    headers.insert(RETRY_AFTER, HeaderValue::from(3));
    response
}

#[tokio::test]
async fn an_owners_refusal_is_read_by_its_code() {
    for code in C::ALL {
        let body = ErrorBody {
            code: BodyCode::DataPlane(*code),
            message: "why".to_owned(),
            retryable: true,
            request_id: "r".to_owned(),
            sandbox_ids: None,
            retry_after_ms: None,
            replicated_at_ms: None,
            reason: None,
        };
        let owners = owners(PORT_CLOSED, serde_json::to_vec(&body).unwrap());
        assert!(is_refusal(owners.headers()));
        let read = read(owners).await;
        assert_eq!((read.code, read.message.as_str()), (*code, "why"));
        assert!(read.port_closed && read.retryable);
        assert_eq!(read.retry_after.unwrap(), "3");
    }
    let unread = read(owners("gone", vec![b'x'; REFUSAL_BYTES + 1])).await;
    assert_eq!(unread.code, C::OwnerUnavailable);
    assert!(!is_refusal(&HeaderMap::new()));
}

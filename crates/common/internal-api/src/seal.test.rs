use base64::Engine as _;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;

use super::{KEYS_MAX, SealError, SealKeys};
use crate::models::{
    NodeToolkitBuildRequest, NodeToolkitFormat, NodeToolkitOwner, NodeToolkitSource,
    SealedToolkitSource,
};

fn key_text(fill: u8) -> String {
    URL_SAFE_NO_PAD.encode([fill; 32])
}

fn keys(fills: &[u8]) -> SealKeys {
    let text: Vec<String> = fills.iter().map(|f| key_text(*f)).collect();
    SealKeys::parse(&text.join("\n")).unwrap()
}

fn source() -> NodeToolkitSource {
    NodeToolkitSource {
        url: "https://tools.example.com/kit.tar?X-Amz-Signature=presigned".to_owned(),
        endpoint: Some("https://minio.example.com/?token=endpoint-secret".to_owned()),
        region: Some("eu-1".to_owned()),
        access_key_id: Some("AKIDEXAMPLE".to_owned()),
        secret_access_key: Some("wJalrXUtnFEMI-secret".to_owned()),
        session_token: Some("session-token-secret".to_owned()),
    }
}

fn build() -> NodeToolkitBuildRequest {
    NodeToolkitBuildRequest {
        operation_id: agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(7)),
        toolkit: "art1-t0a1b2c3-0190000000008000800000000000000a".to_owned(),
        tenant_id: "t0a1b2c3".to_owned(),
        source: source(),
        format: NodeToolkitFormat::Tar,
        extract: true,
        owner: NodeToolkitOwner { uid: 0, gid: 0 },
        max_image_bytes: 20 << 20,
        deadline_ms: 1_000,
        allowed_hosts: vec!["tools.example.com".to_owned()],
    }
}

/// The build as its record keeps it: no key and no query.
fn recorded() -> NodeToolkitBuildRequest {
    let mut b = build();
    b.source = NodeToolkitSource {
        url: "https://tools.example.com/kit.tar".to_owned(),
        endpoint: Some("https://minio.example.com/".to_owned()),
        region: Some("eu-1".to_owned()),
        ..NodeToolkitSource::default()
    };
    b
}

#[test]
fn a_sealed_source_opens_whole_and_its_text_holds_no_secret() {
    let held = keys(&[1]);
    let sealed = held.seal(&build()).unwrap().unwrap();
    assert_eq!(sealed.key_id.len(), 16);
    assert!(held.holds(&sealed.key_id));
    let text = serde_json::to_string(&sealed).unwrap();
    for secret in [
        "AKIDEXAMPLE",
        "wJalrXUtnFEMI-secret",
        "session-token-secret",
        "presigned",
        "endpoint-secret",
        "tools.example.com",
    ] {
        assert!(!text.contains(secret), "{secret} in {text}");
    }
    assert_eq!(held.open(&recorded(), &sealed).unwrap(), source());
}

#[test]
fn two_seals_of_one_source_differ() {
    let held = keys(&[1]);
    let a = held.seal(&build()).unwrap().unwrap();
    let b = held.seal(&build()).unwrap().unwrap();
    assert_eq!(a.key_id, b.key_id);
    assert_ne!(a.sealed, b.sealed);
}

#[test]
fn a_seal_moved_to_another_build_does_not_open() {
    let held = keys(&[1]);
    let sealed = held.seal(&build()).unwrap().unwrap();
    let mut other = recorded();
    other.operation_id = agentrun_identity::Uuid::from_bytes(u128::to_be_bytes(8));
    assert!(matches!(
        held.open(&other, &sealed),
        Err(SealError::Open { .. })
    ));
    let mut other = recorded();
    other.tenant_id = "t9a1b2c3".to_owned();
    assert!(matches!(
        held.open(&other, &sealed),
        Err(SealError::Open { .. })
    ));
    let mut other = recorded();
    other.toolkit = "art1-t0a1b2c3-0190000000008000800000000000000b".to_owned();
    assert!(matches!(
        held.open(&other, &sealed),
        Err(SealError::Open { .. })
    ));
}

#[test]
fn an_altered_or_short_seal_does_not_open() {
    let held = keys(&[1]);
    let sealed = held.seal(&build()).unwrap().unwrap();
    let mut bytes = URL_SAFE_NO_PAD.decode(&sealed.sealed).unwrap();
    let last = bytes.len() - 1;
    bytes[last] ^= 1;
    let altered = SealedToolkitSource {
        sealed: URL_SAFE_NO_PAD.encode(&bytes),
        ..sealed.clone()
    };
    assert!(matches!(
        held.open(&recorded(), &altered),
        Err(SealError::Open { .. })
    ));
    for text in ["AAAA", "not base64!", ""] {
        let short = SealedToolkitSource {
            sealed: text.to_owned(),
            ..sealed.clone()
        };
        assert!(matches!(
            held.open(&recorded(), &short),
            Err(SealError::Open { .. })
        ));
    }
}

#[test]
fn a_rotation_seals_with_the_first_key_and_opens_with_either() {
    let old = keys(&[1]);
    let rotated = keys(&[2, 1]);
    let before = old.seal(&build()).unwrap().unwrap();
    assert_eq!(rotated.open(&recorded(), &before).unwrap(), source());
    let after = rotated.seal(&build()).unwrap().unwrap();
    assert_ne!(after.key_id, before.key_id);
    assert!(matches!(
        old.open(&recorded(), &after),
        Err(SealError::UnknownKey { .. })
    ));
}

#[test]
fn no_key_seals_nothing() {
    let none = SealKeys::default();
    assert!(none.is_empty());
    assert_eq!(none.seal(&build()).unwrap(), None);
    let sealed = keys(&[1]).seal(&build()).unwrap().unwrap();
    assert!(matches!(
        none.open(&recorded(), &sealed),
        Err(SealError::UnknownKey { .. })
    ));
}

#[test]
fn a_key_text_is_refused_without_quoting_it() {
    let short = URL_SAFE_NO_PAD.encode([3_u8; 31]);
    let padded = base64::engine::general_purpose::URL_SAFE.encode([3_u8; 32]);
    for text in [
        short.as_str(),
        padded.as_str(),
        "not*base64*at*all*not*base64*at*all*not*base",
    ] {
        let error = SealKeys::parse(text).unwrap_err();
        assert!(matches!(error, SealError::KeyText { .. }), "{error:?}");
        assert!(!error.to_string().contains(text));
        assert!(!format!("{error:?}").contains(text));
    }
    assert!(matches!(
        SealKeys::parse(" \n"),
        Err(SealError::KeyCount { count: 0, .. })
    ));
    let many: Vec<String> = (0..=KEYS_MAX).map(|i| key_text(i as u8)).collect();
    assert!(matches!(
        SealKeys::parse(&many.join(" ")),
        Err(SealError::KeyCount { .. })
    ));
    assert!(matches!(
        SealKeys::parse(&format!("{} {}", key_text(4), key_text(4))),
        Err(SealError::KeyTwice { index: 2, .. })
    ));
}

#[test]
fn keys_print_their_count_only() {
    let held = keys(&[5, 6]);
    assert_eq!(held.len(), 2);
    let printed = format!("{held:?}");
    assert!(printed.contains('2'), "{printed}");
    for fill in [5, 6] {
        assert!(!printed.contains(&key_text(fill)), "{printed}");
    }
    assert_eq!(held, keys(&[5, 6]));
    assert_ne!(held, keys(&[6, 5]));
}

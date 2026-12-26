use super::*;

use agentrun_error::ErrorExt as _;

use crate::key::KeySet;
use crate::text::encode_32;
use crate::verifier::OfflineVerifier;

const SANDBOX: &str = "ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6";
const NOW: i64 = 1_767_225_600;

fn sid() -> SandboxId {
    SandboxId::parse(SANDBOX).unwrap()
}

fn kid(text: &str) -> KeyId {
    KeyId::parse(text).unwrap()
}

fn issuer() -> TicketIssuer {
    TicketIssuer::new(kid("k1"), &[1; 32])
}

#[test]
fn the_key_is_rfc_8032s() {
    // RFC 8032, section 7.1, test 1: the empty message.
    let seed: [u8; 32] =
        hex::decode("9d61b19deffd5a60ba844af492ec2cc44449c5697b326919703bac031cae7f60")
            .unwrap()
            .try_into()
            .unwrap();
    let issuer = TicketIssuer::new(kid("rfc"), &seed);
    assert_eq!(
        hex::encode(issuer.issuer_key().public_key()),
        "d75a980182b10ab7d54bfed3c964073a0ee172f3daa62325af021a68f707511a"
    );
    assert_eq!(
        hex::encode(issuer.signing.sign(b"").to_bytes()),
        "e5564300c360ac729086e2cc806e828a84877f1eb8e5d974d873e065\
         224901555fb8821590a33bacc61e39701cf9b46bd25bf5f0595bbe24655141438e7a100b"
    );
}

#[test]
fn a_seed_file_is_unpadded_base64url_with_whitespace_ignored() {
    let text = String::from_utf8(encode_32(&[1; 32]).to_vec()).unwrap();
    let from_file = TicketIssuer::from_seed_text(kid("k1"), &format!("\n  {text}\r\n")).unwrap();
    assert_eq!(from_file.issuer_key(), issuer().issuer_key());
    for bad in [
        format!("{text}="),
        text[..42].to_owned(),
        format!("{text}A"),
        format!("{}+", &text[..42]),
        String::new(),
    ] {
        assert!(matches!(
            TicketIssuer::from_seed_text(kid("k1"), &bad),
            Err(KeyError::InvalidSeed { .. })
        ));
    }
}

#[test]
fn debug_never_prints_the_seed() {
    let issuer = issuer();
    let issued = issuer.issue_connect(sid(), NOW);
    let seed_text = String::from_utf8(encode_32(&[1; 32]).to_vec()).unwrap();
    let text = format!("{issuer:?} {issued:?}");
    assert!(!text.contains(&seed_text), "{text}");
    assert!(!text.contains(&hex::encode([1u8; 32])), "{text}");
    assert!(
        !text.contains(issued.token()),
        "the token is a credential: {text}"
    );
    assert!(text.contains("k1"), "{text}");
}

#[test]
fn a_connect_ticket_lives_the_configured_lifetime() {
    let issued = issuer().issue_connect(sid(), NOW);
    assert_eq!(issued.ticket().issued_at(), NOW);
    assert_eq!(issued.expires_at(), NOW + 300);
    assert_eq!(issued.ticket().kind(), TicketKind::Connect);
    assert_eq!(issued.ticket().kid().as_str(), "k1");

    let day = issuer().with_connect_ttl_secs(86_400).unwrap();
    assert_eq!(day.connect_ttl_secs(), 86_400);
    assert_eq!(day.issue_connect(sid(), NOW).expires_at(), NOW + 86_400);
    let second = issuer().with_connect_ttl_secs(1).unwrap();
    assert_eq!(second.issue_connect(sid(), NOW).expires_at(), NOW + 1);
    for ttl in [0, 86_401, u32::MAX] {
        assert!(matches!(
            issuer().with_connect_ttl_secs(ttl),
            Err(IssueError::Lifetime { .. })
        ));
    }
}

#[test]
fn an_ingress_ticket_lives_its_request_s_lifetime_up_to_a_day() {
    let i = issuer();
    let default = i.issue_ingress(sid(), 8080, None, NOW).unwrap();
    assert_eq!(default.expires_at(), NOW + 300);
    assert_eq!(default.ticket().port(), Some(8080));
    let day = i.issue_ingress(sid(), 8080, Some(86_400), NOW).unwrap();
    assert_eq!(day.expires_at(), NOW + 86_400);
    let short = i.issue_ingress(sid(), 1, Some(1), NOW).unwrap();
    assert_eq!(short.expires_at(), NOW + 1);
    for ttl in [0, 86_401] {
        let refused = i.issue_ingress(sid(), 8080, Some(ttl), NOW).unwrap_err();
        assert!(
            matches!(refused, IssueError::Lifetime { .. }),
            "{refused:?}"
        );
        assert_eq!(refused.http_status().0, 400);
    }
    assert!(matches!(
        i.issue_ingress(sid(), 0, None, NOW),
        Err(IssueError::Port { .. })
    ));
}

#[test]
fn a_port_ticket_lives_a_working_day_or_its_request_s_lifetime() {
    let issuer = issuer();
    let life = |ttl| {
        let ticket = issuer.issue_port(sid(), 3389, ttl, 1_000);
        ticket.map(|ticket| ticket.expires_at() - 1_000)
    };
    assert_eq!(life(None).unwrap(), 28_800);
    assert_eq!(life(Some(60)).unwrap(), 60);
    assert_eq!(life(Some(86_400)).unwrap(), 86_400);
    for wrong in [0, 59, 86_401] {
        assert!(matches!(
            life(Some(wrong)),
            Err(IssueError::Lifetime { .. })
        ));
    }
    assert!(matches!(
        issuer.issue_port(sid(), 0, None, 0),
        Err(IssueError::Port { .. })
    ));
    // The daemon is reached through its own origin, which checks each request.
    assert!(matches!(
        issuer.issue_port(sid(), SDK_DAEMON_PORT, None, 0),
        Err(IssueError::DaemonPort { .. })
    ));
}

#[test]
fn a_ticket_verifies_for_its_whole_life_and_the_skew_after() {
    let i = issuer();
    let v = OfflineVerifier::new(KeySet::new([i.issuer_key()]).unwrap(), 30);
    let issued = i.issue_ingress(sid(), 8080, Some(3_600), NOW).unwrap();
    for now in [NOW - 1_000, NOW, NOW + 3_599, NOW + 3_600, NOW + 3_630] {
        assert_eq!(
            v.verify_uncached(issued.token(), now).unwrap(),
            *issued.ticket()
        );
    }
    assert!(v.verify_uncached(issued.token(), NOW + 3_631).is_err());

    // The claims name no node, run, epoch or connection limit: only the sandbox ID.
    let claims: serde_json::Value =
        serde_json::from_slice(&issued.ticket().canonical_claims()).unwrap();
    let mut names: Vec<&str> = claims
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    names.sort_unstable();
    assert_eq!(
        names,
        [
            "exp",
            "iat",
            "kid",
            "port",
            "profile",
            "sandbox_id",
            "tenant",
            "ver"
        ]
    );
}

#[test]
fn a_saturating_lifetime_never_wraps() {
    let issued = issuer().issue_connect(sid(), i64::MAX - 10);
    assert_eq!(issued.expires_at(), i64::MAX);
}

#[test]
fn tokens_are_deterministic() {
    let a = issuer().issue_connect(sid(), NOW);
    let b = issuer().issue_connect(sid(), NOW);
    assert_eq!(a.token(), b.token());
    assert!(a.token().starts_with("atk1."));
    assert_eq!(a.token().matches('.').count(), 2);
    assert_eq!(a.token().rsplit('.').next().map(str::len), Some(86));
}

#[test]
fn a_seed_s_text_reads_back_as_the_same_issuer() {
    let seed = [9u8; 32];
    let text = TicketIssuer::seed_text(&seed);
    assert_eq!(text.len(), 43);
    let read = TicketIssuer::from_seed_text(kid("k1"), &format!("{text}\n")).unwrap();
    let made = TicketIssuer::new(kid("k1"), &seed);
    assert_eq!(
        read.issuer_key().public_key(),
        made.issuer_key().public_key()
    );
}

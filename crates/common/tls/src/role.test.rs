use super::*;

fn peer(transport: Transport, certificate: bool) -> HopPeer {
    HopPeer {
        address: "127.0.0.1:9".parse().unwrap(),
        transport,
        certificate: certificate.then(|| CertificateDer::from(vec![1, 2, 3])),
        alpn: Some(b"h2".to_vec()),
    }
}

#[test]
fn roles_have_one_spelling_each() {
    for role in CallerRole::ALL {
        assert_eq!(role.as_str().parse::<CallerRole>().unwrap(), role);
        assert_eq!(role.to_string(), role.as_str());
    }
    assert!(matches!(
        "nodeControl".parse::<CallerRole>(),
        Err(Error::InvalidRole { .. })
    ));
    let mut names: Vec<_> = CallerRole::ALL.iter().map(|role| role.as_str()).collect();
    names.sort_unstable();
    names.dedup();
    assert_eq!(names.len(), CallerRole::ALL.len());
}

#[test]
fn a_platform_role_on_tls_needs_a_certificate() {
    let anonymous = peer(Transport::Tls, false);
    let verified = peer(Transport::Tls, true);
    for role in CallerRole::ALL {
        assert!(role.admitted(&verified), "{role}");
        assert_eq!(role.admitted(&anonymous), !role.is_platform(), "{role}");
    }
    assert!(CallerRole::Tenant.admitted(&anonymous));
    assert!(!CallerRole::NodeControl.admitted(&anonymous));
}

#[test]
fn a_cleartext_connection_carries_any_role() {
    let cleartext = HopPeer::cleartext("127.0.0.1:9".parse().unwrap());
    assert!(!cleartext.has_certificate());
    assert!(!cleartext.speaks_h2());
    for role in CallerRole::ALL {
        assert!(role.admitted(&cleartext));
    }
    let debug = format!("{:?}", peer(Transport::Tls, true));
    assert!(
        debug.contains("certificate: true") && debug.contains("\"h2\""),
        "{debug}"
    );
}

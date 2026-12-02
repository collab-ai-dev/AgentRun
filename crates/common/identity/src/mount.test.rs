use super::*;

fn tenant() -> TenantId {
    TenantId::parse("t0a1b2c3").unwrap()
}

fn holder() -> SandboxId {
    SandboxId::parse("ar1-t0a1b2c3-03c61udfy6vnlkxtsl9zcw6v7-n9x8y7w6").unwrap()
}

fn provider_session() -> ProviderSession<'static> {
    ProviderSession {
        provider: "s3-main",
        driver: "s3",
        volume: "bucket",
        subpath: Some("data/a"),
        access: "exclusive",
        credential: None,
        tenant: tenant(),
        holder: Some(holder()),
    }
}

#[test]
fn each_kind_derives_its_golden_id() {
    // Computed apart from this crate: the shared hash over the domain
    // `agentrun-mount-session`, the kind's text and the kind's fields.
    let dir = MountSessionId::directory("/srv/data", "read_only", tenant());
    assert_eq!(
        dir.as_str(),
        "dir-e550e3fc2ad040c9cac7d6157956207fad0319c364c0046e39305ffdecbd4c02"
    );
    assert_eq!(
        MountSessionId::socket("/run/fs.sock", "exclusive", tenant()).as_str(),
        "sock-631a4d8dbcaab10dbb815de42e2a48227e909ffcc632c97ad048e275606aabb5"
    );
    assert_eq!(
        MountSessionId::exporter(&dir, "read_only", "shared_conservative", holder()).as_str(),
        "exp-b9ce0568e7e1a23298a24e42827fea770c5b4a7a377ba50c3d01232adbd415ed"
    );
    assert_eq!(
        MountSessionId::provider(&provider_session()).as_str(),
        "prov-23b5170ba46444b75b46a4804e779989f7d91af9e4cec2691ae9b178aa718fc5"
    );
    assert_eq!(
        MountSessionId::scratch_base("ext4", 4 << 30).as_str(),
        "base-2b21fa75cb3fa675218876f19cb84a33cc1a5673c7e78db42c1d2b09d674c22c"
    );
}

#[test]
fn every_kind_has_its_prefix() {
    let ids = [
        MountSessionId::directory("/srv/data", "read_only", tenant()),
        MountSessionId::socket("/srv/data", "read_only", tenant()),
        MountSessionId::exporter(
            &MountSessionId::directory("/srv/data", "read_only", tenant()),
            "read_only",
            "shared_conservative",
            holder(),
        ),
        MountSessionId::provider(&provider_session()),
        MountSessionId::scratch_base("ext4", 1 << 30),
    ];
    for (id, kind) in ids.iter().zip(MountSessionKind::ALL) {
        assert_eq!(id.kind(), kind);
        assert!(id.as_str().starts_with(kind.prefix()), "{id}");
        assert_eq!(id.as_str().len(), kind.prefix().len() + 64);
    }
    // The kind is a field: a directory and a socket of one path are two sessions.
    assert_ne!(ids[0].as_str()[4..], ids[1].as_str()[5..]);
}

#[test]
fn a_session_is_shared_only_within_its_tenant_and_holder() {
    let other = TenantId::parse("z9y8x7w6").unwrap();
    assert_ne!(
        MountSessionId::directory("/srv/data", "read_only", tenant()),
        MountSessionId::directory("/srv/data", "read_only", other)
    );
    let shared = ProviderSession {
        holder: None,
        ..provider_session()
    };
    assert_ne!(
        MountSessionId::provider(&shared),
        MountSessionId::provider(&provider_session())
    );
    assert_eq!(
        MountSessionId::provider(&provider_session()),
        MountSessionId::provider(&provider_session()),
        "the derivation is stable"
    );
}

#[test]
fn an_absent_field_is_not_an_empty_one() {
    let absent = ProviderSession {
        subpath: None,
        ..provider_session()
    };
    let empty = ProviderSession {
        subpath: Some(""),
        ..provider_session()
    };
    assert_ne!(
        MountSessionId::provider(&absent),
        MountSessionId::provider(&empty)
    );
    // A field cannot slide into its neighbour's place.
    let subpath = ProviderSession {
        subpath: Some("x"),
        credential: None,
        ..provider_session()
    };
    let credential = ProviderSession {
        subpath: None,
        credential: Some("x"),
        ..provider_session()
    };
    assert_ne!(
        MountSessionId::provider(&subpath),
        MountSessionId::provider(&credential)
    );
}

#[test]
fn ids_parse_one_spelling() {
    let id = MountSessionId::provider(&provider_session());
    assert_eq!(MountSessionId::parse(id.as_str()).unwrap(), id);
    assert_eq!(id.as_str().parse::<MountSessionId>().unwrap(), id);
    let refused = [
        (id.as_str().to_uppercase(), Refusal::InvalidFormat),
        (
            format!("prov-{}", "A".repeat(64)),
            Refusal::InvalidCharacter,
        ),
        (format!("vol-{}", "0".repeat(64)), Refusal::InvalidFormat),
        (
            id.as_str()[..id.as_str().len() - 1].to_owned(),
            Refusal::InvalidLength,
        ),
        (format!("{id}0"), Refusal::InvalidLength),
        (String::new(), Refusal::InvalidFormat),
    ];
    for (text, refusal) in refused {
        assert_eq!(
            MountSessionId::parse(&text).unwrap_err().refusal(),
            Some(refusal),
            "{text:?}"
        );
    }
    let json = serde_json::to_string(&id).unwrap();
    assert_eq!(json, format!("\"{id}\""));
    assert_eq!(serde_json::from_str::<MountSessionId>(&json).unwrap(), id);
    assert!(serde_json::from_str::<MountSessionId>("\"dir-00\"").is_err());
}

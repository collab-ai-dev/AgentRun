use super::*;

fn tenant(text: &str) -> TenantId {
    TenantId::parse(text).unwrap()
}

#[test]
fn an_ordinal_binds_once() {
    let mut tenants = TenantDictionary::tenants();
    assert!(tenants.is_empty());
    tenants.bind(3, tenant("aaaaaaaa")).unwrap();
    tenants.bind(3, tenant("aaaaaaaa")).unwrap();
    assert!(tenants.bind(3, tenant("bbbbbbbb")).is_err());
    assert_eq!(tenants.get(3).unwrap(), &tenant("aaaaaaaa"));
    assert_eq!(tenants.len(), 1);
}

#[test]
fn unknown_and_out_of_range_ordinals_are_refused() {
    let mut tenants = TenantDictionary::tenants();
    assert!(tenants.get(0).is_err());
    tenants.bind(65_535, tenant("aaaaaaaa")).unwrap();
    assert!(tenants.get(65_534).is_err());
    assert!(tenants.bind(65_536, tenant("bbbbbbbb")).is_err());
    let mut keys = WarmKeyDictionary::warm_keys();
    keys.bind(65_535, WarmKeyText::parse("k").unwrap()).unwrap();
    assert!(keys.bind(65_536, WarmKeyText::parse("k").unwrap()).is_err());
}

#[test]
fn clearing_unbinds_everything() {
    let mut tenants = TenantDictionary::tenants();
    tenants.bind(0, tenant("aaaaaaaa")).unwrap();
    tenants.clear();
    assert!(tenants.get(0).is_err());
    tenants.bind(0, tenant("bbbbbbbb")).unwrap();
    assert_eq!(tenants.get(0).unwrap(), &tenant("bbbbbbbb"));
}

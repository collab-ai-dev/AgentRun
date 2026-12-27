use agentrun_network_policy::CanonicalPolicy;

use super::*;

/// A document of its own for each `number`, and of about `bytes` in memory.
fn document(number: usize, bytes: usize) -> wire::PolicyContent {
    let names: Vec<String> = (0..=bytes / 64)
        .map(|name| format!(r#""{name:0>30}.{number:0>4}.test""#))
        .collect();
    let json = format!(
        r#"{{"allow": {{"mode": "rules", "rules": [{{"transport": "tcp", "domains": [{}]}}]}}, "deny": []}}"#,
        names.join(",")
    );
    let policy = CanonicalPolicy::from_json(json.as_bytes()).unwrap();
    wire::PolicyContent {
        digest: policy.digest().to_string(),
        canonical: policy.canonical_bytes().into_bytes(),
    }
}

/// The bindings that something holds.
fn held(policies: &Policies) -> usize {
    let bindings = policies.bindings.values();
    bindings.filter(|held| held.strong_count() > 0).count()
}

fn footprint(content: &wire::PolicyContent) -> usize {
    content_of(content).unwrap().document().footprint()
}

fn binding(name: &str, documents: &[&wire::PolicyContent]) -> wire::PolicyBinding {
    wire::PolicyBinding {
        digest: name.into(),
        restrictions: documents.iter().map(|held| held.digest.clone()).collect(),
        has_grants: false,
        grants: vec![],
        inspection: true,
        dns: vec![],
    }
}

#[test]
fn a_policy_goes_with_its_last_user() {
    let mut policies = Policies::default();
    let mut used = Vec::new();
    for number in 0..200 {
        let content = document(number, 0);
        let name = format!("binding-{number}");
        policies.document(content.clone()).unwrap();
        policies.binding(&binding(&name, &[&content])).unwrap();
        let policy = policies.of(&name).unwrap();
        if number % 50 == 0 {
            used.push((name, policy));
        }
    }
    assert_eq!(held(&policies), BINDINGS_IN_WAIT + used.len());
    for (name, policy) in &used {
        assert!(Arc::ptr_eq(policy, &policies.of(name).unwrap()));
    }
    policies.of("binding-3").unwrap_err();
    let size = footprint(&document(0, 0));
    let documents = policies.bytes() / size;
    assert!(
        documents <= DOCUMENTS_IN_WAIT + used.len() + 1,
        "{documents}"
    );
}

#[test]
fn two_policies_share_a_document_and_one_stated_again_is_the_same() {
    let mut policies = Policies::default();
    let (common, own) = (document(1, 4_096), document(2, 0));
    for content in [&common, &own, &common] {
        policies.document(content.clone()).unwrap();
    }
    policies.binding(&binding("a", &[&common])).unwrap();
    policies.binding(&binding("b", &[&common, &own])).unwrap();
    let both = footprint(&common) + footprint(&own);
    assert_eq!(policies.bytes(), both);
    let first = policies.of("a").unwrap();
    // Its documents are gone from the wait, and what is held is not composed again.
    policies.forget_documents();
    policies.binding(&binding("a", &[&common])).unwrap();
    assert!(Arc::ptr_eq(&first, &policies.of("a").unwrap()));
    assert_eq!(policies.bytes(), both);
    // One whose documents did not come says so, where an admission asks for it.
    let absent = document(3, 0);
    policies.binding(&binding("c", &[&absent])).unwrap_err();
    let reason = policies.of("c").unwrap_err();
    assert!(reason.contains("no prepared content"), "{reason}");
}

#[test]
fn documents_past_the_bound_are_refused_and_what_waits_goes_first() {
    let (most, large) = (200_000, 10_000);
    let mut policies = Policies::within(most);
    let mut used = Vec::new();
    let mut refused = None;
    for number in 0..100 {
        let content = document(number, large);
        assert!(footprint(&content) > large);
        let name = format!("large-{number}");
        policies.document(content.clone()).unwrap();
        if let Err(reason) = policies.binding(&binding(&name, &[&content])) {
            assert_eq!(policies.of(&name).unwrap_err(), reason);
            refused = Some(number);
            break;
        }
        // Every other one is only looked at.
        if number % 2 == 0 {
            used.push(policies.of(&name).unwrap());
        }
        assert!(policies.bytes() <= most);
    }
    let refused = refused.unwrap();
    let room = most / footprint(&document(0, large));
    assert_eq!(used.len(), room, "refused at {refused}");
    // Once one is let go there is room again.
    used.pop();
    let content = document(1_000, large);
    policies.document(content.clone()).unwrap();
    policies.binding(&binding("next", &[&content])).unwrap();
}

use agentrun_internal_api::models as internal;

use super::Targets;

fn template(
    artifact: &str,
    origin: &str,
    backend: internal::NodeBackend,
) -> internal::RegisteredTemplateRef {
    internal::RegisteredTemplateRef {
        runtime: Default::default(),
        artifact_id: artifact.to_owned(),
        manifest_digest: format!("sha256:{}", "ab".repeat(32)),
        origin: origin.to_owned(),
        backend,
        startups: Vec::new(),
        level: internal::DistributionLevel::Hot,
        flat_disk: false,
        flat_memory: false,
        tools: None,
        kernel: None,
        durable_location: None,
        copies: None,
        lower_manifests: None,
    }
}

fn push(
    fence: u64,
    revision: u64,
    templates: Vec<internal::RegisteredTemplateRef>,
) -> internal::TemplateTargetPush {
    internal::TemplateTargetPush {
        fence,
        revision,
        templates,
        toolkits: None,
        tools: None,
        kernels: None,
    }
}

const SIM: internal::NodeBackend = internal::NodeBackend::Simulated;

#[test]
fn a_push_is_accepted_only_where_it_advances_and_each_entry_is_judged_alone() {
    let mut targets = Targets::default();
    let origins = vec!["origin-a".to_owned()];
    let a = "art1-t0a1b2c3-0190f000aaaa7bbb8ccc000000000001";
    let b = "art1-t0a1b2c3-0190f000aaaa7bbb8ccc000000000002";
    let c = "art1-t0a1b2c3-0190f000aaaa7bbb8ccc000000000003";
    let ack = targets
        .accept(
            push(
                1,
                1,
                vec![
                    template(a, "origin-a", SIM),
                    template(a, "origin-a", SIM),
                    template(b, "origin-a", internal::NodeBackend::Firecracker),
                    template(c, "origin-b", SIM),
                ],
            ),
            SIM,
            &origins,
        )
        .unwrap();
    assert_eq!((ack.accepted_fence, ack.accepted_revision), (1, 1));
    let reasons: Vec<_> = ack
        .refused
        .iter()
        .map(|r| (r.artifact_id.as_str(), r.reason))
        .collect();
    use internal::template_target_refusal::Reason;
    assert_eq!(
        reasons,
        vec![
            (a, Reason::Duplicate),
            (b, Reason::BackendNotLinked),
            (c, Reason::OriginNotRead)
        ]
    );
    assert_eq!(targets.templates().len(), 1);
    // The same fence and revision again, or an older one, changes nothing.
    assert!(
        targets
            .accept(push(1, 1, Vec::new()), SIM, &origins)
            .is_err()
    );
    assert_eq!(targets.templates().len(), 1);
    // A higher revision, then a higher fence at a lower revision, advance.
    targets
        .accept(push(1, 2, Vec::new()), SIM, &origins)
        .unwrap();
    assert!(targets.templates().is_empty());
    let ack = targets
        .accept(
            push(2, 1, vec![template(a, "origin-a", SIM)]),
            SIM,
            &origins,
        )
        .unwrap();
    assert_eq!((ack.accepted_fence, ack.accepted_revision), (2, 1));
    // A fence or revision of 0 is invalid.
    assert!(
        targets
            .accept(push(0, 3, Vec::new()), SIM, &origins)
            .is_err()
    );
}

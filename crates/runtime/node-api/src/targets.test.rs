use agentrun_internal_api::models as internal;

use super::{Targets, flat_memory_chains};

fn template(
    artifact: &str,
    origin: &str,
    backend: internal::NodeBackend,
) -> internal::RegisteredTemplateRef {
    internal::RegisteredTemplateRef {
        runtime: None,
        mount_slots: None,
        scratch_disks: None,
        start_vm: None,
        artifact_id: artifact.to_owned(),
        manifest_digest: format!("sha256:{}", "ab".repeat(32)),
        origin: origin.to_owned(),
        backend,
        startups: Vec::new(),
        level: internal::DistributionLevel::Hot,
        flat_disk: false,
        flat_memory: false,
        tools: None,
        kernels: None,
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
            None,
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
    // Another set under the same fence and revision, or an older one, changes nothing.
    assert!(
        targets
            .accept(push(1, 1, Vec::new()), SIM, None, &origins)
            .is_err()
    );
    assert_eq!(targets.templates().len(), 1);
    // A higher revision, then a higher fence at a lower revision, advance.
    targets
        .accept(push(1, 2, Vec::new()), SIM, None, &origins)
        .unwrap();
    assert!(targets.templates().is_empty());
    let ack = targets
        .accept(
            push(2, 1, vec![template(a, "origin-a", SIM)]),
            SIM,
            None,
            &origins,
        )
        .unwrap();
    assert_eq!((ack.accepted_fence, ack.accepted_revision), (2, 1));
    // A fence or revision of 0 is invalid.
    assert!(
        targets
            .accept(push(0, 3, Vec::new()), SIM, None, &origins)
            .is_err()
    );
}

#[test]
fn a_template_that_pins_no_kernel_for_the_node_s_kind_is_refused() {
    use internal::template_target_refusal::Reason;
    use internal::{NodeBackend::Firecracker, Virt};

    let origins = vec!["origin-a".to_owned()];
    let a = "art1-t0a1b2c3-0190f000aaaa7bbb8ccc000000000001";
    let pinned = |kinds: &[Virt]| {
        let kernel = |virt: &Virt| internal::ToolsKernel {
            virt: *virt,
            ..Default::default()
        };
        let mut template = template(a, "origin-a", Firecracker);
        template.kernels = (!kinds.is_empty()).then(|| kinds.iter().map(kernel).collect());
        template
    };
    let both = [Virt::Hardware, Virt::Pvm];
    for (own, kinds, refused) in [
        (Virt::Pvm, &both[..1], true),
        (Virt::Hardware, &both[1..], true),
        (Virt::Pvm, &both[..], false),
        (Virt::Hardware, &both[..], false),
        // Each node boots its own kernel.
        (Virt::Pvm, &[], false),
    ] {
        let mut targets = Targets::default();
        let push = push(1, 1, vec![pinned(kinds)]);
        let ack = targets
            .accept(push, Firecracker, Some(own), &origins)
            .unwrap();
        let reasons: Vec<_> = ack.refused.iter().map(|refusal| refusal.reason).collect();
        let expected = refused.then_some(Reason::KernelNotPinned);
        assert_eq!(reasons, Vec::from_iter(expected), "{own} of {kinds:?}");
    }
}

/// The answer to a push may be lost: its sender asks again, and hears the same.
#[test]
fn the_accepted_push_again_is_answered_as_the_first_time() {
    let mut targets = Targets::default();
    let origins = vec!["origin-a".to_owned()];
    let a = "art1-t0a1b2c3-0190f000aaaa7bbb8ccc000000000001";
    let b = "art1-t0a1b2c3-0190f000aaaa7bbb8ccc000000000002";
    let set = vec![template(a, "origin-a", SIM), template(b, "origin-b", SIM)];
    let mut take = |push| targets.accept(push, SIM, None, &origins);
    let first = take(push(3, 4, set.clone())).unwrap();
    assert_eq!(first.refused.len(), 1);
    assert_eq!(take(push(3, 4, set.clone())).unwrap(), first);
    assert!(take(push(3, 4, set[..1].to_vec())).is_err(), "another set");
    assert!(take(push(3, 3, set)).is_err(), "an older revision");
}

fn startup(chain: Option<agentrun_identity::ChainIdentity>) -> internal::RegisteredStartupRef {
    let mut startup = internal::RegisteredStartupRef::new(
        "art1-t0a1b2c3-0190f000aaaa7bbb8ccc0000000000f1".to_owned(),
        format!("sha256:{}", "cd".repeat(32)),
        "fingerprint".to_owned(),
        "T2".to_owned(),
        internal::RestoreFormat::new("firecracker".to_owned(), 1),
        "1".to_owned(),
        "boot".to_owned(),
        2,
        512,
        1024,
        1,
        "origin://origin-a/objects/startup".to_owned(),
    );
    startup.memory_chain = chain.map(|chain| internal::MemoryChainRef::new(chain.to_string()));
    startup
}

#[test]
fn the_full_templates_startups_are_the_chains_the_flat_build_wants() {
    let chain = |tag: &str| agentrun_identity::ChainIdentity::of_bytes(tag.as_bytes());
    let mut full = template("a", "origin-a", SIM);
    full.level = internal::DistributionLevel::Full;
    full.startups = vec![startup(Some(chain("full"))), startup(None)];
    let mut asked = template("b", "origin-a", SIM);
    asked.level = internal::DistributionLevel::Full;
    asked.flat_memory = true;
    asked.startups = vec![startup(Some(chain("asked"))), startup(Some(chain("full")))];
    let mut disk = template("c", "origin-a", SIM);
    disk.level = internal::DistributionLevel::Disk;
    disk.flat_memory = true;
    disk.startups = vec![startup(Some(chain("disk")))];
    assert_eq!(
        flat_memory_chains(&[full, asked, disk]),
        vec![(chain("full"), true), (chain("asked"), true)]
    );
}

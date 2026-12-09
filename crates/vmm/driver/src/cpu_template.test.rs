use agentrun_error::Disposition;

use super::*;

fn bits32(text: &str) -> Bits {
    Bits::parse(text, 32).unwrap()
}

fn x32() -> String {
    "x".repeat(32)
}

/// A bit pattern of 32 characters with `c` at the given bit positions (0 is least
/// significant) and `x` elsewhere.
fn at(positions: &[u32], c: char) -> String {
    (0..32u32)
        .rev()
        .map(|bit| if positions.contains(&bit) { c } else { 'x' })
        .collect()
}

fn host() -> CpuTemplate {
    CpuTemplate::new()
        .with_capability("171")
        .with_capability("172")
        .with_cpuid(CpuidKey::new(0, 0, Register::Eax), Bits::exact(32, 0x16))
        .unwrap()
        .with_cpuid(
            CpuidKey::new(0, 0, Register::Ebx),
            Bits::exact(32, 0x756e_6547),
        )
        .unwrap()
        .with_cpuid(CpuidKey::new(1, 0, Register::Ecx), Bits::exact(32, 0b1011))
        .unwrap()
        .with_cpuid(CpuidKey::new(7, 0, Register::Ebx), Bits::exact(32, 0b1))
        .unwrap()
        .with_msr(MSR_ARCH_CAPABILITIES, Bits::exact(64, 0b1))
        .unwrap()
}

#[test]
fn bits_have_one_text_per_width() {
    let bits = Bits::parse("0b10x1", 4).unwrap();
    assert_eq!(bits.mask(), 0b1101);
    assert_eq!(bits.value(), 0b1001);
    assert_eq!(bits.text(), "10x1");
    assert_eq!(Bits::parse("10x1", 4).unwrap(), bits);
    assert!(Bits::parse("0b10x", 4).is_err());
    assert!(Bits::parse("0b10x12", 4).is_err());
    assert!(Bits::parse("0b10y1", 4).is_err());
    assert!(bits32(&x32()).is_unspecified());
    assert!(Bits::exact(64, u64::MAX).is_full());
    assert_eq!(Bits::exact(32, u64::MAX).value(), 0xffff_ffff);
}

#[test]
fn the_helper_format_parses_and_refuses_what_it_does_not_know() {
    let json = format!(
        r#"{{
            "kvm_capabilities": ["171"],
            "cpuid_modifiers": [
                {{"leaf": "0x1", "subleaf": "0x0", "flags": 0,
                  "modifiers": [{{"register": "ecx", "bitmap": "0b{}"}}]}}
            ],
            "msr_modifiers": [{{"addr": "0x10a", "bitmap": "0b{}"}}]
        }}"#,
        at(&[0, 1], '1'),
        "x".repeat(64)
    );
    let template = CpuTemplate::parse_helper(json.as_bytes()).unwrap();
    assert_eq!(template.cpuid().len(), 1);
    assert_eq!(template.msrs().len(), 1);
    for bad in [
        r#"{"vcpu_features": []}"#,
        r#"{"cpuid_modifiers": [{"leaf": 1, "subleaf": 0, "modifiers": [{"register": "esi", "bitmap": "0b0"}]}]}"#,
        r#"{"cpuid_modifiers": [{"leaf": "0xzz", "subleaf": 0, "modifiers": []}]}"#,
        r#"{"cpuid_modifiers": [{"leaf": 1, "subleaf": 0, "extra": 1, "modifiers": []}]}"#,
        r#"{"msr_modifiers": [{"addr": 266, "bitmap": "0b1"}]}"#,
        r#"[]"#,
        r#"not json"#,
    ] {
        assert!(CpuTemplate::parse_helper(bad.as_bytes()).is_err(), "{bad}");
    }
    let twice = format!(
        r#"{{"cpuid_modifiers": [
            {{"leaf": 1, "subleaf": 0, "modifiers": [{{"register": "ecx", "bitmap": "{0}"}}]}},
            {{"leaf": 1, "subleaf": 0, "modifiers": [{{"register": "ecx", "bitmap": "{0}"}}]}}
        ]}}"#,
        x32()
    );
    assert!(CpuTemplate::parse_helper(twice.as_bytes()).is_err());
}

#[test]
fn normalizing_drops_empty_registers_and_forces_the_inverted_bits() {
    let mut template = CpuTemplate::new()
        .with_cpuid(CpuidKey::new(1, 0, Register::Edx), bits32(&x32()))
        .unwrap()
        .with_cpuid(CpuidKey::new(7, 0, Register::Ebx), bits32(&at(&[0], '1')))
        .unwrap()
        .with_msr(
            MSR_ARCH_CAPABILITIES,
            Bits::parse(&"x".repeat(64), 64).unwrap(),
        )
        .unwrap();
    template.normalize();
    assert_eq!(template.cpuid().len(), 1);
    assert!(template.msrs().is_empty());
    let ebx = template.cpuid()[&CpuidKey::new(7, 0, Register::Ebx)];
    assert_eq!(ebx.ones(), 0b1 | (1 << 6) | (1 << 13));
    // The forced bits are exempt: a host without them presents the template.
    assert!(host().presents(&template));
}

#[test]
fn a_partial_numeric_or_identity_register_refuses_the_catalog() {
    let partial = CpuTemplate::new()
        .with_cpuid(CpuidKey::new(0, 0, Register::Eax), bits32(&at(&[0], '1')))
        .unwrap();
    assert!(partial.validate().is_err());
    assert!(CpuTemplateCatalog::new(vec![partial]).is_err());
    let bitmask = CpuTemplate::new()
        .with_cpuid(CpuidKey::new(1, 0, Register::Ecx), bits32(&at(&[0], '1')))
        .unwrap();
    bitmask.validate().unwrap();
}

#[test]
fn each_kind_compares_by_its_rule() {
    let host = host();
    let numeric = |value| {
        CpuTemplate::new()
            .with_cpuid(CpuidKey::new(0, 0, Register::Eax), Bits::exact(32, value))
            .unwrap()
    };
    assert!(host.presents(&numeric(0x10)));
    assert!(host.presents(&numeric(0x16)));
    assert!(matches!(
        host.exclusions(&numeric(0x17))[..],
        [Exclusion::Above { .. }]
    ));

    let vendor = |value| {
        CpuTemplate::new()
            .with_cpuid(CpuidKey::new(0, 0, Register::Ebx), Bits::exact(32, value))
            .unwrap()
    };
    assert!(host.presents(&vendor(0x756e_6547)));
    assert!(matches!(
        host.exclusions(&vendor(0x6874_7541))[..],
        [Exclusion::Differs { .. }]
    ));

    let features = |text: &str| {
        CpuTemplate::new()
            .with_cpuid(CpuidKey::new(1, 0, Register::Ecx), bits32(text))
            .unwrap()
    };
    assert!(host.presents(&features(&at(&[0, 1, 3], '1'))));
    assert!(
        host.presents(&features(&at(&[2], '0'))),
        "a 0 bit requires nothing"
    );
    assert_eq!(
        host.exclusions(&features(&at(&[2, 0], '1'))),
        [Exclusion::MissingBits {
            register: "cpuid(0x1,0,ecx)".into(),
            bits: 0b100
        }]
    );
}

#[test]
fn a_register_outside_the_policy_or_missing_on_the_host_fails_closed() {
    let host = host();
    let brand = CpuTemplate::new()
        .with_cpuid(
            CpuidKey::new(0x8000_0002, 0, Register::Eax),
            Bits::exact(32, 1),
        )
        .unwrap();
    assert!(matches!(
        host.exclusions(&brand)[..],
        [Exclusion::OutsidePolicy { .. }]
    ));
    let other_msr = CpuTemplate::new()
        .with_msr(0x10b, Bits::exact(64, 1))
        .unwrap();
    assert!(matches!(
        host.exclusions(&other_msr)[..],
        [Exclusion::OutsidePolicy { .. }]
    ));
    let absent = CpuTemplate::new()
        .with_cpuid(
            CpuidKey::new(0x8000_0001, 0, Register::Edx),
            bits32(&at(&[0], '1')),
        )
        .unwrap();
    assert!(matches!(
        host.exclusions(&absent)[..],
        [Exclusion::HostLacks { .. }]
    ));
    let capability = CpuTemplate::new().with_capability("200");
    assert!(matches!(
        host.exclusions(&capability)[..],
        [Exclusion::Capability { .. }]
    ));
    assert!(
        CpuTemplate::new()
            .with_cpuid(CpuidKey::new(1, 0, Register::Eax), Bits::exact(64, 1))
            .is_err()
    );
}

#[test]
fn the_digest_covers_the_normalized_content_in_order() {
    let a = CpuTemplate::new()
        .with_capability("171")
        .with_cpuid(CpuidKey::new(7, 0, Register::Ecx), bits32(&at(&[1], '1')))
        .unwrap()
        .with_cpuid(CpuidKey::new(1, 0, Register::Ecx), bits32(&at(&[0], '1')))
        .unwrap();
    let b = CpuTemplate::new()
        .with_cpuid(CpuidKey::new(1, 0, Register::Ecx), bits32(&at(&[0], '1')))
        .unwrap()
        .with_cpuid(CpuidKey::new(7, 0, Register::Ecx), bits32(&at(&[1], '1')))
        .unwrap()
        .with_capability("171");
    assert_eq!(a.digest(), b.digest());
    assert_ne!(a.digest(), CpuTemplate::new().digest());

    // The canonical bytes, spelled out.
    let one = CpuTemplate::new()
        .with_capability("9")
        .with_cpuid(CpuidKey::new(1, 2, Register::Edx), bits32(&at(&[0], '1')))
        .unwrap()
        .with_msr(0x10a, Bits::exact(64, 4))
        .unwrap();
    let mut bytes = b"cpu-template\0kvm\09\0cpuid\0".to_vec();
    bytes.extend_from_slice(&1u32.to_be_bytes());
    bytes.extend_from_slice(&2u32.to_be_bytes());
    bytes.extend_from_slice(b"edx\0");
    bytes.extend_from_slice(at(&[0], '1').as_bytes());
    bytes.extend_from_slice(b"\0msr\0");
    bytes.extend_from_slice(&0x10au32.to_be_bytes());
    bytes.extend_from_slice(b"\0");
    bytes.extend_from_slice(format!("{:064b}", 4).as_bytes());
    bytes.extend_from_slice(b"\0");
    assert_eq!(one.digest(), ObjectDigest::of_bytes(&bytes));
}

#[test]
fn qualification_pins_the_one_maximal_template() {
    let small = CpuTemplate::new()
        .with_cpuid(CpuidKey::new(1, 0, Register::Ecx), bits32(&at(&[0], '1')))
        .unwrap();
    let large = CpuTemplate::new()
        .with_cpuid(
            CpuidKey::new(1, 0, Register::Ecx),
            bits32(&at(&[0, 1], '1')),
        )
        .unwrap();
    let unavailable = CpuTemplate::new()
        .with_cpuid(CpuidKey::new(1, 0, Register::Ecx), bits32(&at(&[2], '1')))
        .unwrap();
    let catalog = CpuTemplateCatalog::new(vec![small.clone(), large.clone(), unavailable]).unwrap();
    let set = qualify(&catalog, Some(&host())).unwrap();
    assert_eq!(set.pinned, large.digest());
    assert_eq!(set.qualified, [small.digest(), large.digest()]);
    assert!(!set.derived);
    set.check(&small.digest()).unwrap();
    assert!(set.check(&ObjectDigest::from_bytes([0; 32])).is_err());

    // Two maximal templates are ambiguous.
    let sideways = CpuTemplate::new()
        .with_cpuid(CpuidKey::new(1, 0, Register::Ecx), bits32(&at(&[3], '1')))
        .unwrap();
    let ambiguous = CpuTemplateCatalog::new(vec![large, sideways]).unwrap();
    let error = qualify(&ambiguous, Some(&host())).unwrap_err();
    assert!(error.to_string().contains("2 maximal"), "{error}");
    assert_eq!(error.disposition(), Disposition::NotApplied);

    // None presented, no host, a duplicate.
    let nothing = CpuTemplateCatalog::new(vec![CpuTemplate::new().with_capability("999")]).unwrap();
    assert!(qualify(&nothing, Some(&host())).is_err());
    assert!(qualify(&catalog, None).is_err());
    assert!(CpuTemplateCatalog::new(vec![small.clone(), small]).is_err());
}

#[test]
fn a_node_with_no_catalog_derives_its_template_from_the_host() {
    let set = derived_set(b"GenuineIntel family 6 model 143");
    assert!(set.derived);
    assert_eq!(set.qualified, [set.pinned]);
    assert_eq!(
        set.pinned,
        ObjectDigest::of_bytes(b"cpu-host\0GenuineIntel family 6 model 143")
    );
    assert_ne!(set.pinned, derived_set(b"AuthenticAMD").pinned);
}

/// A file of the helper's format whose template states `cpuid(0x1,0,ecx)` as `bits`.
fn ecx_file(name: &str, bits: &str) -> CatalogFile {
    CatalogFile {
        name: name.to_string(),
        bytes: format!(
            r#"{{"cpuid_modifiers": [{{"leaf": "0x1", "subleaf": "0x0", "flags": 0,
                "modifiers": [{{"register": "ecx", "bitmap": "0b{bits}"}}]}}]}}"#
        )
        .into_bytes(),
    }
}

#[test]
fn a_catalog_read_from_files_names_each_and_keeps_its_body() {
    let baseline = ecx_file("/etc/agentrun/cpu/baseline.json", &at(&[0], '1'));
    let more = ecx_file("/etc/agentrun/cpu/more.json", &at(&[0, 1], '1'));
    let catalog = CpuTemplateCatalog::read(&[baseline.clone(), more.clone()]).unwrap();
    assert!(!catalog.is_empty());
    assert!(CpuTemplateCatalog::default().is_empty());
    assert_eq!(catalog.entries().len(), 2);
    for (entry, file) in catalog.entries().iter().zip([&baseline, &more]) {
        let digest = entry.digest();
        assert_eq!(catalog.template(&digest), Some(entry));
        assert_eq!(catalog.name(&digest), Some(file.name.as_str()));
        // The body is the file as written, not one rebuilt from the template.
        let written: Value = serde_json::from_slice(&file.bytes).unwrap();
        assert_eq!(catalog.body(&digest), Some(&written));
    }
    let unknown = ObjectDigest::from_bytes([0; 32]);
    assert_eq!(catalog.template(&unknown), None);
    assert_eq!(catalog.name(&unknown), None);
    assert_eq!(catalog.body(&unknown), None);

    // A file that does not parse, or holds no valid template, is named.
    let bad = CatalogFile {
        name: "/etc/agentrun/cpu/bad.json".into(),
        bytes: br#"{"vcpu_features": []}"#.to_vec(),
    };
    let error = CpuTemplateCatalog::read(&[baseline.clone(), bad])
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("/etc/agentrun/cpu/bad.json: an unknown template member"),
        "{error}"
    );
    let partial = CatalogFile {
        name: "partial.json".into(),
        bytes: format!(
            r#"{{"cpuid_modifiers": [{{"leaf": "0x0", "subleaf": "0x0", "flags": 0,
                "modifiers": [{{"register": "eax", "bitmap": "0b{}"}}]}}]}}"#,
            at(&[0], '1')
        )
        .into_bytes(),
    };
    let error = CpuTemplateCatalog::read(&[partial])
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("partial.json: cpuid(0x0,0,eax) is partly specified"),
        "{error}"
    );
    // Two files of one template name the second.
    let again = ecx_file("again.json", &at(&[0], '1'));
    let error = CpuTemplateCatalog::read(&[baseline, again])
        .unwrap_err()
        .to_string();
    assert!(
        error.contains("again.json: the digest sha256:") && error.contains("in the catalog twice"),
        "{error}"
    );

    // Files given by their bytes alone are named by their place.
    let first = ecx_file("", &at(&[0], '1')).bytes;
    let catalog = CpuTemplateCatalog::parse(&[&first]).unwrap();
    let digest = catalog.entries()[0].digest();
    assert_eq!(catalog.name(&digest), Some("#1"));
    assert!(catalog.body(&digest).is_some());
    let error = CpuTemplateCatalog::parse(&[&first, b"not json"])
        .unwrap_err()
        .to_string();
    assert!(error.contains("#2: a template that is not JSON"), "{error}");
    // Templates given as built are named by their place and have no body.
    let catalog = CpuTemplateCatalog::new(vec![CpuTemplate::new().with_capability("171")]).unwrap();
    let digest = catalog.entries()[0].digest();
    assert_eq!(catalog.name(&digest), Some("#1"));
    assert_eq!(catalog.body(&digest), None);
}

#[test]
fn a_refused_catalog_names_each_template_and_why() {
    // Each reason reads as the operator acts on it.
    for (exclusion, text) in [
        (
            Exclusion::OutsidePolicy {
                register: "cpuid(0x80000002,0,eax)".into(),
            },
            "cpuid(0x80000002,0,eax) is outside the field policy",
        ),
        (
            Exclusion::HostLacks {
                register: "cpuid(0x80000001,0,edx)".into(),
            },
            "the host lacks cpuid(0x80000001,0,edx)",
        ),
        (
            Exclusion::Above {
                register: "cpuid(0x0,0,eax)".into(),
                template: 0x17,
                host: 0x16,
            },
            "cpuid(0x0,0,eax) 0x17 is above the host's 0x16",
        ),
        (
            Exclusion::Differs {
                register: "cpuid(0x0,0,ebx)".into(),
            },
            "cpuid(0x0,0,ebx) differs from the host's",
        ),
        (
            Exclusion::MissingBits {
                register: "cpuid(0x7,0,ebx)".into(),
                bits: 0x8_0000,
            },
            "the host lacks bits 0x80000 of cpuid(0x7,0,ebx)",
        ),
        (
            Exclusion::Capability { name: "200".into() },
            "the host lacks KVM capability 200",
        ),
    ] {
        assert_eq!(exclusion.to_string(), text);
    }

    // None presented: each template's file, digest and at most four reasons, then how many more.
    let caps = CatalogFile {
        name: "caps.json".into(),
        bytes: br#"{"kvm_capabilities": ["200", "201", "202", "203", "204"]}"#.to_vec(),
    };
    let bits = ecx_file("bits.json", &at(&[2], '1'));
    let catalog = CpuTemplateCatalog::read(&[caps, bits]).unwrap();
    let [caps_digest, bits_digest] = [0, 1].map(|place| catalog.entries()[place].digest());
    let error = qualify(&catalog, Some(&host())).unwrap_err();
    assert_eq!(error.disposition(), Disposition::NotApplied);
    assert_eq!(
        error.to_string(),
        format!(
            "CPU templates: the host presents no template of the catalog: \
             caps.json ({caps_digest}): the host lacks KVM capability 200, the host lacks KVM \
             capability 201, the host lacks KVM capability 202, the host lacks KVM capability \
             203, 1 more; bits.json ({bits_digest}): the host lacks bits 0x4 of cpuid(0x1,0,ecx)"
        )
    );

    // Two maximal templates: both are named.
    let large = ecx_file("large.json", &at(&[0, 1], '1'));
    let sideways = ecx_file("sideways.json", &at(&[3], '1'));
    let small = ecx_file("small.json", &at(&[0], '1'));
    let ambiguous = CpuTemplateCatalog::read(&[small, large, sideways]).unwrap();
    let error = qualify(&ambiguous, Some(&host())).unwrap_err().to_string();
    assert!(
        error.contains(
            "2 maximal templates (large.json, sideways.json): a create could pin none of them"
        ),
        "{error}"
    );

    // An empty catalog, and a host that cannot be read.
    let error = qualify(&CpuTemplateCatalog::default(), Some(&host()))
        .unwrap_err()
        .to_string();
    assert!(error.contains("the catalog holds no template"), "{error}");
    let error = qualify(&ambiguous, None).unwrap_err().to_string();
    assert!(
        error.contains("the host CPU cannot be read and a catalog is configured"),
        "{error}"
    );
}

#[test]
fn a_host_value_is_wholly_specified() {
    let rdseed = CpuidKey::new(7, 0, Register::Ebx);
    let host = CpuTemplate::new()
        .with_cpuid_value(rdseed, 1 << 18)
        .with_msr_value(MSR_ARCH_CAPABILITIES, 0xff);
    let ebx = host.cpuid()[&rdseed];
    assert!(ebx.is_full());
    assert_eq!((ebx.width(), ebx.value()), (32, 1 << 18));
    let arch = host.msrs()[&MSR_ARCH_CAPABILITIES];
    assert!(arch.is_full());
    assert_eq!((arch.width(), arch.value()), (64, 0xff));

    // The inverted bits the renderer reuses are the ones normalization forces.
    assert_eq!(cpuid_inverted(rdseed), (1 << 6) | (1 << 13));
    assert_eq!(cpuid_inverted(CpuidKey::new(7, 0, Register::Ecx)), 0);
    assert_eq!(msr_inverted(MSR_ARCH_CAPABILITIES), (1 << 2) | (1 << 19));
    assert_eq!(msr_inverted(0x10b), 0);

    // Such a host presents a template that hides RDSEED (its forced bits are exempt), and one
    // that needs it; not one that needs ADX (bit 19).
    let one = |bit: u32, c: char| {
        let mut template = CpuTemplate::new()
            .with_cpuid(rdseed, bits32(&at(&[bit], c)))
            .unwrap();
        template.normalize();
        template
    };
    assert!(host.presents(&one(18, '0')));
    assert!(host.presents(&one(18, '1')));
    assert_eq!(
        host.exclusions(&one(19, '1')),
        [Exclusion::MissingBits {
            register: "cpuid(0x7,0,ebx)".into(),
            bits: 1 << 19
        }]
    );
}

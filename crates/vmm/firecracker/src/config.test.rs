use super::*;

#[test]
fn versions_and_state_formats_parse() {
    assert_eq!(
        parse_version("Firecracker v1.18.0-dev\n").as_deref(),
        Some("1.18.0-dev")
    );
    assert_eq!(parse_state_format("v14.0.0\n"), Some((14, 0)));
    assert_eq!(parse_state_format("14.2"), Some((14, 2)));
    assert_eq!(parse_state_format("no version"), None);
    assert_eq!(parse_version("nothing here"), None);
}

#[test]
fn help_flags_are_read_and_the_required_ones_checked() {
    let help = "Usage: firecracker [--api-sock <path>] [--enable-pci]\n  --create-vm-ahead   make the VM\n  --threads-ahead, -t\n  --direct-io-block-devices\n";
    let flags = parse_flags(help);
    assert!(flags.contains(&"--api-sock".to_string()));
    assert!(flags.contains(&"--threads-ahead".to_string()));
    let facts = BinaryFacts {
        version: "1.18.0".into(),
        state_format: STATE_FORMAT,
        flags,
    };
    assert!(facts.missing_flags().is_empty());
    assert!(facts.names(DIRECT_IO_FLAG));
    let lacking = BinaryFacts {
        flags: parse_flags("--enable-pci --threads-ahead"),
        ..facts
    };
    assert_eq!(lacking.missing_flags(), vec!["--create-vm-ahead"]);
}

#[test]
fn the_pinned_facts_name_every_flag() {
    let facts = BinaryFacts::pinned("1.18.0-dev");
    assert!(facts.missing_flags().is_empty());
    assert_eq!(facts.state_format, (14, 0));
}

#[test]
fn a_minimal_node_has_no_optional_feature() {
    let features = NodeFeatures::minimal();
    assert_eq!(features.io_engine, IoEngine::Sync);
    assert!(!features.rounds && !features.pagemap && !features.proofs.vcpu_cgroup);
}

use super::*;

fn digest(c: char) -> String {
    c.to_string().repeat(64)
}

fn plain_drive() -> String {
    format!(
        "format=tools-erofs\nschema_version=1\nguest_roots=overlay-layers\nguest_init=/agentrun/init\n\
         guest_tools=/run/agentrun-tools\ntools_version=2.6.0\nagent_wire_version={}\n\
         tools_sha256={}\nbusybox_sha256={}\nagent_sha256={}\nguest_init_sha256={}\n\
         envd_sha256=none\nkernel_input_sha256={}\nagent_features=reclaim,sentry\n",
        GuestWireVersion::CURRENT,
        digest('a'),
        digest('b'),
        digest('c'),
        digest('d'),
        digest('e'),
    )
}

fn without(text: &str, key: &str) -> String {
    text.lines()
        .filter(|l| !l.starts_with(&format!("{key}=")))
        .map(|l| format!("{l}\n"))
        .collect()
}

fn with(text: &str, key: &str, value: &str) -> String {
    format!("{}{key}={value}\n", without(text, key))
}

#[test]
fn a_plain_drive_checks_out() {
    let ToolsAttestation::Drive(drive) = ToolsAttestation::parse(&plain_drive()).unwrap() else {
        panic!("a drive");
    };
    assert_eq!(drive.tools_version, ToolsVersion::CURRENT);
    assert_eq!(drive.agent_wire_version, GuestWireVersion::CURRENT);
    assert_eq!(drive.tools_sha256, digest('a'));
    assert!(drive.envd.is_none() && drive.sentry.is_none());
    assert_eq!(drive.recorded.len(), 2);
    assert_eq!(drive.recorded["agent_features"], "reclaim,sentry");
    let attestation = ToolsAttestation::Drive(drive);
    assert_eq!(attestation.format(), ToolsFormat::ToolsErofs);
    assert!(attestation.check_image_digest(&digest('a')).is_ok());
    assert!(attestation.check_image_digest(&digest('b')).is_err());
}

#[test]
fn an_sdk_drive_and_a_sentry_drive_carry_their_parts() {
    let sdk = with(
        &with(
            &with(&plain_drive(), "envd_sha256", &digest('f')),
            "guest_envd",
            "/run/agentrun-tools/bin/envd",
        ),
        "envd_version",
        "0.5.28",
    );
    let sdk = with(&sdk, "envd_commit", "abc123");
    let ToolsAttestation::Drive(drive) = ToolsAttestation::parse(&sdk).unwrap() else {
        panic!("a drive");
    };
    assert_eq!(drive.envd.unwrap().version, "0.5.28");
    // The SDK daemon needs 2.3.
    assert!(ToolsAttestation::parse(&with(&sdk, "tools_version", "2.2.9")).is_err());
    assert!(ToolsAttestation::parse(&with(&sdk, "guest_envd", "/bin/envd")).is_err());
    assert!(ToolsAttestation::parse(&without(&sdk, "envd_commit")).is_err());

    let sentry = with(&plain_drive(), "sentry_sha256", &digest('1'));
    assert!(ToolsAttestation::parse(&sentry).is_err(), "no revision");
    let sentry = with(&sentry, "sentry_revision", "7");
    let ToolsAttestation::Drive(drive) = ToolsAttestation::parse(&sentry).unwrap() else {
        panic!("a drive");
    };
    assert_eq!(drive.sentry.unwrap().revision, "7");
    assert!(ToolsAttestation::parse(&with(&plain_drive(), "sentry_revision", "7")).is_err());
}

#[test]
fn every_rule_of_a_drive_refuses() {
    let base = plain_drive();
    let cases = [
        with(&base, "format", "squashfs"),
        with(&base, "schema_version", "2"),
        with(&base, "guest_roots", "single"),
        with(&base, "guest_init", "/sbin/init"),
        with(&base, "guest_tools", "/run/tools"),
        with(&base, "tools_version", "3.0.0"),
        with(&base, "tools_version", "2.1.9"),
        with(&base, "tools_version", "2.6"),
        with(&base, "tools_version", "2.06.0"),
        with(&base, "agent_wire_version", "2.0"),
        with(&base, "agent_wire_version", "1"),
        with(&base, "tools_sha256", &"A".repeat(64)),
        with(&base, "agent_sha256", &"a".repeat(63)),
        with(&base, "envd_sha256", "nothing"),
        without(&base, "busybox_sha256"),
        without(&base, "guest_init_sha256"),
        without(&base, "envd_sha256"),
        format!("{base}format=tools-erofs\n"),
        format!("{base}a line\n"),
    ];
    for case in cases {
        assert!(ToolsAttestation::parse(&case).is_err(), "{case}");
    }
}

#[test]
fn an_agent_disk_checks_out() {
    let disk = format!(
        "format=agent-disk-fat32\nguest_os=windows\nvolume_label=ARAGENT\n\
         disk_guid=00000000-0000-4000-8000-000000000001\npartition_guid=00000000-0000-4000-8000-000000000002\n\
         disk_sha256={}\nagent_sha256={}\nhelper_sha256={}\nagent_wire_version=1.2\n",
        digest('1'),
        digest('2'),
        digest('3'),
    );
    let attestation = ToolsAttestation::parse(&disk).unwrap();
    assert_eq!(attestation.format(), ToolsFormat::AgentDiskFat32);
    assert_eq!(
        attestation.agent_wire_version(),
        GuestWireVersion { major: 1, minor: 2 }
    );
    assert_eq!(attestation.image_sha256(), digest('1'));
    assert!(ToolsAttestation::parse(&without(&disk, "volume_label")).is_err());
    assert!(ToolsAttestation::parse(&with(&disk, "agent_wire_version", "3.0")).is_err());
}

fn system_disk(system: AgentDiskIdentity) -> AgentDiskAttestation {
    let disk = format!(
        "format=agent-disk-fat32\nguest_os={}\nvolume_label={AGENT_DISK_LABEL}\n\
         disk_guid={}\npartition_guid={}\n\
         disk_sha256={}\nagent_sha256={}\nhelper_sha256={}\nagent_wire_version=1.2\n",
        system.guest_os,
        system.disk_guid,
        system.partition_guid,
        digest('1'),
        digest('2'),
        digest('3'),
    );
    match ToolsAttestation::parse(&disk).unwrap() {
        ToolsAttestation::AgentDisk(disk) => disk,
        ToolsAttestation::Drive(_) => panic!("not an agent disk"),
    }
}

#[test]
fn an_agent_disk_is_its_own_system_s_only() {
    for system in [WINDOWS_AGENT_DISK, MACOS_AGENT_DISK] {
        let disk = system_disk(system);
        disk.check_system(system.guest_os).unwrap();
        assert_eq!(AgentDiskIdentity::of(system.guest_os), Some(system));
    }
    // Another system's disk, a label or GUID of another, and a system with no agent disk.
    let windows = system_disk(WINDOWS_AGENT_DISK);
    assert!(windows.check_system("macos").is_err());
    assert!(windows.check_system("linux").is_err());
    for (field, value) in [
        ("volume_label", "OTHER"),
        ("disk_guid", MACOS_AGENT_DISK.disk_guid),
        ("partition_guid", MACOS_AGENT_DISK.partition_guid),
    ] {
        let mut changed = windows.clone();
        match field {
            "volume_label" => changed.volume_label = value.to_owned(),
            "disk_guid" => changed.disk_guid = value.to_owned(),
            _ => changed.partition_guid = value.to_owned(),
        }
        let error = changed.check_system("windows").unwrap_err();
        assert!(error.to_string().contains(field), "{error}");
    }
}

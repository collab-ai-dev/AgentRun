#![allow(clippy::unwrap_used, clippy::expect_used)]

use agentrun_guest_wire::GuestWireVersion;

use super::*;

#[test]
fn the_wire_version_line_names_the_wire_this_build_speaks() {
    assert_eq!(WIRE_VERSION_LINE, GuestWireVersion::CURRENT.version_line());
    assert_eq!(
        GuestWireVersion::find_in_binary(WIRE_VERSION_LINE.as_bytes()),
        Some(GuestWireVersion::CURRENT)
    );
}

#[test]
fn the_build_names_the_macos_agent() {
    assert!(BUILD.starts_with("agentrun-agent-macos "));
}

#[test]
fn a_disk_is_written_of_a_signed_agent_alone() {
    let dir = tempfile::tempdir().unwrap();
    let [out, agent, helper] = ["disk", "agent", "helper"].map(|name| dir.path().join(name));
    std::fs::write(&helper, b"helper").unwrap();
    std::fs::write(&agent, b"agent").unwrap();
    let refusal = write_agent_disk(&out, &agent, &helper).unwrap_err();
    assert!(
        refusal.to_string().contains("no thin 64-bit Mach-O"),
        "{refusal}"
    );
    assert!(!out.exists());

    std::fs::write(&agent, signature::tests::signed_agent([7; 20])).unwrap();
    write_agent_disk(&out, &agent, &helper).unwrap();
    let manifest = std::fs::read_to_string(dir.path().join("disk.manifest")).unwrap();
    assert!(
        manifest.contains("agent_requirement=identifier \"run.agent.agentrun-agent-macos\""),
        "{manifest}"
    );
}

#[cfg(not(target_os = "macos"))]
#[test]
fn the_agent_is_refused_off_macos() {
    assert!(matches!(agent(), Err(Error::Unsupported { .. })));
}

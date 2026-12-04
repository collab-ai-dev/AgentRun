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

#[cfg(not(target_os = "macos"))]
#[test]
fn the_agent_is_refused_off_macos() {
    assert!(matches!(agent(), Err(Error::Unsupported { .. })));
}

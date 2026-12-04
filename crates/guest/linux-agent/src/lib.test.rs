use agentrun_guest_wire::GuestWireVersion;

use super::*;

#[test]
fn the_wire_version_line_names_the_wire_this_build_speaks() {
    assert_eq!(
        WIRE_VERSION_LINE,
        format!("agentrun-agent-wire-version={};", GuestWireVersion::CURRENT)
    );
}

#[test]
fn the_clock_reads_after_2020() {
    assert!(unix_ms() > 1_577_836_800_000);
}

#[cfg(not(target_os = "linux"))]
#[test]
fn the_agent_and_the_network_init_are_refused_off_linux() {
    assert!(matches!(agent(), Err(error::Error::Unsupported { .. })));
}

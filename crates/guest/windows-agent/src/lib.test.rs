use agentrun_guest_wire::GuestWireVersion;

use super::*;

#[test]
fn the_version_line_is_the_wire_this_build_speaks() {
    assert_eq!(WIRE_VERSION_LINE, GuestWireVersion::CURRENT.version_line());
    assert_eq!(
        GuestWireVersion::find_in_binary(WIRE_VERSION_LINE.as_bytes()),
        Some(GuestWireVersion::CURRENT)
    );
}

#[test]
fn the_helper_on_the_disk_is_the_one_the_desktop_protocol_names() {
    let helper = agentrun_desktop_protocol::Helper::Windows;
    assert_eq!(
        helper.path(),
        format!("{}\\{}.exe", service::AGENT_FOLDER, helper.name())
    );
}

#[test]
fn an_agent_disk_is_written_with_its_attestation() {
    let dir = std::env::temp_dir().join(format!("agentrun-agent-disk-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let agent = dir.join("agent.exe");
    let helper = dir.join("helper.exe");
    std::fs::write(&agent, b"MZ agent").unwrap();
    std::fs::write(&helper, b"MZ helper").unwrap();
    let out = dir.join("agent-disk.raw");
    write_agent_disk(&out, &agent, &helper).unwrap();
    assert_eq!(
        std::fs::metadata(&out).unwrap().len(),
        disk::DISK_BYTES as u64
    );
    let manifest = std::fs::read_to_string(dir.join("agent-disk.raw.attestation")).unwrap();
    assert!(agentrun_guest_wire::ToolsAttestation::parse(&manifest).is_ok());
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_service_refuses_to_run_away_from_windows() {
    if cfg!(not(windows)) {
        assert!(run_service().is_err());
        assert!(install_service().is_err());
    }
}

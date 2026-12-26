use super::*;

#[test]
fn a_capability_has_one_name() {
    let names = [
        (
            NodeCapability::Backend("firecracker"),
            "backend.firecracker",
        ),
        (NodeCapability::GuestSystem("linux"), "guest.linux"),
        (
            NodeCapability::Guest("macos", "x86_64"),
            "guest.macos.x86_64",
        ),
        (NodeCapability::DiskCapture, "capture.disk"),
    ];
    for (capability, name) in names {
        assert_eq!(capability.to_string(), name);
    }
}

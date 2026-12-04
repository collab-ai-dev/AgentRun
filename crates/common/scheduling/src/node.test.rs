use super::*;

#[test]
fn a_kind_is_a_capability() {
    for kind in NodeKind::ALL {
        assert_eq!(NodeKind::from_capability(kind.capability()), Some(kind));
    }
    assert_eq!(NodeKind::Hardware.capability(), "virt.hardware");
    assert_eq!(NodeKind::Pvm.capability(), "virt.pvm");
    assert_eq!(NodeKind::from_capability("backend.firecracker"), None);
}

#[test]
fn a_node_lists_exactly_one_kind() {
    assert_eq!(
        NodeKind::of_capabilities(["backend.firecracker", "virt.pvm"]),
        Some(NodeKind::Pvm)
    );
    assert_eq!(NodeKind::of_capabilities(["backend.firecracker"]), None);
    assert_eq!(
        NodeKind::of_capabilities(["virt.pvm", "virt.hardware"]),
        None
    );
    assert_eq!(
        NodeKind::of_capabilities(["virt.pvm", "virt.pvm"]),
        Some(NodeKind::Pvm)
    );
}

#[test]
fn a_requirement_admits_its_kind() {
    for kind in NodeKind::ALL {
        assert!(VirtRequirement::Any.admits(kind));
        assert!(VirtRequirement::from(kind).admits(kind));
    }
    assert!(!VirtRequirement::Hardware.admits(NodeKind::Pvm));
    assert!(!VirtRequirement::Pvm.admits(NodeKind::Hardware));
    assert_eq!(
        serde_json::to_string(&VirtRequirement::Any).unwrap(),
        "\"any\""
    );
    assert_eq!(
        serde_json::from_str::<NodeKind>("\"pvm\"").unwrap(),
        NodeKind::Pvm
    );
}

#[test]
fn availability_tells_unsupported_from_capacity() {
    assert_eq!(KindAvailability::of(0, 0), KindAvailability::NoNodeOfKind);
    assert_eq!(KindAvailability::of(3, 0), KindAvailability::NoneLive);
    assert_eq!(KindAvailability::of(3, 1), KindAvailability::Available);
}

#[test]
fn pressure_orders_from_normal_to_critical() {
    assert!(PressureLevel::Normal < PressureLevel::Elevated);
    assert!(PressureLevel::Elevated < PressureLevel::High);
    assert!(PressureLevel::High < PressureLevel::Critical);
    assert_eq!(
        serde_json::to_string(&PressureLevel::Critical).unwrap(),
        "\"critical\""
    );
}

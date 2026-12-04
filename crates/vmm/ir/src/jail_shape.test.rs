use super::*;
use crate::spec::VmDescription;
use crate::test_support::{linux_spec, networked_spec, resizable_spec};

const DIR: &str = "/srv/vms/x";

#[test]
fn a_vm_needs_the_shape_of_its_network_and_resize() {
    let plain = VmDescription::new(linux_spec(DIR).unwrap()).unwrap();
    assert_eq!(JailShape::of(&plain).as_str(), "isolated");
    let networked = VmDescription::new(networked_spec(DIR).unwrap()).unwrap();
    assert_eq!(JailShape::of(&networked).as_str(), "jailed");
    let resizable = VmDescription::new(resizable_spec(DIR).unwrap()).unwrap();
    assert_eq!(JailShape::of(&resizable).as_str(), "isolated_resizable");
}

#[test]
fn every_shape_has_one_text() {
    for shape in JailShape::ALL {
        assert_eq!(JailShape::parse(shape.as_str()).unwrap(), shape);
        let json = serde_json::to_string(&shape).unwrap();
        assert_eq!(serde_json::from_str::<JailShape>(&json).unwrap(), shape);
    }
    assert!(JailShape::parse("jailed-resizable").is_err());
}

use agentrun_vmm_ir::VmDescription;
use agentrun_vmm_ir::test_support::linux_spec;

use super::*;

#[test]
fn the_delta_directory_is_the_root_writers() {
    let description = VmDescription::new(linux_spec("/d/vms/x").unwrap()).unwrap();
    assert_eq!(delta_dir_of(&description), Some(PathBuf::from("/d/vms/x")));
}

#[test]
fn the_stock_has_one_shape() {
    assert_eq!(STOCK_SHAPE.as_str(), "isolated");
    assert_eq!(OWNER_MANIFEST_VERSION, 9);
}

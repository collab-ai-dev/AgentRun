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

#[test]
fn a_chain_s_writers_go_to_the_vmm_and_its_sealed_deltas_to_every_vmm_s_group() {
    let dir = tempfile::tempdir().unwrap();
    // The files are named by their canonical paths (the temporary directory is a link on macOS).
    let chain = std::fs::canonicalize(dir.path()).unwrap().join("vms/x");
    std::fs::create_dir_all(&chain).unwrap();
    std::fs::write(chain.join("drive-0.cow"), b"writer").unwrap();
    std::fs::write(chain.join("cp-1.d0.cow"), b"sealed").unwrap();
    std::os::unix::fs::symlink("/nowhere", chain.join("drive-0.base")).unwrap();
    let description =
        VmDescription::new(linux_spec(&chain.display().to_string()).unwrap()).unwrap();
    let (writers, sealed) = chain_files(&description);
    assert_eq!(writers, vec![chain.join("drive-0.cow")]);
    assert_eq!(sealed, vec![chain.join("cp-1.d0.cow")]);
}

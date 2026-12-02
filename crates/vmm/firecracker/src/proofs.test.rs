use super::*;

#[test]
fn a_missing_binary_is_a_host_error() {
    let dir = tempfile::tempdir().unwrap();
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    let missing = dir.path().join("no-such-binary");
    assert!(memory_runs(&missing, dir.path(), runtime.handle()).is_err());
}

#[test]
fn the_o_direct_bit_is_the_architectures() {
    #[cfg(target_arch = "aarch64")]
    assert_eq!(O_DIRECT_FLAG, 0o200000);
    #[cfg(not(target_arch = "aarch64"))]
    assert_eq!(O_DIRECT_FLAG, 0o40000);
}

#[test]
fn descriptors_of_another_path_have_no_flags() {
    let dir = tempfile::tempdir().unwrap();
    assert!(descriptor_flags(std::process::id(), &dir.path().join("none")).is_empty());
}

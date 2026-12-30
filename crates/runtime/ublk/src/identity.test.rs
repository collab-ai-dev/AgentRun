use std::path::PathBuf;
use std::time::Duration;

use super::*;

#[derive(Debug)]
struct Files(tempfile::TempDir);

impl Files {
    fn path(&self, name: &str, dev_id: u32) -> PathBuf {
        self.0.path().join(format!("{name}{dev_id}"))
    }

    fn write(&self, name: &str, dev_id: u32, text: &str) {
        std::fs::write(self.path(name, dev_id), text).unwrap();
    }
}

impl DeviceNodes for Files {
    fn char_device(&self, dev_id: u32) -> String {
        self.path("char", dev_id).display().to_string()
    }
    fn block_device(&self, dev_id: u32) -> String {
        self.path("block", dev_id).display().to_string()
    }
    fn size_file(&self, dev_id: u32) -> String {
        self.path("size", dev_id).display().to_string()
    }
    fn sequence_file(&self, dev_id: u32) -> String {
        self.path("diskseq", dev_id).display().to_string()
    }
    fn timeout_file(&self, dev_id: u32) -> String {
        self.path("io_timeout", dev_id).display().to_string()
    }
    fn is_block_node(&self, _path: &str) -> bool {
        false
    }
}

#[test]
fn a_disk_is_its_sequence_number_and_its_bytes_and_an_unstarted_device_has_none() {
    let files = Files(tempfile::tempdir().unwrap());
    assert_eq!(disk_identity(&files, 3).unwrap(), None);
    files.write("diskseq", 3, "812\n");
    files.write("size", 3, "2048\n");
    assert_eq!(
        disk_identity(&files, 3).unwrap(),
        Some(DiskIdentity {
            sequence: 812,
            bytes: 1 << 20
        })
    );
    // What cannot be read is an error, and never another disk.
    files.write("diskseq", 3, "not a number");
    assert!(disk_identity(&files, 3).is_err());
}

#[test]
fn a_recovery_waits_past_the_request_timeout_that_the_device_states() {
    let files = Files(tempfile::tempdir().unwrap());
    assert_eq!(quiesce_wait(&files, 3), Duration::from_secs(40));
    files.write("io_timeout", 3, "5000\n");
    assert_eq!(quiesce_wait(&files, 3), Duration::from_secs(15));
}

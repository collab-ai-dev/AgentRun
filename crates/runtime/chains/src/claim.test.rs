use std::os::unix::fs::PermissionsExt;

use super::*;

#[test]
fn a_directory_of_this_boot_is_kept_and_one_of_another_is_discarded_whole() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("decoded");
    // No directory yet: a fresh one of this boot.
    assert_eq!(claim_for_boot(&dir, "boot-1").unwrap(), Claimed::Fresh);
    assert_eq!(fs::read_to_string(dir.join(BOOT_FILE)).unwrap(), "boot-1");
    fs::write(dir.join("image"), b"decoded").unwrap();
    fs::set_permissions(&dir, fs::Permissions::from_mode(0o750)).unwrap();
    // The same boot again changes nothing, however often.
    for _ in 0..2 {
        assert_eq!(claim_for_boot(&dir, "boot-1").unwrap(), Claimed::Kept);
        assert_eq!(fs::read(dir.join("image")).unwrap(), b"decoded");
    }
    // Another boot: the whole directory is aside, and a fresh one with its mode stands.
    let claimed = claim_for_boot(&dir, "boot-2").unwrap();
    let aside = home.path().join("decoded-discarded-0");
    assert_eq!(
        claimed,
        Claimed::Discarded {
            discarded: aside.clone()
        }
    );
    assert_eq!(fs::read(aside.join("image")).unwrap(), b"decoded");
    assert!(!dir.join("image").exists());
    assert_eq!(fs::read_to_string(dir.join(BOOT_FILE)).unwrap(), "boot-2");
    let mode = fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o750);
    // A third boot before the first removal ended takes the next name.
    assert_eq!(
        claim_for_boot(&dir, "boot-3").unwrap(),
        Claimed::Discarded {
            discarded: home.path().join("decoded-discarded-1")
        }
    );
    // A start removes all that it finds, and leaves what only looks alike.
    fs::create_dir(home.path().join("decoded-discarded-x")).unwrap();
    fs::create_dir(home.path().join("decoded-discarded-")).unwrap();
    assert_eq!(remove_discarded(&dir).unwrap(), 2);
    assert_eq!(remove_discarded(&dir).unwrap(), 0);
    assert!(home.path().join("decoded-discarded-x").exists());
    assert!(home.path().join("decoded-discarded-").exists());
    assert_eq!(claim_for_boot(&dir, "boot-3").unwrap(), Claimed::Kept);
}

#[test]
fn a_directory_that_names_no_boot_is_of_another_boot() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("scratch-bases");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("base"), b"formatted").unwrap();
    assert!(matches!(
        claim_for_boot(&dir, "boot-1").unwrap(),
        Claimed::Discarded { .. }
    ));
    assert!(!dir.join("base").exists());
    // A boot's name that a reset cut short is another boot too.
    fs::write(dir.join(BOOT_FILE), b"").unwrap();
    assert!(matches!(
        claim_for_boot(&dir, "boot-1").unwrap(),
        Claimed::Discarded { .. }
    ));
    assert_eq!(remove_discarded(&dir).unwrap(), 2);
}

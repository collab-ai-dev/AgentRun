use std::os::unix::fs::PermissionsExt;

use super::*;

#[test]
fn a_directory_of_this_boot_is_kept_and_one_of_another_is_discarded_whole() {
    let temporary = tempfile::tempdir().unwrap();
    // A claim names the directory itself, and the way to a temporary one may lead over a link.
    let home = fs::canonicalize(temporary.path()).unwrap();
    let dir = home.join("decoded");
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
    let aside = home.join("decoded-discarded-0");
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
            discarded: home.join("decoded-discarded-1")
        }
    );
    // A start removes all that it finds, and leaves what only looks alike.
    fs::create_dir(home.join("decoded-discarded-x")).unwrap();
    fs::create_dir(home.join("decoded-discarded-")).unwrap();
    assert_eq!(remove_discarded(&dir).unwrap(), 2);
    assert_eq!(remove_discarded(&dir).unwrap(), 0);
    assert!(home.join("decoded-discarded-x").exists());
    assert!(home.join("decoded-discarded-").exists());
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

#[test]
fn a_store_that_a_link_leads_to_is_claimed_where_it_is_and_the_link_stays() {
    let (home, disk) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let store = disk.path().join("store");
    fs::create_dir(&store).unwrap();
    fs::write(store.join("object"), b"torn").unwrap();
    let link = home.path().join("published");
    std::os::unix::fs::symlink(&store, &link).unwrap();
    assert!(matches!(
        claim_for_boot(&link, "boot-1").unwrap(),
        Claimed::Discarded { .. }
    ));
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(boot_of(&store).as_deref(), Some("boot-1"));
    assert!(!link.join("object").exists());
    assert_eq!(remove_discarded(&link).unwrap(), 1);
    assert_eq!(claim_for_boot(&link, "boot-1").unwrap(), Claimed::Kept);
}

#[test]
fn a_store_that_is_a_whole_filesystem_is_emptied_where_it_is() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("hydrated");
    fs::create_dir_all(dir.join("lost+found")).unwrap();
    fs::create_dir(dir.join("staging")).unwrap();
    fs::write(dir.join("object"), b"torn").unwrap();
    fs::write(dir.join(BOOT_FILE), b"boot-1").unwrap();
    // A claim that was stopped in the middle: some is aside, and the old boot was named still.
    fs::create_dir(dir.join(".discarded-0")).unwrap();
    let claimed = claim_within(&dir, "boot-2").unwrap();
    let aside = dir.join(".discarded-1");
    assert_eq!(
        claimed,
        Claimed::Discarded {
            discarded: aside.clone()
        }
    );
    assert_eq!(fs::read(aside.join("object")).unwrap(), b"torn");
    assert!(aside.join("staging").is_dir());
    assert!(!dir.join("object").exists() && dir.join("lost+found").exists());
    assert_eq!(claim_for_boot(&dir, "boot-2").unwrap(), Claimed::Kept);
    assert_eq!(remove_discarded(&dir).unwrap(), 2);
    assert!(!aside.exists());
}

#[test]
fn a_directory_in_use_that_names_no_boot_is_kept_unless_the_host_was_reset() {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("snapshots");
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("checkpoint"), b"whole").unwrap();
    assert_eq!(claim_in_use(&dir, "boot-1", false).unwrap(), Claimed::Kept);
    assert_eq!(boot_of(&dir).as_deref(), Some("boot-1"));
    assert!(dir.join("checkpoint").exists());
    // The name was lost, and the caller knows of a reset.
    fs::remove_file(dir.join(BOOT_FILE)).unwrap();
    assert!(matches!(
        claim_in_use(&dir, "boot-1", true).unwrap(),
        Claimed::Discarded { .. }
    ));
    assert!(!dir.join("checkpoint").exists());
    // One that names another boot goes, whatever the caller knows.
    fs::write(dir.join("checkpoint"), b"torn").unwrap();
    assert!(matches!(
        claim_in_use(&dir, "boot-2", false).unwrap(),
        Claimed::Discarded { .. }
    ));
    assert!(!dir.join("checkpoint").exists());
    // None yet: a fresh one.
    let other = home.path().join("retained-bases");
    assert_eq!(
        claim_in_use(&other, "boot-2", false).unwrap(),
        Claimed::Fresh
    );
    assert_eq!(boot_of(&other).as_deref(), Some("boot-2"));
}

#[test]
fn two_claims_at_once_end_with_one_claimed_directory_and_neither_takes_the_others() {
    for _ in 0..20 {
        let home = tempfile::tempdir().unwrap();
        let dir = home.path().join("published");
        fs::create_dir(&dir).unwrap();
        fs::write(dir.join("object"), b"torn").unwrap();
        let outcomes: Vec<Claimed> = std::thread::scope(|scope| {
            let claims: Vec<_> = (0..4)
                .map(|n| {
                    let dir = &dir;
                    scope.spawn(move || {
                        let claimed = claim_for_boot(dir, "boot-2").unwrap();
                        // What a claimer writes at once is not moved aside by a later claim.
                        fs::write(dir.join(format!("new-{n}")), b"whole").unwrap();
                        claimed
                    })
                })
                .collect();
            claims
                .into_iter()
                .map(|claim| claim.join().unwrap())
                .collect()
        });
        let discarded = outcomes
            .iter()
            .filter(|claimed| matches!(claimed, Claimed::Discarded { .. }))
            .count();
        assert_eq!(discarded, 1, "{outcomes:?}");
        assert!((0..4).all(|n| dir.join(format!("new-{n}")).exists()));
        assert!(!dir.join("object").exists());
    }
}

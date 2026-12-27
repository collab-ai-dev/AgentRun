use super::*;

#[test]
fn the_lists_are_read_from_their_files() {
    let dir = tempfile::tempdir().unwrap();
    let allow = dir.path().join("allow");
    let deny = dir.path().join("deny");
    std::fs::write(&allow, "# lab\n10.1.0.0/16\n").unwrap();
    std::fs::write(&deny, "203.0.113.0/24\n").unwrap();
    let set = deny_set_from_files(Some(&allow), Some(&deny), &[]).unwrap();
    assert!(!set.contains("10.1.2.3".parse().unwrap()));
    assert!(set.contains("10.2.0.1".parse().unwrap()));
    assert!(set.contains("203.0.113.9".parse().unwrap()));
    assert_eq!(
        deny_set_from_files(None, None, &[]).unwrap(),
        DenySet::new(&[], &[], &[]).unwrap()
    );
    assert!(read_list(&dir.path().join("missing")).is_err());
    std::fs::write(&deny, "not a network\n").unwrap();
    assert!(deny_set_from_files(None, Some(&deny), &[]).is_err());
    std::fs::write(&allow, "8.8.8.0/24\n").unwrap();
    assert!(deny_set_from_files(Some(&allow), None, &[]).is_err());
}

use super::*;

#[test]
fn a_mirror_lives_while_a_watch_sees_it() {
    let m = Mirrors::default();
    assert!(!m.any());
    m.add(3, 1, b"/proc/7");
    m.add(3, 2, b"/proc/7/status");
    assert!(m.any());
    assert!(m.mirrored(b"/proc/7/status"));
    assert!(
        m.mirrored(b"/proc/7/comm"),
        "an entry of a watched directory"
    );
    assert!(!m.mirrored(b"/proc/8/status"));
    // The directory's watch goes: its mirror stays above the watched node.
    assert_eq!(m.remove(3, 1), None);
    assert_eq!(m.remove(3, 2), Some(b"/proc/7/status".to_vec()));
    assert!(!m.any());
    assert_eq!(m.remove(3, 2), None);
    assert!(mirrors_tree(b"/sys/fs/cgroup/memory.max"));
    assert!(mirrors_tree(b"/proc"));
    assert!(!mirrors_tree(b"/dev/null"));
    assert!(!mirrors_tree(b"/procx"));
}

#[test]
fn watches_the_guest_ended_go_with_their_mirrors() {
    let m = Mirrors::default();
    m.add(3, 1, b"/proc/7/status");
    m.add(3, 2, b"/proc/7/comm");
    m.add(4, 1, b"/proc/7/comm");
    assert_eq!(m.drop_ended(3, &[2]), [b"/proc/7/status".to_vec()]);
    // Watch 2 of 3 ends, but 4's watch still sees its mirror.
    assert_eq!(m.drop_ended(3, &[]), Vec::<Vec<u8>>::new());
    assert!(m.any());
}

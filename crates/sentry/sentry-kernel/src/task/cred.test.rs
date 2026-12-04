use super::*;

#[test]
fn the_root_set_has_sixteen_capabilities() {
    assert_eq!(ROOT_CAPS.count_ones(), 16);
    assert_eq!(ROOT_CAPS, 0x12c_c5ff);
    let root = Credentials::root();
    assert!(root.has(CAP_SYS_ADMIN));
    assert!(!root.has(12));
    assert!(!root.has(64));
}

#[test]
fn a_file_identity_carries_the_six() {
    let root = Credentials::root();
    let id = root.file_identity();
    assert_eq!((id.fsuid, id.fsgid), (0, 0));
    assert_eq!(id.caps, FILE_IDENTITY_CAPS);
    let user = Credentials::for_spawn(1000, 1000, &[5, 3, 5], None, false, None)
        .unwrap_or_else(|e| panic!("{e}"));
    let id = user.file_identity();
    assert_eq!(id.groups, [3, 5]);
    assert_eq!(id.caps, 0);
}

#[test]
fn spawn_credentials() {
    let given = CapSets {
        bounding: 0,
        effective: 1 << CAP_KILL,
        permitted: (1 << CAP_KILL) | (1 << CAP_CHOWN),
        inheritable: 1 << CAP_CHOWN,
        ambient: 1 << CAP_CHOWN,
    };
    let c = Credentials::for_spawn(1000, 1000, &[], Some(given), true, None)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.caps.bounding, ROOT_CAPS);
    assert_eq!(c.caps.effective, 1 << CAP_KILL);
    assert!(c.no_new_privs);
}

#[test]
fn a_change_raises_the_generation_and_a_new_content_takes_a_new_id() {
    let t = ThreadCreds::new(Arc::new(Credentials::root()));
    let (g, id) = (t.generation(), t.id());
    drop(t.commit(Arc::new(Credentials::root())));
    assert_eq!(t.generation(), g + 1);
    assert_eq!(t.id(), id, "the same content keeps its ID");
    let mut c = Credentials::root();
    c.euid = 5;
    drop(t.commit(Arc::new(c)));
    assert_eq!(t.generation(), g + 2);
    assert_ne!(t.id(), id);
    assert_eq!(t.get().euid, 5);
    assert!(!t.in_child_userns());
    t.set_in_child_userns(true);
    assert!(t.in_child_userns());
}

fn user(uid: u32) -> Credentials {
    Credentials::for_spawn(uid, uid, &[], None, false, None).unwrap_or_else(|e| panic!("{e}"))
}

#[test]
fn setuid_away_from_root_clears_the_capabilities() {
    let root = Credentials::root();
    let c = root.set_uid(1000).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!((c.ruid, c.euid, c.suid, c.fsuid), (1000, 1000, 1000, 1000));
    assert_eq!(c.caps.permitted, 0);
    assert_eq!(c.caps.effective, 0);
    // With keep-caps the permitted set stays, effective goes.
    let mut keep = Credentials::root();
    keep.securebits |= SECBIT_KEEP_CAPS;
    let k = keep.set_uid(1000).unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(k.caps.permitted, ROOT_CAPS);
    assert_eq!(k.caps.effective, 0);
    // SECBIT_NOROOT changes nothing of the fix-up: uid 0 is the namespace's root.
    let mut noroot = Credentials::root();
    noroot.securebits |= SECBIT_NOROOT;
    assert_eq!(noroot.set_uid(5).map(|c| c.caps.permitted), Ok(0));
    // Without CAP_SETUID only the real or saved ID.
    assert_eq!(c.set_uid(0).map(|_| ()), Err(Errno::EPERM));
    assert_eq!(c.set_uid(NO_ID).map(|_| ()), Err(Errno::EINVAL));
}

#[test]
fn seteuid_round_trip_through_root() {
    let root = Credentials::root();
    // Effective away from root, the saved ID kept.
    let e = root
        .set_resuid(NO_ID, 1000, NO_ID)
        .unwrap_or_else(|err| panic!("{err}"));
    assert_eq!((e.ruid, e.euid, e.suid), (0, 1000, 0));
    assert_eq!(e.caps.effective, 0);
    assert_eq!(e.caps.permitted, ROOT_CAPS);
    assert_eq!(e.fsuid, 1000);
    // Back: effective takes permitted.
    let back = e
        .set_resuid(NO_ID, 0, NO_ID)
        .unwrap_or_else(|err| panic!("{err}"));
    assert_eq!(back.caps.effective, ROOT_CAPS);
}

#[test]
fn a_no_op_setresuid_keeps_the_filesystem_id_and_an_effective_id_resets_it() {
    let mut c = user(1000);
    c.fsuid = 7;
    let same = c
        .set_resuid(1000, NO_ID, 1000)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(same.fsuid, 7);
    // An effective ID equal to the old one but not to the filesystem ID is a change: the
    // filesystem ID follows the effective one.
    let changed = c
        .set_resuid(NO_ID, 1000, NO_ID)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(changed.fsuid, 1000);
}

#[test]
fn setreuid_sets_the_saved_id() {
    let mut c = user(1000);
    c.suid = 2000;
    let r = c.set_reuid(NO_ID, 2000).unwrap_or_else(|e| panic!("{e}"));
    // The effective ID differs from the old real one: the saved ID follows it.
    assert_eq!((r.ruid, r.euid, r.suid), (1000, 2000, 2000));
    assert_eq!(c.set_reuid(3000, NO_ID).map(|_| ()), Err(Errno::EPERM));
}

#[test]
fn setfsuid_capability_fix_ups() {
    let root = Credentials::root();
    let f = root.set_fsuid(1000).unwrap_or_else(|| panic!("allowed"));
    assert_eq!(f.caps.effective & FS_CAPS, 0);
    assert_eq!(f.caps.effective & (1 << CAP_KILL), 1 << CAP_KILL);
    let back = f.set_fsuid(0).unwrap_or_else(|| panic!("allowed"));
    assert_eq!(back.caps.effective, ROOT_CAPS);
    // Not allowed: no change.
    assert!(user(1000).set_fsuid(5).is_none());
}

#[test]
fn capset_rules() {
    let root = Credentials::root();
    let kill = 1u64 << CAP_KILL;
    let c = root
        .set_caps(kill, kill, 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(c.caps.permitted, kill);
    // Bits past the last capability are dropped.
    let d = root
        .set_caps(kill | (1 << 50), kill | (1 << 50), 0)
        .unwrap_or_else(|e| panic!("{e}"));
    assert_eq!(d.caps.permitted, kill);
    // Effective outside permitted; permitted outside the old.
    assert_eq!(
        c.set_caps(1 << CAP_CHOWN, kill, 0).map(|_| ()),
        Err(Errno::EPERM)
    );
    assert_eq!(c.set_caps(kill, kill | 1, 0).map(|_| ()), Err(Errno::EPERM));
    // Inheritable outside the bounding set.
    assert_eq!(root.set_caps(0, 0, 1 << 12).map(|_| ()), Err(Errno::EPERM));
}

#[test]
fn exec_capabilities() {
    // Root gets its honored set.
    let root = Credentials::root();
    let e = root.for_exec(0, 0, 0o755, true, false, ROOT_CAPS);
    assert_eq!(e.creds.caps.permitted, ROOT_CAPS);
    assert_eq!(e.creds.caps.effective, ROOT_CAPS);
    assert!(!e.secure);
    // A user gets nothing, and an exec of its own is not secure.
    let u = user(1000).for_exec(0, 0, 0o755, true, false, ROOT_CAPS);
    assert_eq!(u.creds.caps.permitted, 0);
    assert!(!u.secure);
    // A set-user-ID root program: the effective ID and the capabilities, secure.
    let s = user(1000).for_exec(0, 0, 0o4755, true, false, ROOT_CAPS);
    assert_eq!(
        (s.creds.ruid, s.creds.euid, s.creds.suid, s.creds.fsuid),
        (1000, 0, 0, 0)
    );
    assert_eq!(s.creds.caps.effective, ROOT_CAPS);
    assert!(s.secure);
    // Not honored (nosuid or no_new_privs): nothing changes.
    let n = user(1000).for_exec(0, 0, 0o4755, false, false, ROOT_CAPS);
    assert_eq!(n.creds.euid, 1000);
    // An unsafe exec keeps the permitted set within the old and puts the IDs back.
    let mut nnp = user(1000);
    nnp.no_new_privs = true;
    let unsafe_exec = nnp.for_exec(0, 0, 0o4755, true, true, ROOT_CAPS);
    assert_eq!(unsafe_exec.creds.euid, 1000);
    assert_eq!(unsafe_exec.creds.caps.permitted, 0);
    // Root that no_new_privs holds back gains nothing it did not hold.
    let mut root_nnp = Credentials::root();
    root_nnp.no_new_privs = true;
    root_nnp.caps.permitted = 1 << CAP_KILL;
    root_nnp.caps.effective = 1 << CAP_KILL;
    let r = root_nnp.for_exec(0, 0, 0o755, true, true, ROOT_CAPS);
    assert_eq!(r.creds.caps.permitted, 1 << CAP_KILL);
    // Set-group-ID needs S_IXGRP.
    let g = user(1000).for_exec(0, 50, 0o2745, true, false, ROOT_CAPS);
    assert_eq!(g.creds.egid, 1000);
    let g = user(1000).for_exec(0, 50, 0o2755, true, false, ROOT_CAPS);
    assert_eq!(g.creds.egid, 50);
    // Keep-caps is cleared at every exec.
    let mut kc = Credentials::root();
    kc.securebits = SECBIT_KEEP_CAPS;
    assert_eq!(
        kc.for_exec(0, 0, 0o755, true, false, ROOT_CAPS)
            .creds
            .securebits,
        0
    );
}

#[test]
fn a_change_of_ids_drops_the_dump_flag() {
    let root = Credentials::root();
    let u = root.set_uid(1000).unwrap_or_else(|e| panic!("{e}"));
    assert!(root.change_drops_dumpable(&u));
    assert!(!u.change_drops_dumpable(&u.clone()));
    let mut gained = u.clone();
    gained.caps.permitted = 1;
    assert!(u.change_drops_dumpable(&gained));
}

#[test]
fn a_fresh_commit_always_takes_a_new_id_and_a_thread_shares_its_creators() {
    let t = ThreadCreds::new(Arc::new(Credentials::root()));
    let id = t.id();
    drop(t.commit_fresh(Arc::new(Credentials::root())));
    assert_ne!(t.id(), id);
    let other = ThreadCreds::new(Arc::new(Credentials::root()));
    other.adopt_id(&t);
    assert_eq!(other.id(), t.id());
}

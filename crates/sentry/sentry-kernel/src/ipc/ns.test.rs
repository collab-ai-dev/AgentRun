use super::*;
use crate::task::cred::ROOT_CAPS;
use crate::task::{CapSets, Credentials};

fn user(uid: u32, gid: u32, groups: &[u32]) -> Credentials {
    Credentials::for_spawn(uid, gid, groups, None, false, None).unwrap()
}

fn perm(key: i32, mode: i32) -> Perm {
    Perm::new(key, mode, &user(1000, 100, &[]))
}

#[test]
fn ids_take_the_next_free_index_and_raise_the_sequence_when_indexes_start_over() {
    let mut r: Registry<()> = Registry::new(MAX_INDEX);
    let a = r.insert(perm(0, 0o600), ()).unwrap();
    let b = r.insert(perm(0, 0o600), ()).unwrap();
    assert_eq!((a.id, b.id), (0, 1));
    r.remove(&a);
    // The next free index after the last: 2, not the freed 0.
    let c = r.insert(perm(0, 0o600), ()).unwrap();
    assert_eq!(c.id, 2);
    assert_eq!(r.max_index(), 2);
    // A lookup checks the whole ID.
    assert!(r.by_id(1).is_ok());
    assert_eq!(r.by_id(1 + (1 << INDEX_SHIFT)).err(), Some(Errno::EINVAL));
    assert_eq!(r.by_id(-1).err(), Some(Errno::EINVAL));
    // An index lookup takes the low 15 bits.
    assert_eq!(r.by_index(1 + (5 << INDEX_SHIFT)).unwrap().id, 1);
}

#[test]
fn the_sequence_cycles_and_wraps_at_65535() {
    let mut r: Registry<()> = Registry::new(MAX_INDEX);
    let mut last = r.insert(perm(0, 0o600), ()).unwrap();
    // One object at a time walks every index, then starts over at 0 with the next sequence.
    for _ in 1..MAX_INDEX {
        r.remove(&last);
        last = r.insert(perm(0, 0o600), ()).unwrap();
    }
    assert_eq!(last.id, (MAX_INDEX - 1) as i32);
    r.remove(&last);
    let again = r.insert(perm(0, 0o600), ()).unwrap();
    assert_eq!(again.id, 1 << INDEX_SHIFT);
    assert_eq!(again.state.lock().perm.seq, 1);
    // At 65,535 the sequence starts over at 0.
    r.seq = SEQ_WRAP - 1;
    r.remove(&again);
    let mut prev = r.insert(perm(0, 0o600), ()).unwrap();
    while prev.index() != 0 {
        r.remove(&prev);
        prev = r.insert(perm(0, 0o600), ()).unwrap();
    }
    assert_eq!(prev.id, 0);
    assert_eq!(r.in_use(), 1);
}

#[test]
fn a_full_table_answers_enospc() {
    let mut r: Registry<()> = Registry::new(3);
    for _ in 0..3 {
        r.insert(perm(0, 0o600), ()).unwrap();
    }
    assert_eq!(r.insert(perm(0, 0o600), ()).err(), Some(Errno::ENOSPC));
}

#[test]
fn keys_find_objects_until_removed_or_made_private() {
    let mut r: Registry<()> = Registry::new(10);
    let a = r.insert(perm(77, 0o600), ()).unwrap();
    assert_eq!(r.by_key(77).unwrap().id, a.id);
    r.forget_key(&a);
    assert!(r.by_key(77).is_none());
    assert!(r.by_id(a.id).is_ok());
    let b = r.insert(perm(78, 0o600), ()).unwrap();
    r.remove(&b);
    assert!(r.by_key(78).is_none());
    assert_eq!(r.max_index(), 0);
}

#[test]
fn the_mode_check_takes_owner_then_group_then_others() {
    let p = Perm {
        key: 1,
        uid: 1000,
        gid: 100,
        cuid: 1001,
        cgid: 101,
        mode: 0o640,
        seq: 0,
    };
    let owner = user(1000, 5, &[]);
    let creator = user(1001, 5, &[]);
    let member = user(2000, 100, &[]);
    let supplementary = user(2000, 5, &[101]);
    let other = user(2000, 5, &[]);
    assert!(p.allows(&owner, &None, READ | WRITE));
    assert!(p.allows(&creator, &None, WRITE));
    assert!(p.allows(&member, &None, READ));
    assert!(!p.allows(&member, &None, WRITE));
    assert!(p.allows(&supplementary, &None, READ));
    assert!(!p.allows(&other, &None, READ));
    // The owner bits apply to the owner even where the group bits would grant more.
    let q = Perm { mode: 0o060, ..p };
    assert!(!q.allows(&owner, &None, READ));
    // CAP_IPC_OWNER passes; root holds it.
    let root = Credentials::root();
    assert!(p.allows(&root, &None, READ | WRITE));
    let mut caps_none = user(0, 0, &[]);
    caps_none.caps = CapSets::default();
    assert!(!q.allows(&caps_none, &None, READ));
    assert_ne!(ROOT_CAPS, 0);
}

#[test]
fn a_change_needs_the_owner_or_creator_or_sys_admin() {
    let p = perm(1, 0o600);
    assert!(p.may_change(&user(1000, 1, &[]), &None));
    assert!(!p.may_change(&user(1001, 1, &[]), &None));
    assert!(p.may_change(&Credentials::root(), &None));
}

#[test]
fn the_permission_record_is_48_bytes_and_ipc_set_takes_owner_group_and_mode() {
    let mut p = Perm {
        key: 0x1234,
        uid: 1,
        gid: 2,
        cuid: 3,
        cgid: 4,
        mode: 0o1640,
        seq: 9,
    };
    let mut out = [0u8; PERM_SIZE];
    p.encode(&mut out, &None);
    assert_eq!(get_u32(&out, 0), 0x1234);
    assert_eq!(get_u32(&out, 12), 3);
    assert_eq!(get_u16(&out, 20), 0o1640);
    assert_eq!(get_u16(&out, 24), 9);
    let mut rec = [0u8; PERM_SIZE];
    put_u32(&mut rec, 4, 50);
    put_u32(&mut rec, 8, 60);
    put_u16(&mut rec, 20, 0o7777);
    p.set_from(&rec, &None).unwrap();
    assert_eq!((p.uid, p.gid, p.mode), (50, 60, 0o1777));
    put_u32(&mut rec, 4, u32::MAX);
    assert_eq!(p.set_from(&rec, &None), Err(Errno::EINVAL));
}

#[test]
fn get_answers_in_the_kernels_order() {
    let reg: Lock<Registry<u32>> = Lock::new(Registry::new(10));
    let owner = user(1000, 100, &[]);
    let other = user(2000, 200, &[]);
    let make = |size: u32| {
        let owner = &owner;
        move |r: &mut Registry<u32>| Ok(r.insert(Perm::new(5, IPC_CREAT | 0o600, owner), size)?.id)
    };
    let check = |want: u32| {
        move |s: &u32| {
            if want > *s {
                Err(Errno::EINVAL)
            } else {
                Ok(())
            }
        }
    };
    // A key that names none: ENOENT without IPC_CREAT.
    let r = get(
        &reg,
        &owner,
        GetRules {
            owner: &None,
            key: 5,
            flags: 0,
            check: &check(1),
        },
        make(10),
    );
    assert_eq!(r, Err(Errno::ENOENT));
    let id = get(
        &reg,
        &owner,
        GetRules {
            owner: &None,
            key: 5,
            flags: IPC_CREAT,
            check: &check(1),
        },
        make(10),
    )
    .unwrap();
    // EEXIST before the size check, the size check before the mode check.
    let r = get(
        &reg,
        &other,
        GetRules {
            owner: &None,
            key: 5,
            flags: IPC_CREAT | IPC_EXCL,
            check: &check(99),
        },
        make(10),
    );
    assert_eq!(r, Err(Errno::EEXIST));
    let r = get(
        &reg,
        &other,
        GetRules {
            owner: &None,
            key: 5,
            flags: 0o600,
            check: &check(99),
        },
        make(10),
    );
    assert_eq!(r, Err(Errno::EINVAL));
    let r = get(
        &reg,
        &other,
        GetRules {
            owner: &None,
            key: 5,
            flags: 0o600,
            check: &check(1),
        },
        make(10),
    );
    assert_eq!(r, Err(Errno::EACCES));
    let r = get(
        &reg,
        &owner,
        GetRules {
            owner: &None,
            key: 5,
            flags: 0o600,
            check: &check(1),
        },
        make(10),
    );
    assert_eq!(r, Ok(id));
    // The private key always makes one.
    let p = get(
        &reg,
        &other,
        GetRules {
            owner: &None,
            key: IPC_PRIVATE,
            flags: 0,
            check: &check(1),
        },
        make(1),
    )
    .unwrap();
    assert_ne!(p, id);
}

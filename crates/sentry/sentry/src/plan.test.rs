use super::*;
use crate::cli::BindFlags;

fn tenant() -> TenantUser {
    TenantUser {
        uid: 1000,
        gid: 1001,
        groups: vec![27, 0],
    }
}

#[test]
fn the_own_identity_keeps_0x4df_and_the_one_user_nothing() {
    let own = Identity::Own.plan(false);
    let kept: u64 = (0..64u32)
        .filter(|c| !own.drop_bounding.contains(c))
        .map(|c| 1u64 << c)
        .sum();
    assert_eq!(kept, 0x4df);
    assert_eq!((own.uid, own.gid, own.keep_caps), (65_533, 65_533, true));
    assert_eq!((own.effective, own.permitted), (0x41f, 0x4df));
    assert!(!own.dumpable, "dumpable only with a user namespace");
    assert!(Identity::Own.plan(true).dumpable);

    let one = Identity::OneUser(tenant()).plan(false);
    assert_eq!(one.drop_bounding.len(), 64);
    assert_eq!((one.uid, one.gid), (1000, 1001));
    assert_eq!(one.groups, vec![27, 0]);
    assert_eq!((one.effective, one.permitted, one.keep_caps), (0, 0, false));
    assert!(one.check_empty && one.dumpable);
    assert_eq!(SET_ID_CAPS | EFFECTIVE, PERMITTED);
}

#[test]
fn the_ping_range_holds_the_group() {
    assert_eq!(ping_range("1 0", 65_533), Ok(Some((65_533, 65_533))));
    assert_eq!(ping_range("0 2147483647", 65_533), Ok(None));
    assert_eq!(ping_range("100 200", 65_533), Ok(Some((100, 65_533))));
    assert_eq!(
        ping_range("70000 80000\n", 65_533),
        Ok(Some((65_533, 80_000)))
    );
    assert!(ping_range("1", 5).is_err());
    assert!(ping_range("a b", 5).is_err());
    assert!(ping_range("1 2 3", 5).is_err());
    assert_eq!(Identity::OneUser(tenant()).ping_group(), 1001);
    assert_eq!(Identity::Own.ping_group(), 65_533);
}

#[test]
fn landlock_rights_by_rule() {
    assert_eq!(Beneath::Writable.rights(), 0x77BF);
    assert_eq!(Beneath::Writable.rights() & landlock::DEVICES, 0);
    assert_eq!(
        Beneath::Writable.rights() | landlock::DEVICES,
        landlock::ALL_FS
    );
    assert_eq!(Beneath::ProcSelf.rights(), 0xC);
    assert_eq!(Beneath::ProcEntry { dir: false }.rights(), 0x4);
    assert_eq!(Beneath::OneFile.rights(), 0x4007);
    assert_eq!(handled_fs(true), 0xFFFF);
    assert_eq!(handled_fs(false), 0x8840);
    assert_eq!(PROC_ENTRIES.len(), 21);
}

#[test]
fn view_flags_follow_the_three_rules() {
    use flags::*;
    let base = ST_NOSUID | ST_NODEV | ST_RELATIME;
    assert_eq!(
        view_flags(base, None),
        MS_NODEV | MS_RELATIME,
        "a base never shows nosuid"
    );
    let named = BindFlags {
        read_only: true,
        nosuid: true,
        nodev: false,
        noexec: false,
    };
    assert_eq!(
        view_flags(base, Some(named)),
        MS_RDONLY | MS_NOSUID | MS_RELATIME,
        "the letters name the four"
    );
    let ro_base = ST_RDONLY | ST_NOEXEC | ST_NODEV;
    assert_eq!(
        view_flags(ro_base, Some(BindFlags::default())),
        MS_RDONLY | MS_NOEXEC,
        "the view never says less than the kernel enforces"
    );
}

#[test]
fn copies_set_their_attributes() {
    use attr::*;
    let f = BindFlags {
        read_only: true,
        nosuid: false,
        nodev: false,
        noexec: true,
    };
    assert_eq!(CopyKind::Directory(None).attributes(), NODEV | NOSUID);
    assert_eq!(CopyKind::Directory(Some(f)).attributes(), 0xF);
    assert_eq!(CopyKind::ReadTree.attributes(), 0xF);
    assert_eq!(CopyKind::BindPoint.attributes(), 0xF);
    assert_eq!(
        CopyKind::File(BindFlags::default()).attributes(),
        NODEV | NOSUID
    );
}

#[test]
fn the_launcher_uid_is_read_from_a_map() {
    assert_eq!(launcher_uid(false, "", 65_534, 65_533), Ok(0));
    assert_eq!(
        launcher_uid(true, "         0     100000      65536\n", 65_534, 65_533),
        Ok(65_534),
        "no outside 0: the overflow ID"
    );
    assert_eq!(
        launcher_uid(true, "0 100000 65536\n65534 0 1\n", 65_534, 65_533),
        Ok(65_534)
    );
    assert_eq!(launcher_uid(true, "5 0 1\n", 65_534, 65_533), Ok(5));
    assert!(launcher_uid(true, "65533 0 1\n", 65_534, 65_533).is_err());
    assert_eq!(launcher_uid(true, "7 0 0\n", 65_534, 65_533), Ok(65_534));
}

#[test]
fn closing_keeps_0_to_2_and_the_named_and_ignores_minus_1() {
    assert_eq!(close_gaps(&[]), vec![(3, u32::MAX)]);
    assert_eq!(close_gaps(&[-1, 5, 3]), vec![(4, 4), (6, u32::MAX)]);
    assert_eq!(close_gaps(&[1, 9]), vec![(3, 8), (10, u32::MAX)]);
}

#[test]
fn maps_give_the_executable_ranges_and_the_vdso() {
    let maps = parse_maps(
        "555555554000-555555556000 r--p 00000000 08:01 1 /bin/s\n\
         555555556000-555555600000 r-xp 00002000 08:01 1 /bin/s\n\
         7ffff7fc1000-7ffff7fc3000 r-xp 00000000 00:00 0 [vdso]\n\
         ffffffffff600000-ffffffffff601000 --xp 00000000 00:00 0 [vsyscall]\n",
    );
    let ranges = exec_ranges(&maps);
    assert_eq!(
        ranges,
        vec![
            (0x5555_5555_6000, 0x5555_5560_0000),
            (0x7fff_f7fc_1000, 0x7fff_f7fc_3000)
        ]
    );
    assert_eq!(text_range(&ranges, 0x5555_5556_0000), Some(ranges[0]));
    assert_eq!(text_range(&ranges, 0x1), None);
    assert_eq!(
        vdso_range(&maps),
        Some((0x7fff_f7fc_1000, 0x7fff_f7fc_3000))
    );
}

#[test]
fn the_vdso_place_never_touches_a_range() {
    let ranges: Vec<(u64, u64)> = (0..256u64)
        .map(|i| {
            let s = 0x7f00_1000_0000 + i * 0x10_0000;
            (s, s + 0x2000)
        })
        .collect();
    for r in (0..1u64 << 27).step_by(997).take(4096) {
        let p = vdso_place(r, &ranges);
        assert_eq!(p % 4096, 0);
        for &(s, e) in &ranges {
            assert!(p + 64 * 4096 <= s || p >= e, "{p:#x} touches {s:#x}-{e:#x}");
        }
    }
    assert_eq!(vdso_place(0, &[]), 0x7f00_1000_0000);
}

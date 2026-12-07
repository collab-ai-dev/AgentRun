#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::HashSet;

use super::*;

const TREE: &str = "/run/agentrun-tenant";

/// A line of `mountinfo`.
fn line(id: u64, parent: u64, point: &str, options: &str, filesystem: &str) -> String {
    format!("{id} {parent} 0:{id} / {point} {options} shared:1 - {filesystem} src rw\n")
}

fn table(lines: &[String]) -> String {
    lines.concat()
}

#[test]
fn the_view_is_the_mounts_below_the_tree_by_tenant_path_less_the_pseudo_filesystems() {
    let text = table(&[
        line(1, 0, "/", "ro,relatime", "tmpfs"),
        line(2, 1, "/run", "rw,nosuid,nodev,relatime", "tmpfs"),
        line(10, 2, TREE, "rw,relatime", "overlay"),
        line(
            11,
            10,
            &format!("{TREE}/run"),
            "rw,nosuid,nodev,relatime",
            "tmpfs",
        ),
        line(
            12,
            11,
            &format!("{TREE}/run/agentrun-tools"),
            "ro,nosuid,nodev,noatime",
            "ext4",
        ),
        line(13, 10, &format!("{TREE}/proc"), "rw", "proc"),
        line(
            14,
            13,
            &format!("{TREE}/proc/sys/fs/binfmt_misc"),
            "rw",
            "binfmt_misc",
        ),
        line(
            15,
            10,
            &format!("{TREE}/my\\040data"),
            "rw,noexec,nodiratime",
            "nfs",
        ),
        line(16, 2, "/run/agentrun-tenant-other", "rw", "tmpfs"),
    ]);
    let view = view(&text, TREE);
    assert_eq!(
        view.keys().collect::<Vec<_>>(),
        ["/my data", "/run", "/run/agentrun-tools"]
    );
    assert_eq!(view["/run"].id, 11);
    assert_eq!(
        view["/run/agentrun-tools"].flags,
        BindFlags {
            read_only: true,
            noatime: true,
            ..BindFlags::default()
        }
    );
    let data = view["/my data"].flags;
    assert!(data.noexec && data.nodiratime && !data.read_only);
    // Neither noatime nor relatime: the remount asks strictatime.
    assert!(data.strictatime());
    assert!(!view["/run"].flags.strictatime());
}

#[test]
fn the_last_line_of_a_path_wins_and_what_sat_on_the_covered_mount_is_left_out() {
    let text = table(&[
        line(10, 1, TREE, "rw", "overlay"),
        line(20, 10, &format!("{TREE}/data"), "rw", "ext4"),
        line(21, 20, &format!("{TREE}/data/sub"), "rw", "tmpfs"),
        line(22, 10, &format!("{TREE}/data"), "ro", "nfs"),
    ]);
    let view = view(&text, TREE);
    assert_eq!(view.keys().collect::<Vec<_>>(), ["/data"]);
    assert_eq!(view["/data"].id, 22);
    assert!(view["/data"].flags.read_only);
    // No tree mount: nothing reaches a mount below it.
    assert!(
        super::view(
            &table(&[line(20, 10, &format!("{TREE}/data"), "rw", "ext4")]),
            TREE
        )
        .is_empty()
    );
}

#[test]
fn a_mount_over_a_mount_sits_on_the_one_it_covers() {
    // The kernel makes the covered mount the parent of the one over it.
    let text = table(&[
        line(10, 1, TREE, "rw", "overlay"),
        line(20, 10, &format!("{TREE}/data"), "ro", "tmpfs"),
        line(21, 20, &format!("{TREE}/data"), "rw", "nfs"),
        line(22, 21, &format!("{TREE}/data/sub"), "rw", "tmpfs"),
        line(23, 20, &format!("{TREE}/data/hidden"), "rw", "tmpfs"),
        line(30, 10, &format!("{TREE}/proc"), "rw", "proc"),
        line(31, 30, &format!("{TREE}/proc"), "rw", "tmpfs"),
    ]);
    let view = view(&text, TREE);
    // A mount over the tree's pseudo filesystem is the tenant's: only what sits on proc is not.
    assert_eq!(
        view.keys().collect::<Vec<_>>(),
        ["/data", "/data/sub", "/proc"]
    );
    assert_eq!(view["/data"].id, 21);
    assert_eq!(view["/data/sub"].id, 22);
    assert_eq!(view["/proc"].id, 31);
}

fn bound(id: u64, name: &str) -> Bound {
    Bound {
        id,
        name: name.to_owned(),
        mounted: true,
    }
}

fn viewed(id: u64) -> Viewed {
    Viewed {
        id,
        flags: BindFlags::default(),
    }
}

#[test]
fn a_plan_leaves_the_deepest_first_and_enters_the_shallowest_first() {
    let entered = BTreeMap::from([
        ("/a".to_owned(), vec![bound(1, "m1")]),
        ("/a/b".to_owned(), vec![bound(2, "m2")]),
        ("/c".to_owned(), vec![bound(3, "m3")]),
        ("/d".to_owned(), vec![bound(4, "m4")]),
    ]);
    let view = BTreeMap::from([
        ("/c".to_owned(), viewed(3)),
        ("/d".to_owned(), viewed(9)),
        ("/e".to_owned(), viewed(5)),
        ("/e/f".to_owned(), viewed(6)),
    ]);
    // Mount 4 is gone from the table: its bind leaves before the new mount of /d enters.
    let present = HashSet::from([3, 5, 6, 9]);
    let plan = plan(&entered, &view, &present);
    assert_eq!(plan.leaving, ["/d", "/a/b", "/a"]);
    assert_eq!(
        plan.entering,
        [
            ("/d".to_owned(), viewed(9)),
            ("/e".to_owned(), viewed(5)),
            ("/e/f".to_owned(), viewed(6)),
        ]
    );
    assert_eq!(
        super::plan(
            &BTreeMap::from([("/c".to_owned(), vec![bound(3, "m3")])]),
            &BTreeMap::from([("/c".to_owned(), viewed(3))]),
            &present,
        ),
        Plan::default()
    );
}

#[test]
fn a_mount_over_a_mount_stacks_and_the_covered_bind_shows_again_when_the_top_goes() {
    // A placeholder (1) entered at /data; an export (2) was mounted over it.
    let entered = BTreeMap::from([("/data".to_owned(), vec![bound(1, "m1")])]);
    let over = BTreeMap::from([("/data".to_owned(), viewed(2))]);
    let plan_over = plan(&entered, &over, &HashSet::from([1, 2]));
    assert!(plan_over.leaving.is_empty());
    assert_eq!(plan_over.entering, [("/data".to_owned(), viewed(2))]);

    // The export goes: its bind leaves, and the placeholder's is the path's mount again.
    let stacked = BTreeMap::from([("/data".to_owned(), vec![bound(1, "m1"), bound(2, "m2")])]);
    let back = BTreeMap::from([("/data".to_owned(), viewed(1))]);
    let plan_back = plan(&stacked, &back, &HashSet::from([1]));
    assert_eq!(plan_back.leaving, ["/data"]);
    assert!(plan_back.entering.is_empty());

    // Both go, and a parked tmpfs (3) takes the path: every bind leaves, then the new one enters.
    let parked = BTreeMap::from([("/data".to_owned(), viewed(3))]);
    let plan_parked = plan(&stacked, &parked, &HashSet::from([3]));
    assert_eq!(plan_parked.leaving, ["/data", "/data"]);
    assert_eq!(plan_parked.entering, [("/data".to_owned(), viewed(3))]);

    // A path that left the view takes every bind of it away.
    let gone = plan(&stacked, &BTreeMap::new(), &HashSet::from([1, 2]));
    assert_eq!(gone.leaving, ["/data", "/data"]);
}

#[test]
fn each_bind_of_a_sentry_takes_a_name_of_its_own() {
    let mut entered = Entered::default();
    assert_eq!(entered.name(), "m1");
    assert_eq!(entered.name(), "m2");
    assert!(agentrun_sentry_control::is_plain_name(&entered.name()));
}

use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;

use super::{UpperDisk, mkfs_ext4_command};
use crate::tree::Metadata;

fn owner(path: &Path) -> (u32, u32) {
    let meta = std::fs::metadata(path).unwrap();
    (meta.uid(), meta.gid())
}

fn disk(uid: u32, gid: u32) -> UpperDisk {
    let mut root = Metadata::with_mode(0o755);
    root.uid = uid;
    root.gid = gid;
    root.mtime = 1_600_000_000;
    let mut workspace = Metadata::with_mode(0o2770);
    workspace.uid = uid;
    workspace.gid = gid;
    workspace.mtime = 1_500_000_000;
    UpperDisk {
        size: 64 << 20,
        root,
        direct: vec![
            (
                "/home/user/cache".into(),
                Metadata {
                    uid,
                    gid,
                    ..Metadata::with_mode(0o700)
                },
            ),
            ("/workspace".into(), workspace),
        ],
        uuid: [5; 16],
    }
}

#[test]
fn the_tree_holds_upper_work_and_each_direct_subtree() {
    let scratch = tempfile::tempdir().unwrap();
    let (uid, gid) = owner(scratch.path());
    let dir = scratch.path().join("tree");
    disk(uid, gid).lay_out(&dir, true).unwrap();
    let mode = |p: &str| std::fs::metadata(dir.join(p)).unwrap().permissions().mode() & 0o7777;
    assert_eq!(mode("upper"), 0o755);
    assert_eq!(mode("work"), 0o755);
    assert_eq!(mode("direct"), 0o755);
    assert_eq!(mode("direct/home"), 0o755);
    assert_eq!(mode("direct/home/user"), 0o755);
    assert_eq!(mode("direct/home/user/cache"), 0o700);
    assert_eq!(mode("direct/workspace"), 0o2770);
    let mtime = |p: &str| std::fs::metadata(dir.join(p)).unwrap().mtime();
    assert_eq!(mtime("upper"), 1_600_000_000);
    assert_eq!(mtime("direct/workspace"), 1_500_000_000);
    assert_eq!(mtime("direct/home"), 0);
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(names, super::UPPER_TREE_DIRS);
    // The upper and work directories start empty.
    assert_eq!(std::fs::read_dir(dir.join("upper")).unwrap().count(), 0);
    // An existing tree is never written over.
    assert!(disk(uid, gid).lay_out(&dir, true).is_err());
}

#[test]
fn a_tree_for_a_disk_built_elsewhere_keeps_the_builders_owner() {
    let scratch = tempfile::tempdir().unwrap();
    let mine = owner(scratch.path());
    // Owners the builder may not set are left as the builder's.
    let other = disk(mine.0.wrapping_add(1), mine.1.wrapping_add(1));
    let dir = scratch.path().join("tree");
    other.lay_out(&dir, false).unwrap();
    assert_eq!(owner(&dir.join("upper")), mine);
    assert_eq!(owner(&dir.join("direct/workspace")), mine);
    let mode = std::fs::metadata(dir.join("direct/workspace"))
        .unwrap()
        .permissions()
        .mode();
    assert_eq!(mode & 0o7777, 0o2770);
}

#[test]
fn a_disk_of_a_bad_size_or_direct_subtree_is_refused() {
    let mut d = disk(0, 0);
    d.size = (64 << 20) + 512;
    assert!(d.validate().is_err());
    d.size = 4096;
    assert!(d.validate().is_err());
    let mut d = disk(0, 0);
    d.direct.reverse();
    assert!(d.validate().is_err(), "not ascending");
    let mut d = disk(0, 0);
    d.direct
        .push(("/proc/x".into(), Metadata::with_mode(0o755)));
    assert!(d.validate().is_err());
}

#[test]
fn the_mkfs_command_fixes_everything_that_would_vary() {
    let command = mkfs_ext4_command(
        Path::new("/scratch/tree"),
        Path::new("/out/upper.ext4"),
        &[0xab; 16],
        0,
    );
    assert_eq!(command.get_program(), "mkfs.ext4");
    let args: Vec<String> = command
        .get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    let uuid = "abababab-abab-abab-abab-abababababab";
    assert_eq!(
        args,
        [
            "-q",
            "-F",
            "-t",
            "ext4",
            "-b",
            "4096",
            "-U",
            uuid,
            "-E",
            &format!("lazy_itable_init=0,lazy_journal_init=1,hash_seed={uuid}"),
            "-d",
            "/scratch/tree",
            "/out/upper.ext4",
        ]
    );
    let envs: Vec<_> = command.get_envs().collect();
    assert_eq!(envs.len(), 1);
    assert_eq!(envs[0].0, "E2FSPROGS_FAKE_TIME");
    assert_eq!(envs[0].1.unwrap(), "1");
}

#[cfg(not(target_os = "linux"))]
#[test]
fn building_the_disk_is_refused_off_linux() {
    let scratch = tempfile::tempdir().unwrap();
    let error = disk(0, 0)
        .build(scratch.path(), &scratch.path().join("upper.ext4"))
        .unwrap_err();
    assert!(error.to_string().contains("not supported"), "{error}");
}

// Needs Linux and e2fsprogs: the build drives `mkfs.ext4`; skipped without it.
#[cfg(target_os = "linux")]
#[test]
fn building_the_disk_makes_a_sparse_template_disk() {
    if std::process::Command::new("mkfs.ext4")
        .arg("-V")
        .output()
        .is_err()
    {
        eprintln!("skipped: mkfs.ext4 is not installed (e2fsprogs)");
        return;
    }
    let scratch = tempfile::tempdir().unwrap();
    let (uid, gid) = owner(scratch.path());
    let d = disk(uid, gid);
    let tree = scratch.path().join("tree");
    d.lay_out(&tree, true).unwrap();
    let out = scratch.path().join("upper.ext4");
    let sb = d.build(&tree, &out).unwrap();
    assert_eq!(sb.block_size, 4096);
    assert_eq!(sb.uuid, [5; 16]);
    let meta = std::fs::metadata(&out).unwrap();
    assert_eq!(meta.len(), 64 << 20);
    assert!(meta.blocks() * 512 < meta.len(), "the disk stays sparse");
}

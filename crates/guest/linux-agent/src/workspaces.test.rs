use super::*;

fn places(dir: &Path) -> Places {
    Places {
        uppers: dir.join("disk/workspaces"),
        leaving: dir.join("disk/workspaces.leaving"),
        views: dir.join("views"),
    }
}

fn asked(base: &str, id: &str) -> WorkspaceCreateRequest {
    WorkspaceCreateRequest {
        base_path: base.to_owned(),
        workspace_id: Some(id.to_owned()),
    }
}

/// A workspace without a mount, for what needs none.
fn hold_alone(workspaces: &Workspaces, id: &str, base: &Path) {
    let made = Made {
        base: std::fs::File::open(base).unwrap().into(),
        is_held: AtomicBool::new(false),
        is_mounted: AtomicBool::new(false),
    };
    (workspaces.made.lock()).insert(id.to_owned(), Some(Arc::new(made)));
}

#[test]
fn one_user_at_a_time_has_a_workspace_and_every_other_may_try_again() {
    let dir = tempfile::tempdir().unwrap();
    let workspaces = Workspaces::at(places(dir.path()));
    assert_eq!(
        workspaces.hold("w").unwrap_err().code,
        AgentErrorCode::NotFound
    );
    hold_alone(&workspaces, "w", dir.path());
    let held = workspaces.hold("w").unwrap();
    for refused in [
        workspaces.hold("w").map(|_| ()),
        workspaces.commit("w").map(|_| ()),
        workspaces.delete("w").map(|_| ()),
        workspaces
            .diff("w", &mut std::io::sink(), 1 << 20)
            .map(|_| ()),
    ] {
        let refused = refused.unwrap_err();
        assert_eq!(refused.code, AgentErrorCode::Conflict);
        assert!(refused.retryable);
    }
    drop(held);
    workspaces.hold("w").unwrap();
}

#[test]
fn a_workspace_has_an_absolute_base_and_an_id_of_its_own() {
    let dir = tempfile::tempdir().unwrap();
    let workspaces = Workspaces::at(places(dir.path()));
    let refused = workspaces.create(&asked("relative", "w")).unwrap_err();
    assert_eq!(refused.code, AgentErrorCode::InvalidRequest);
    hold_alone(&workspaces, "w", dir.path());
    let refused = workspaces.create(&asked("/", "w")).unwrap_err();
    assert_eq!(refused.code, AgentErrorCode::Conflict);
    assert!(!refused.retryable);
    for n in 1..WORKSPACES_MOST {
        hold_alone(&workspaces, &format!("w{n}"), dir.path());
    }
    let refused = workspaces.create(&asked("/", "more")).unwrap_err();
    assert_eq!(refused.code, AgentErrorCode::ResourceExhausted);
    assert!(!workspaces.delete("unknown").unwrap());
}

/// Overlays, whiteouts and walks by descriptor are Linux's, and mounts need root.
#[cfg(target_os = "linux")]
mod mounted {
    use std::os::unix::fs::{FileTypeExt as _, MetadataExt as _, PermissionsExt as _, symlink};

    use super::*;
    use crate::testing::in_a_mount_namespace;

    fn write(path: &Path, text: &str) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn read(path: &Path) -> String {
        std::fs::read_to_string(path).unwrap_or_else(|error| format!("{}: {error}", path.display()))
    }

    fn mode(path: &Path) -> u32 {
        std::fs::symlink_metadata(path).unwrap().mode() & 0o7777
    }

    /// A base, and a workspace `w` over it.
    fn made(dir: &Path) -> (PathBuf, Workspaces, PathBuf) {
        let base = dir.join("base");
        write(&base.join("kept"), "kept");
        write(&base.join("changed"), "before");
        write(&base.join("gone"), "gone");
        write(&base.join("old/a"), "a");
        write(&base.join("old/deep/b"), "b");
        write(&base.join("whole/was"), "was");
        write(&base.join("in/kept"), "kept");
        let workspaces = Workspaces::at(places(dir));
        workspaces
            .create(&asked(base.to_str().unwrap(), "w"))
            .unwrap();
        let view = workspaces.places.views.join("w");
        (base, workspaces, view)
    }

    /// What a command does to a workspace.
    fn change(view: &Path) {
        assert_eq!(read(&view.join("changed")), "before");
        write(&view.join("changed"), "after");
        std::fs::remove_file(view.join("gone")).unwrap();
        std::fs::remove_dir_all(view.join("old")).unwrap();
        // A directory in the place of one that went holds nothing of it.
        std::fs::remove_dir_all(view.join("whole")).unwrap();
        write(&view.join("whole/now"), "now");
        write(&view.join("in/new/file"), "new");
        symlink("../kept", view.join("in/link")).unwrap();
        let tool = view.join("in/tool");
        write(&tool, "run");
        std::os::unix::fs::chown(&tool, Some(1000), Some(1001)).unwrap();
        std::fs::set_permissions(&tool, std::fs::Permissions::from_mode(0o6755)).unwrap();
    }

    #[test]
    fn a_commit_writes_every_change_into_the_base_and_ends_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        in_a_mount_namespace(move || {
            let (base, workspaces, view) = made(&root);
            change(&view);
            // Until then nothing of it is the base's.
            assert_eq!(read(&base.join("changed")), "before");
            assert!(base.join("gone").exists());

            let done = workspaces.commit("w").unwrap();
            assert_eq!(read(&base.join("changed")), "after");
            assert_eq!(read(&base.join("kept")), "kept");
            assert!(!base.join("gone").exists());
            assert!(!base.join("old").exists());
            assert!(!base.join("whole/was").exists());
            assert_eq!(read(&base.join("whole/now")), "now");
            assert_eq!(read(&base.join("in/new/file")), "new");
            assert_eq!(
                std::fs::read_link(base.join("in/link")).unwrap(),
                Path::new("../kept")
            );
            let tool = std::fs::metadata(base.join("in/tool")).unwrap();
            assert_eq!((tool.uid(), tool.gid()), (1000, 1001));
            assert_eq!(tool.mode() & 0o7777, 0o755, "no setuid and no setgid");
            assert_eq!(done.bytes_written, 5 + 3 + 3 + 3);
            // changed, gone, old, whole, whole/now, in/new, in/new/file, in/link, in/tool
            assert_eq!(done.files_changed, 9);

            assert_eq!(
                workspaces.hold("w").unwrap_err().code,
                AgentErrorCode::NotFound
            );
            assert!(!view.exists());
            assert!(!workspaces.places.uppers.join("w").exists());
            let leaving = std::fs::read_dir(&workspaces.places.leaving).unwrap();
            assert_eq!(leaving.count(), 0);
        });
    }

    #[test]
    fn a_diff_is_a_layer_of_the_changes_and_leaves_them() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        in_a_mount_namespace(move || {
            let (base, workspaces, view) = made(&root);
            change(&view);
            let mut layer = Vec::new();
            let bytes = workspaces.diff("w", &mut layer, 1 << 20).unwrap();
            assert_eq!(bytes, layer.len() as u64);
            let at = root.join("layer.tar");
            std::fs::write(&at, &layer).unwrap();
            let tar = |options: &[&str]| {
                let told = std::process::Command::new("tar")
                    .args(options)
                    .arg("-f")
                    .arg(&at)
                    .output()
                    .unwrap();
                assert!(told.status.success(), "{told:?}");
                String::from_utf8(told.stdout).unwrap()
            };
            assert_eq!(
                tar(&["-t"]).lines().collect::<Vec<_>>(),
                [
                    "changed",
                    ".wh.gone",
                    "in/",
                    "in/link",
                    "in/new/",
                    "in/new/file",
                    "in/tool",
                    ".wh.old",
                    "whole/",
                    "whole/.wh..wh..opq",
                    "whole/now",
                ]
            );
            let out = root.join("out");
            std::fs::create_dir(&out).unwrap();
            tar(&["-x", "-p", "-C", out.to_str().unwrap()]);
            assert_eq!(read(&out.join("changed")), "after");
            assert_eq!(mode(&out.join("in/tool")), 0o6755);

            // Nothing was written to the base, and the workspace goes on.
            assert_eq!(read(&base.join("changed")), "before");
            assert_eq!(read(&view.join("changed")), "after");
            let refused = workspaces.diff("w", &mut Vec::new(), 1024).unwrap_err();
            assert_eq!(refused.code, AgentErrorCode::Conflict);
            assert!(!refused.retryable);
            assert!(workspaces.delete("w").unwrap());
            assert_eq!(read(&base.join("changed")), "before");
            assert!(!view.exists());
        });
    }

    #[test]
    fn a_commit_goes_over_no_link_that_the_base_got_meanwhile() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        in_a_mount_namespace(move || {
            let (base, workspaces, view) = made(&root);
            write(&view.join("in/new"), "new");
            let outside = root.join("outside");
            std::fs::create_dir(&outside).unwrap();
            std::fs::rename(base.join("in"), base.join("moved")).unwrap();
            symlink(&outside, base.join("in")).unwrap();

            let refused = workspaces.commit("w").unwrap_err();
            assert_eq!(refused.code, AgentErrorCode::Internal);
            assert!(!outside.join("new").exists());
            // The workspace has its changes, and its commit succeeds once the base is as it was.
            assert_eq!(read(&view.join("in/new")), "new");
            std::fs::remove_file(base.join("in")).unwrap();
            std::fs::rename(base.join("moved"), base.join("in")).unwrap();
            workspaces.commit("w").unwrap();
            assert_eq!(read(&base.join("in/new")), "new");
        });
    }

    #[test]
    fn a_commit_replaces_a_file_by_a_directory_and_a_directory_by_a_file() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        in_a_mount_namespace(move || {
            let (base, workspaces, view) = made(&root);
            std::fs::remove_file(view.join("gone")).unwrap();
            write(&view.join("gone/inner"), "inner");
            std::fs::remove_dir_all(view.join("old")).unwrap();
            write(&view.join("old"), "a file");
            workspaces.commit("w").unwrap();
            assert_eq!(read(&base.join("gone/inner")), "inner");
            assert_eq!(read(&base.join("old")), "a file");
        });
    }

    #[test]
    fn a_base_is_a_directory_that_no_link_leads_to() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        in_a_mount_namespace(move || {
            std::fs::create_dir(root.join("real")).unwrap();
            symlink(root.join("real"), root.join("link")).unwrap();
            write(&root.join("file"), "");
            let workspaces = Workspaces::at(places(&root));
            for base in ["link", "link/.", "file", "missing"] {
                let base = root.join(base);
                let refused = workspaces
                    .create(&asked(base.to_str().unwrap(), "w"))
                    .unwrap_err();
                assert_eq!(refused.code, AgentErrorCode::InvalidRequest, "{base:?}");
            }
            // The ID is free again.
            workspaces
                .create(&asked(root.join("real").to_str().unwrap(), "w"))
                .unwrap();
            assert!(workspaces.delete("w").unwrap());
        });
    }

    #[test]
    fn what_an_earlier_boot_left_is_taken_away_however_deep_it_lies() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        // Only a walk by descriptor makes directories this deep, and only such a walk removes them.
        let mut at: OwnedFd = std::fs::File::open(&root).unwrap().into();
        for _ in 0..3_000 {
            rustix::fs::mkdirat(&at, "deeper", rustix::fs::Mode::RWXU).unwrap();
            let flags = rustix::fs::OFlags::DIRECTORY | rustix::fs::OFlags::RDONLY;
            at = rustix::fs::openat(&at, "deeper", flags, rustix::fs::Mode::empty()).unwrap();
            rustix::fs::mknodat(
                &at,
                "pipe",
                rustix::fs::FileType::Fifo,
                rustix::fs::Mode::RUSR,
                0,
            )
            .unwrap();
        }
        let pipe = std::fs::symlink_metadata(root.join("deeper/pipe")).unwrap();
        assert!(pipe.file_type().is_fifo());
        let left = Workspaces::at(Places {
            uppers: root.join("deeper"),
            leaving: root.join("leaving"),
            views: root.join("views"),
        });
        left.leave(&root.join("deeper")).unwrap();
        assert!(!root.join("deeper").exists());
        left.clear();
        assert_eq!(std::fs::read_dir(root.join("leaving")).unwrap().count(), 0);
    }

    #[test]
    fn a_change_that_lies_too_deep_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_path_buf();
        in_a_mount_namespace(move || {
            let (base, workspaces, view) = made(&root);
            let deep = view.join("d/".repeat(DEEP_MOST + 1));
            std::fs::create_dir_all(&deep).unwrap();
            assert!(workspaces.diff("w", &mut Vec::new(), 1 << 20).is_err());
            assert!(workspaces.commit("w").is_err());
            assert!(base.join("kept").exists());
            assert!(workspaces.delete("w").unwrap());
        });
    }
}

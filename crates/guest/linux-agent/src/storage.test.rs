use agentrun_guest_wire::operations::{BlockRoot, NfsMount, ToolkitGuestMount};

use super::*;

/// One mount of the fake table.
#[derive(Clone, Debug)]
struct Mounted {
    source: String,
    point: String,
    fstype: String,
    read_only: bool,
}

/// The mode and owner a directory was given.
type Given = (Option<u32>, Option<(u32, u32)>);

/// A kernel in memory: a mount table, the directories made, and every call.
#[derive(Default)]
struct FakeSys {
    table: Mutex<Vec<Mounted>>,
    calls: Mutex<Vec<String>>,
    busy: Mutex<Vec<String>>,
    present: Mutex<Vec<String>>,
    attributes: Mutex<HashMap<String, Given>>,
    reads: Mutex<Vec<String>>,
}

impl FakeSys {
    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut *self.calls.lock())
    }

    fn top(&self, point: &str) -> Option<Mounted> {
        self.table
            .lock()
            .iter()
            .rev()
            .find(|mount| mount.point == point)
            .cloned()
    }
}

impl MountSys for FakeSys {
    fn mountinfo(&self) -> io::Result<String> {
        Ok(self
            .table
            .lock()
            .iter()
            .enumerate()
            .map(|(i, mount)| {
                format!(
                    "{} 1 0:{i} / {} {} - {} {} rw\n",
                    i + 10,
                    mount.point,
                    if mount.read_only { "ro" } else { "rw" },
                    mount.fstype,
                    mount.source
                )
            })
            .collect())
    }

    fn mount(
        &self,
        source: &str,
        target: &str,
        fstype: &str,
        flags: Flags,
        data: &str,
    ) -> io::Result<()> {
        self.calls
            .lock()
            .push(format!("mount {fstype} {source} {target} {flags:?} {data}"));
        self.table.lock().push(Mounted {
            source: source.to_owned(),
            point: target.to_owned(),
            fstype: fstype.to_owned(),
            read_only: flags.read_only,
        });
        Ok(())
    }

    fn bind(&self, source: &str, target: &str, read_only: bool) -> io::Result<()> {
        self.calls
            .lock()
            .push(format!("bind {source} {target} ro={read_only}"));
        self.table.lock().push(Mounted {
            source: source.to_owned(),
            point: target.to_owned(),
            fstype: "nfs".to_owned(),
            read_only,
        });
        Ok(())
    }

    fn unmount(&self, target: &str, force_detach: bool) -> io::Result<()> {
        if !force_detach && self.busy.lock().iter().any(|busy| busy == target) {
            return Err(io::Error::from_raw_os_error(16));
        }
        self.calls
            .lock()
            .push(format!("unmount {target} force={force_detach}"));
        let mut table = self.table.lock();
        if let Some(at) = table.iter().rposition(|mount| mount.point == target) {
            table.remove(at);
        }
        Ok(())
    }

    fn make_dir(&self, _path: &str) -> io::Result<()> {
        Ok(())
    }

    fn attributes(&self, _path: &str) -> io::Result<Attributes> {
        Ok(Attributes {
            mode: 0o750,
            uid: 1000,
            gid: 1001,
        })
    }

    fn set_attributes(
        &self,
        path: &str,
        mode: Option<u32>,
        owner: Option<(u32, u32)>,
    ) -> io::Result<()> {
        self.attributes
            .lock()
            .insert(path.to_owned(), (mode, owner));
        Ok(())
    }

    fn exists(&self, path: &str) -> bool {
        self.present.lock().iter().any(|present| present == path)
    }

    fn flush_device(&self, device: &str) -> io::Result<()> {
        self.calls.lock().push(format!("flush {device}"));
        Ok(())
    }

    fn holders(&self, _path: &str) -> Vec<String> {
        vec!["42 (python3)".to_owned()]
    }

    fn read_text(&self, path: &str) -> io::Result<String> {
        self.reads.lock().push(path.to_owned());
        Ok("root:x:0:0:root:/root:/bin/sh\nuser:x:1000:1000::/home/user:/bin/sh\n".to_owned())
    }
}

/// A sentry's view, for tests: each release noted; a path in `busy` refuses a strict one.
#[derive(Default)]
struct FakeRelease {
    calls: Mutex<Vec<String>>,
    busy: Mutex<Vec<String>>,
}

impl FakeRelease {
    fn calls(&self) -> Vec<String> {
        std::mem::take(&mut *self.calls.lock())
    }
}

impl Release for FakeRelease {
    fn release(&self, path: &str, strict: bool) -> Result<(), Released> {
        self.calls
            .lock()
            .push(format!("release {path} strict={strict}"));
        if strict && self.busy.lock().iter().any(|busy| busy == path) {
            return Err(Released::Busy(vec!["7 (sqlite3)".to_owned()]));
        }
        Ok(())
    }
}

const TREE: &str = "/run/agentrun-tenant";

fn live(name: &str, path: &str, port: u32, cache: bool, read_only: bool) -> NfsMount {
    NfsMount {
        name: name.into(),
        guest_path: path.into(),
        server: "169.254.0.21".into(),
        port,
        read_only,
        cache,
        cache_secs: None,
        cache_lookups: None,
    }
}

#[test]
fn a_live_mount_goes_over_its_placeholder_and_is_kept_at_its_generation() {
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    let request = MountNfsRequest {
        generation: 7,
        servers_replaced: None,
        mounts: vec![
            live("data", "/data", 2049, true, true),
            live("work", "/work", 2050, false, false),
        ],
    };
    let answer = storage.mount_nfs(&sys, &request).unwrap();
    assert_eq!(answer.names, ["data", "work"]);
    let calls = sys.calls();
    assert_eq!(calls.len(), 4, "{calls:#?}");
    assert!(calls[0].starts_with("mount tmpfs agentrun-placeholder /data"));
    assert!(calls[1].starts_with("mount nfs 169.254.0.21:/ /data"));
    assert!(calls[1].contains("read_only: true"));
    assert!(calls[1].contains("synchronous: true"));
    assert!(calls[1].contains(
        "vers=3,addr=169.254.0.21,proto=tcp,port=2049,mountaddr=169.254.0.21,mountvers=3,mountproto=tcp,mountport=2049,hard,nolock,noacl,nosharecache,acregmin=3"
    ));
    assert!(calls[3].contains("port=2050"));
    assert!(calls[3].contains("noac,lookupcache=none"));
    assert!(calls[3].contains("read_only: false"));

    // The same request again changes nothing.
    storage.mount_nfs(&sys, &request).unwrap();
    assert!(sys.calls().is_empty());

    // A later generation (a restore) detaches the old mount, keeps the placeholder and mounts
    // again.
    let restored = MountNfsRequest {
        generation: 8,
        ..request.clone()
    };
    storage.mount_nfs(&sys, &restored).unwrap();
    let calls = sys.calls();
    assert_eq!(calls[0], "unmount /data force=true");
    assert!(calls[1].starts_with("mount nfs 169.254.0.21:/ /data"));
    assert_eq!(calls.len(), 4, "no placeholder again: {calls:#?}");
    // An earlier generation than the one mounted is refused.
    assert!(storage.mount_nfs(&sys, &request).is_err());
}

#[test]
fn a_live_mount_whose_server_was_replaced_is_mounted_again_at_the_same_generation() {
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    let request = MountNfsRequest {
        generation: 7,
        servers_replaced: None,
        mounts: vec![live("data", "/data", 2049, true, true)],
    };
    storage.mount_nfs(&sys, &request).unwrap();
    sys.calls();

    // A file is open on the mount of the server that is gone: the detach does not wait for it.
    sys.busy.lock().push("/data".into());
    let replaced = MountNfsRequest {
        servers_replaced: Some(true),
        ..request.clone()
    };
    storage.mount_nfs(&sys, &replaced).unwrap();
    let calls = sys.calls();
    assert_eq!(calls.len(), 2, "{calls:#?}");
    assert_eq!(calls[0], "unmount /data force=true");
    assert!(calls[1].starts_with("mount nfs 169.254.0.21:/ /data"));

    // One the guest never mounted is mounted as any other.
    let first = MountNfsRequest {
        generation: 7,
        servers_replaced: Some(true),
        mounts: vec![live("work", "/work", 2050, false, false)],
    };
    storage.mount_nfs(&sys, &first).unwrap();
    let calls = sys.calls();
    assert_eq!(calls.len(), 2, "{calls:#?}");
    assert!(calls[0].starts_with("mount tmpfs agentrun-placeholder /work"));
}

#[test]
fn a_strict_unmount_names_its_holders_and_a_later_mount_comes_back() {
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    let request = MountNfsRequest {
        generation: 1,
        servers_replaced: None,
        mounts: vec![live("data", "/data", 2049, true, false)],
    };
    storage.mount_nfs(&sys, &request).unwrap();
    sys.calls();
    sys.busy.lock().push("/data".into());
    let unmount = UnmountNfsRequest {
        generation: 1,
        names: vec!["data".into()],
    };
    let refused = storage.unmount_nfs(&sys, &unmount).unwrap_err();
    assert!(
        format!("{refused:?}").contains("42 (python3)"),
        "{refused:?}"
    );
    sys.busy.lock().clear();
    storage.unmount_nfs(&sys, &unmount).unwrap();
    assert_eq!(sys.calls(), ["unmount /data force=false"]);
    assert_eq!(
        sys.top("/data").unwrap().source,
        PLACEHOLDER_SOURCE,
        "the placeholder stays"
    );
    // Mounted again over its placeholder, at the same generation.
    storage.mount_nfs(&sys, &request).unwrap();
    let calls = sys.calls();
    assert_eq!(calls.len(), 1, "{calls:#?}");
    assert!(calls[0].starts_with("mount nfs"));
}

#[test]
fn toolkits_mount_the_tree_once_then_binds_and_overlays() {
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    let request = MountToolkitsRequest {
        server: "169.254.0.21".into(),
        port: 2048,
        mounts: vec![
            ToolkitGuestMount {
                index: 0,
                path: "/opt/tools".into(),
                mode: ToolkitGuestMountMode::Ro,
                toolkit: "tk-a".into(),
            },
            ToolkitGuestMount {
                index: 1,
                path: "/opt/sdk".into(),
                mode: ToolkitGuestMountMode::Rw,
                toolkit: "tk-b".into(),
            },
        ],
    };
    let answer = storage.mount_toolkits(&sys, &request).unwrap();
    assert_eq!(answer.paths, ["/opt/tools", "/opt/sdk"]);
    let calls = sys.calls();
    assert!(calls[0].starts_with("mount nfs 169.254.0.21:/mounts /run/agentrun-storage/toolkits"));
    assert!(calls[0].contains("port=2048"));
    assert!(calls[0].contains("mountport=2048"));
    assert!(calls[0].contains(
        "acregmin=3600,acregmax=3600,acdirmin=3600,acdirmax=3600,lookupcache=all,nocto,noacl,hard,nolock,rsize=1048576"
    ));
    assert_eq!(
        calls[1],
        "bind /run/agentrun-storage/toolkits/0 /opt/tools ro=true"
    );
    assert!(calls[2].starts_with("mount overlay agentrun-toolkit /opt/sdk"));
    assert!(calls[2].contains(
        "lowerdir=/run/agentrun-storage/toolkits/1,upperdir=/var/lib/agentrun/toolkit-uppers/tk-b/upper,workdir=/var/lib/agentrun/toolkit-uppers/tk-b/work,index=off,metacopy=off,redirect_dir=nofollow,xino=off"
    ));
    // The upper's root takes the toolkit root's attributes.
    assert_eq!(
        sys.attributes
            .lock()
            .get("/var/lib/agentrun/toolkit-uppers/tk-b/upper"),
        Some(&(Some(0o750), Some((1000, 1001))))
    );
    // Again: everything is in place.
    storage.mount_toolkits(&sys, &request).unwrap();
    assert!(sys.calls().is_empty());

    // A writable mount whose toolkit names no upper is refused.
    let mut bad = request.clone();
    bad.mounts[1].toolkit = "../x".into();
    assert!(storage.mount_toolkits(&sys, &bad).is_err());
    let mut reserved = request;
    reserved.mounts[0].path = "/proc/x".into();
    assert!(storage.mount_toolkits(&sys, &reserved).is_err());
}

#[test]
fn the_tree_of_exports_is_mounted_once_and_each_name_looked_up() {
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    let request = MountExportRequest {
        server: "fd00::1".into(),
        port: 2048,
        path: "/exports".into(),
        name: "tools".into(),
    };
    sys.present.lock().push("/exports/tools".into());
    let answer = storage.mount_export(&sys, &request).unwrap();
    assert_eq!(answer.path, "/exports/tools");
    let calls = sys.calls();
    assert!(calls[0].starts_with("mount tmpfs agentrun-placeholder /exports"));
    assert!(calls[1].starts_with("mount nfs [fd00::1]:/exports /exports"));
    assert!(calls[1].contains("proto=tcp6"));
    assert!(calls[1].contains("lookupcache=positive"));
    let second = MountExportRequest {
        name: "more".into(),
        ..request
    };
    assert!(
        storage.mount_export(&sys, &second).is_err(),
        "not in the tree"
    );
    sys.present.lock().push("/exports/more".into());
    storage.mount_export(&sys, &second).unwrap();
    assert!(sys.calls().is_empty(), "the tree is mounted once");
}

#[test]
fn a_scratch_disk_is_mounted_given_its_root_and_parked_by_a_strict_unmount() {
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    let request = MountBlockRequest {
        generation: 1,
        name: "cache".into(),
        device: "/dev/vdb".into(),
        guest_path: "/cache".into(),
        fs: BlockFilesystem::Ext4,
        root: Some(BlockRoot {
            owner: Some("user".into()),
            mode: Some(0o1777),
        }),
    };
    storage.mount_block(&sys, &request).unwrap();
    let calls = sys.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].starts_with("mount ext4 /dev/vdb /cache"));
    assert!(calls[0].ends_with("noinit_itable"));
    assert!(calls[0].contains("noatime: false"), "{}", calls[0]);
    assert_eq!(
        sys.attributes.lock().get("/cache"),
        Some(&(Some(0o1777), Some((1000, 1000))))
    );
    storage.mount_block(&sys, &request).unwrap();
    assert!(sys.calls().is_empty(), "idempotent");
    let other = MountBlockRequest {
        device: "/dev/vdc".into(),
        ..request.clone()
    };
    assert!(storage.mount_block(&sys, &other).is_err());

    let unmount = UnmountBlockRequest {
        generation: 1,
        name: "cache".into(),
    };
    sys.busy.lock().push("/cache".into());
    assert!(storage.unmount_block(&sys, &unmount).is_err());
    assert!(
        sys.top("/cache").unwrap().source == "/dev/vdb",
        "still mounted"
    );
    sys.busy.lock().clear();
    let answer = storage.unmount_block(&sys, &unmount).unwrap();
    assert_eq!(answer.device.as_deref(), Some("/dev/vdb"));
    let calls = sys.calls();
    assert_eq!(calls[0], "unmount /cache force=false");
    assert_eq!(calls[1], "flush /dev/vdb");
    assert!(calls[2].starts_with("mount tmpfs agentrun-parked /cache"));
    assert!(sys.top("/cache").unwrap().read_only);

    // Mounted again after the capture: the parked tmpfs goes first.
    let again = MountBlockRequest {
        root: None,
        ..request
    };
    storage.mount_block(&sys, &again).unwrap();
    let calls = sys.calls();
    assert_eq!(calls[0], "unmount /cache force=false");
    assert!(calls[1].starts_with("mount ext4 /dev/vdb /cache"));
}

#[test]
fn an_unknown_owner_refuses_the_disk_and_owners_resolve_by_name_or_uid() {
    let passwd = "root:x:0:0:root:/root:/bin/sh\nuser:x:1000:1000::/home/user:/bin/sh\n";
    assert_eq!(resolve_owner("user", passwd), Some((1000, 1000)));
    assert_eq!(resolve_owner("1000", passwd), Some((1000, 1000)));
    assert_eq!(resolve_owner("nobody", passwd), None);
    let sys = FakeSys::default();
    let request = MountBlockRequest {
        generation: 1,
        name: "cache".into(),
        device: "/dev/vdb".into(),
        guest_path: "/cache".into(),
        fs: BlockFilesystem::Xfs,
        root: Some(BlockRoot {
            owner: Some("nobody".into()),
            mode: None,
        }),
    };
    assert!(
        Storage::new(Places::root(), None)
            .mount_block(&sys, &request)
            .is_err()
    );
    assert!(sys.calls().is_empty(), "nothing mounted");
}

fn filesystem(
    tag: &str,
    path: &str,
    read_only: bool,
) -> agentrun_guest_wire::operations::VirtioFsMount {
    agentrun_guest_wire::operations::VirtioFsMount {
        tag: tag.into(),
        mount_point: path.into(),
        read_only,
    }
}

#[test]
fn a_live_filesystem_is_mounted_by_its_tag_once_and_unmounted_strictly() {
    use agentrun_guest_wire::operations::{
        FilesystemMountMode, MountFilesystemsRequest, UnmountFilesystemsRequest,
    };
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    let request = MountFilesystemsRequest {
        generation: 1,
        mode: FilesystemMountMode::Coldplug,
        mounts: vec![
            filesystem("models", "/models", true),
            filesystem("work", "/workspace", false),
        ],
    };
    let answer = storage.mount_filesystems(&sys, &request).unwrap();
    assert_eq!(answer.mounts.len(), 2);
    assert!(answer.mounts[0].read_only && !answer.mounts[1].read_only);
    let calls = sys.calls();
    assert_eq!(calls.len(), 2, "{calls:?}");
    assert!(
        calls[0].starts_with("mount virtiofs models /models"),
        "{calls:?}"
    );
    assert!(sys.top("/models").unwrap().read_only);
    // Again: both are found mounted from their tags.
    storage.mount_filesystems(&sys, &request).unwrap();
    assert!(sys.calls().is_empty());
    // A busy one refuses its unmount, naming its holders.
    sys.busy.lock().push("/workspace".into());
    let refused = storage
        .unmount_filesystems(
            &sys,
            &UnmountFilesystemsRequest {
                generation: 1,
                mounts: vec![filesystem("work", "/workspace", false)],
            },
        )
        .unwrap_err();
    assert!(refused.message.contains("busy"), "{refused:?}");
    sys.busy.lock().clear();
    let unmounted = storage
        .unmount_filesystems(
            &sys,
            &UnmountFilesystemsRequest {
                generation: 1,
                mounts: vec![
                    filesystem("work", "/workspace", false),
                    filesystem("models", "/models", true),
                ],
            },
        )
        .unwrap();
    assert_eq!(unmounted.tags, ["work", "models"]);
    assert!(sys.top("/workspace").is_none() && sys.top("/models").is_none());
    // A bad tag is refused before any call.
    assert!(
        storage
            .mount_filesystems(
                &sys,
                &MountFilesystemsRequest {
                    generation: 1,
                    mode: FilesystemMountMode::Coldplug,
                    mounts: vec![filesystem("a/b", "/x", false)],
                },
            )
            .is_err()
    );
}

#[test]
fn a_sentry_guests_disk_lands_in_the_tree_and_its_copy_is_released_before_its_unmount() {
    let sys = FakeSys::default();
    let release = Arc::new(FakeRelease::default());
    let storage = Storage::new(
        Places::tree(TREE, true),
        Some(Arc::clone(&release) as Arc<dyn Release>),
    );
    let request = MountBlockRequest {
        generation: 1,
        name: "cache".into(),
        device: "/dev/vdb".into(),
        guest_path: "/cache".into(),
        fs: BlockFilesystem::Ext4,
        root: Some(BlockRoot {
            owner: Some("user".into()),
            mode: Some(0o750),
        }),
    };
    let answer = storage.mount_block(&sys, &request).unwrap();
    // The answer names the tenant's path; the mount is at its place in the tree.
    assert_eq!(answer.guest_path, "/cache");
    let calls = sys.calls();
    assert!(calls[0].starts_with(&format!("mount ext4 /dev/vdb {TREE}/cache")));
    // The owner is the tenant's user, in the tenant's range of IDs.
    assert_eq!(*sys.reads.lock(), [format!("{TREE}/etc/passwd")]);
    assert_eq!(
        sys.attributes.lock().get(&format!("{TREE}/cache")),
        Some(&(Some(0o750), Some((101_000, 101_000))))
    );
    assert!(release.calls().is_empty());

    // A tenant holds a file of the sentry's copy: the unmount is busy and never reaches the disk.
    let unmount = UnmountBlockRequest {
        generation: 1,
        name: "cache".into(),
    };
    release.busy.lock().push("/cache".into());
    let refused = storage.unmount_block(&sys, &unmount).unwrap_err();
    assert_eq!(refused.code, agentrun_guest_wire::AgentErrorCode::Conflict);
    assert_eq!(
        refused.message,
        "the scratch disk cache is busy: held by 7 (sqlite3)"
    );
    assert!(sys.calls().is_empty());
    assert_eq!(release.calls(), ["release /cache strict=true"]);

    release.busy.lock().clear();
    storage.unmount_block(&sys, &unmount).unwrap();
    assert_eq!(release.calls(), ["release /cache strict=true"]);
    let calls = sys.calls();
    assert_eq!(calls[0], format!("unmount {TREE}/cache force=false"));
    assert_eq!(calls[1], "flush /dev/vdb");
    assert!(calls[2].starts_with(&format!("mount tmpfs agentrun-parked {TREE}/cache")));

    // Mounted again: the parked tmpfs's copy is released detached before it goes.
    let again = MountBlockRequest {
        root: None,
        ..request
    };
    storage.mount_block(&sys, &again).unwrap();
    assert_eq!(release.calls(), ["release /cache strict=false"]);
    assert_eq!(sys.calls()[0], format!("unmount {TREE}/cache force=false"));
}

#[test]
fn a_sentry_guests_live_mount_and_placeholders_land_in_the_tree() {
    use agentrun_guest_wire::operations::PlaceNfsPlaceholdersRequest;
    let sys = FakeSys::default();
    let release = Arc::new(FakeRelease::default());
    let storage = Storage::new(
        Places::tree(TREE, false),
        Some(Arc::clone(&release) as Arc<dyn Release>),
    );
    let placed = storage
        .place_placeholders(
            &sys,
            &PlaceNfsPlaceholdersRequest {
                guest_paths: vec!["/data/".into()],
            },
        )
        .unwrap();
    assert_eq!(placed.guest_paths, ["/data"]);
    let calls = sys.calls();
    assert_eq!(calls.len(), 1);
    assert!(calls[0].starts_with(&format!("mount tmpfs agentrun-placeholder {TREE}/data")));

    let mount = MountNfsRequest {
        generation: 1,
        servers_replaced: None,
        mounts: vec![live("vol", "/data", 2049, true, false)],
    };
    storage.mount_nfs(&sys, &mount).unwrap();
    let calls = sys.calls();
    assert_eq!(calls.len(), 1, "the placeholder is in place: {calls:?}");
    assert!(calls[0].starts_with(&format!("mount nfs 169.254.0.21:/ {TREE}/data")));

    // A restore's later generation: the copy of the old mount is released detached first.
    let later = MountNfsRequest {
        generation: 2,
        ..mount
    };
    storage.mount_nfs(&sys, &later).unwrap();
    assert_eq!(release.calls(), ["release /data strict=false"]);
    assert_eq!(sys.calls()[0], format!("unmount {TREE}/data force=true"));

    storage
        .unmount_nfs(
            &sys,
            &UnmountNfsRequest {
                generation: 2,
                names: vec!["vol".into()],
            },
        )
        .unwrap();
    assert_eq!(release.calls(), ["release /data strict=true"]);
    assert_eq!(sys.calls(), [format!("unmount {TREE}/data force=false")]);
}

/// Runs `test` on a thread in a mount namespace of its own, every mount private, so nothing it
/// mounts reaches the host's namespace; with no root it is skipped.
#[cfg(target_os = "linux")]
fn in_a_mount_namespace(test: impl FnOnce() + Send + 'static) {
    if !rustix::process::geteuid().is_root() {
        eprintln!("skipped: a mount namespace of its own needs root");
        return;
    }
    let joined = std::thread::spawn(move || {
        #[allow(unsafe_code)]
        // SAFETY: only the mount namespace is unshared, never the descriptor table, so no thread
        // observes descriptors of another table.
        unsafe { rustix::thread::unshare_unsafe(rustix::thread::UnshareFlags::NEWNS) }.unwrap();
        rustix::mount::mount_change(
            "/",
            rustix::mount::MountPropagationFlags::PRIVATE
                | rustix::mount::MountPropagationFlags::REC,
        )
        .unwrap();
        test();
    })
    .join();
    if let Err(panic) = joined {
        std::panic::resume_unwind(panic);
    }
}

// Mounts need root and a namespace of the test's own; `RESOLVE_IN_ROOT` is Linux's.
#[cfg(target_os = "linux")]
#[test]
fn a_sentry_guests_mounts_land_in_its_tree_whatever_link_the_tenant_made_in_a_mount_namespace() {
    let base = tempfile::tempdir().unwrap();
    let root = base.path().to_path_buf();
    in_a_mount_namespace(move || {
        let tree = root.join("tree");
        let outside = root.join("outside");
        std::fs::create_dir_all(tree.join("etc")).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(
            tree.join("etc/passwd"),
            "root:x:0:0::/root:/bin/sh\nuser:x:1000:1000::/home/user:/bin/sh\n",
        )
        .unwrap();
        std::fs::write(outside.join("passwd"), "user:x:7:7::/:/bin/sh\n").unwrap();
        std::os::unix::fs::symlink(&outside, tree.join("escape")).unwrap();
        let tree_path = tree.to_string_lossy().into_owned();
        let places = Places::tree(&tree_path, true);
        let sys = KernelMounts::new(&places);
        let storage = Storage::new(places.clone(), None);

        // A placeholder through the escaping link lands in the tree, if anywhere.
        let placed = storage.place_placeholders(
            &sys,
            &agentrun_guest_wire::operations::PlaceNfsPlaceholdersRequest {
                guest_paths: vec!["/escape/data".into(), "/data".into()],
            },
        );
        assert!(
            placed.is_err(),
            "the link leads to no directory of the tree"
        );
        assert!(!outside.join("data").exists());
        let table = std::fs::read_to_string("/proc/thread-self/mountinfo").unwrap();
        assert!(!table.contains(&outside.to_string_lossy().into_owned()));

        storage
            .place_placeholders(
                &sys,
                &agentrun_guest_wire::operations::PlaceNfsPlaceholdersRequest {
                    guest_paths: vec!["/data".into()],
                },
            )
            .unwrap();
        let table = std::fs::read_to_string("/proc/thread-self/mountinfo").unwrap();
        let placeholder = parse_mountinfo(&table)
            .into_iter()
            .find(|line| line.point == format!("{tree_path}/data"))
            .unwrap();
        assert_eq!(placeholder.source, PLACEHOLDER_SOURCE);

        // The tenant's passwd is read, not the one a link points at; a disk root takes the
        // tenant's IDs in its range.
        assert!(
            sys.read_text(&format!("{tree_path}/etc/passwd"))
                .unwrap()
                .contains("user:x:1000")
        );
        assert!(
            sys.read_text(&format!("{tree_path}/escape/passwd"))
                .is_err()
        );
        sys.make_dir(&format!("{tree_path}/scratch")).unwrap();
        sys.mount(
            "tmpfs",
            &format!("{tree_path}/scratch"),
            "tmpfs",
            Flags::default(),
            "size=1m",
        )
        .unwrap();
        sys.set_attributes(
            &format!("{tree_path}/scratch"),
            Some(0o750),
            Some(places.owner((1000, 1000))),
        )
        .unwrap();
        let given = sys.attributes(&format!("{tree_path}/scratch")).unwrap();
        assert_eq!(
            (given.mode, given.uid, given.gid),
            (0o750, 101_000, 101_000)
        );
        assert!(sys.exists(&format!("{tree_path}/escape")));
        assert!(!sys.exists(&format!("{tree_path}/escape/passwd")));

        // A strict unmount refuses a path through a link; the real path unmounts.
        std::os::unix::fs::symlink("/scratch", tree.join("alias")).unwrap();
        assert!(sys.unmount(&format!("{tree_path}/alias"), false).is_err());
        sys.unmount(&format!("{tree_path}/scratch"), false).unwrap();
        sys.unmount(&format!("{tree_path}/data"), true).unwrap();
    });
}

#[test]
fn a_scratch_disk_is_mounted_noatime_fresh_and_again_where_the_boot_says_noatime() {
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None).with_disk_noatime(true);
    let request = MountBlockRequest {
        generation: 1,
        name: "cache".into(),
        device: "/dev/vdb".into(),
        guest_path: "/cache".into(),
        fs: BlockFilesystem::Ext4,
        root: None,
    };
    storage.mount_block(&sys, &request).unwrap();
    let calls = sys.calls();
    assert!(calls[0].starts_with("mount ext4 /dev/vdb /cache"));
    assert!(calls[0].contains("noatime: true"), "{}", calls[0]);
    storage
        .unmount_block(
            &sys,
            &UnmountBlockRequest {
                generation: 1,
                name: "cache".into(),
            },
        )
        .unwrap();
    let calls = sys.calls();
    // The parked placeholder keeps the kernel's default.
    assert!(calls[2].starts_with("mount tmpfs agentrun-parked /cache"));
    assert!(calls[2].contains("noatime: false"), "{}", calls[2]);
    // Mounted again after a capture: still noatime.
    storage.mount_block(&sys, &request).unwrap();
    let calls = sys.calls();
    assert!(calls[1].starts_with("mount ext4 /dev/vdb /cache"));
    assert!(calls[1].contains("noatime: true"), "{}", calls[1]);
}

#[test]
fn a_cached_mount_s_options_follow_its_bound() {
    let mut bounded = live("work", "/work", 2049, true, false);
    assert!(
        live_options(&bounded).ends_with(LIVE_CACHED),
        "no bound keeps the defaults"
    );
    bounded.cache_secs = Some(600);
    bounded.cache_lookups = Some(NfsCacheLookups::Positive);
    assert!(
        live_options(&bounded).ends_with(
            "acregmin=3,acregmax=600,acdirmin=30,acdirmax=600,lookupcache=positive,nocto"
        )
    );
    bounded.cache_secs = Some(2);
    bounded.cache_lookups = None;
    assert!(
        live_options(&bounded)
            .ends_with("acregmin=2,acregmax=2,acdirmin=2,acdirmax=2,lookupcache=all,nocto")
    );

    // A bound of a mount that is not cached is refused before anything is mounted.
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    let mut uncached = live("data", "/data", 2050, false, false);
    uncached.cache_secs = Some(60);
    let request = MountNfsRequest {
        generation: 1,
        servers_replaced: None,
        mounts: vec![uncached],
    };
    assert!(storage.mount_nfs(&sys, &request).is_err());
    assert!(sys.calls().is_empty());
}

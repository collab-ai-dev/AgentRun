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

    fn read_text(&self, _path: &str) -> io::Result<String> {
        Ok("root:x:0:0:root:/root:/bin/sh\nuser:x:1000:1000::/home/user:/bin/sh\n".to_owned())
    }
}

fn live(name: &str, path: &str, port: u32, cache: bool, read_only: bool) -> NfsMount {
    NfsMount {
        name: name.into(),
        guest_path: path.into(),
        server: "169.254.0.21".into(),
        port,
        read_only,
        cache,
    }
}

#[test]
fn a_live_mount_goes_over_its_placeholder_and_is_kept_at_its_generation() {
    let sys = FakeSys::default();
    let storage = Storage::new();
    let request = MountNfsRequest {
        generation: 7,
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
fn a_strict_unmount_names_its_holders_and_a_later_mount_comes_back() {
    let sys = FakeSys::default();
    let storage = Storage::new();
    let request = MountNfsRequest {
        generation: 1,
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
    let storage = Storage::new();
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
    let storage = Storage::new();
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
    let storage = Storage::new();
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
    assert!(Storage::new().mount_block(&sys, &request).is_err());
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
    let storage = Storage::new();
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

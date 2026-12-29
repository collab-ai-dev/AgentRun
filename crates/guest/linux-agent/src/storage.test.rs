use agentrun_guest_wire::operations::{BlockRoot, NfsMount, ToolkitGuestMount};

use super::*;

/// One mount of the fake table.
#[derive(Clone, Debug)]
struct Mounted {
    source: String,
    point: String,
    fstype: String,
    read_only: bool,
    data: String,
}

/// The mode and owner a directory was given.
type Given = (Option<u32>, Option<(u32, u32)>);

/// A kernel in memory: a mount table, the directories made, and every call.
#[derive(Default)]
struct FakeSys {
    table: Mutex<Vec<Mounted>>,
    calls: Mutex<Vec<String>>,
    busy: Mutex<Vec<String>>,
    /// Targets no NFS mount succeeds at.
    unreachable: Mutex<Vec<String>>,
    present: Mutex<Vec<String>>,
    /// Paths whose lookup fails as one of an image that cannot be read does.
    unreadable: Mutex<Vec<String>>,
    attributes: Mutex<HashMap<String, Given>>,
    reads: Mutex<Vec<String>>,
    /// Write-backs wait here while it is set, and tell that they began.
    hang: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
    /// Devices whose write-back fails.
    broken: Mutex<Vec<String>>,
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
                    "{} 1 0:{i} / {} {} - {} {} rw,{}\n",
                    i + 10,
                    mount.point,
                    if mount.read_only { "ro" } else { "rw" },
                    mount.fstype,
                    mount.source,
                    mount.data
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
        if fstype == "nfs" && self.unreachable.lock().iter().any(|at| at == target) {
            return Err(io::Error::from_raw_os_error(110));
        }
        self.calls
            .lock()
            .push(format!("mount {fstype} {source} {target} {flags:?} {data}"));
        self.table.lock().push(Mounted {
            source: source.to_owned(),
            point: target.to_owned(),
            fstype: fstype.to_owned(),
            read_only: flags.read_only,
            data: data.to_owned(),
        });
        Ok(())
    }

    fn bind(&self, source: &str, target: &str, read_only: bool) -> io::Result<()> {
        self.calls
            .lock()
            .push(format!("bind {source} {target} ro={read_only}"));
        // The kernel names an NFS mount's source down to the directory that is mounted.
        let mut table = self.table.lock();
        let from = table.iter().rev().find_map(|mount| {
            let rest = source.strip_prefix(&mount.point)?;
            Some(format!("{}{rest}", mount.source))
        });
        table.push(Mounted {
            source: from.unwrap_or_else(|| source.to_owned()),
            point: target.to_owned(),
            fstype: "nfs".to_owned(),
            read_only,
            data: String::new(),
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

    fn lookup(&self, path: &str) -> io::Result<()> {
        if self.unreadable.lock().iter().any(|at| at == path) {
            return Err(io::Error::from_raw_os_error(5));
        }
        match self.present.lock().iter().any(|present| present == path) {
            true => Ok(()),
            false => Err(io::ErrorKind::NotFound.into()),
        }
    }

    fn rename(&self, from: &str, to: &str) -> io::Result<()> {
        self.present.lock().push(to.to_owned());
        let mut attributes = self.attributes.lock();
        if let Some(given) = attributes.remove(from) {
            attributes.insert(to.to_owned(), given);
        }
        Ok(())
    }

    fn flush_device(&self, device: &str) -> io::Result<()> {
        self.calls.lock().push(format!("flush {device}"));
        Ok(())
    }

    fn write_back(&self, path: &str, device: &str) -> io::Result<bool> {
        // What the kernel compares: the filesystem on top at the path is the device's.
        if self.top(path).is_none_or(|mount| mount.source != device) {
            self.calls.lock().push(format!("covered {path}"));
            return Ok(false);
        }
        self.calls.lock().push(format!("syncfs {path}"));
        let hang = self.hang.lock().take();
        if let Some((begun, released)) = hang {
            begun.send(()).unwrap();
            released.recv().unwrap();
        }
        if self.broken.lock().iter().any(|broken| broken == device) {
            return Err(io::Error::from_raw_os_error(5));
        }
        Ok(true)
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

fn request_of(generation: u64, mounts: Vec<NfsMount>) -> MountNfsRequest {
    MountNfsRequest {
        generation,
        servers_replaced: None,
        mounts,
    }
}

/// A request that cannot be carried out whole is not begun.
#[test]
fn a_request_with_one_bad_live_mount_mounts_none() {
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    let good = || live("data", "/data", 2049, true, true);
    let cached = |secs| NfsMount {
        cache_secs: Some(secs),
        ..live("work", "/work", 2050, true, false)
    };
    // A scratch disk is mounted at /disk.
    sys.mount("/dev/vdc", "/disk", "ext4", EMPTY_TMPFS, "")
        .unwrap();
    sys.calls();
    let bad = [
        live("data", "/work", 2050, false, false),
        live("work", "/data", 2050, false, false),
        live("work", "/disk", 2050, false, false),
        live("work", "/work", 0, false, false),
        cached(0),
        cached(CACHE_SECS_MAX + 1),
    ];
    for bad in bad {
        let label = format!("{bad:?}");
        let request = request_of(7, vec![good(), bad]);
        assert!(storage.mount_nfs(&sys, &request).is_err(), "{label}");
        assert!(sys.calls().is_empty(), "{label}");
    }
    let unnumbered = request_of(0, vec![good()]);
    assert!(storage.mount_nfs(&sys, &unnumbered).is_err());
    assert_eq!(sys.top("/disk").unwrap().fstype, "ext4");
}

#[test]
fn a_live_mount_from_elsewhere_at_the_same_generation_is_a_conflict() {
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    let request = |mount| request_of(7, vec![mount]);
    let data = |port, cache, read_only| live("data", "/data", port, cache, read_only);
    storage
        .mount_nfs(&sys, &request(data(2049, true, true)))
        .unwrap();
    sys.calls();
    for other in [
        data(2050, true, true),
        data(2049, false, true),
        data(2049, true, false),
        live("data", "/elsewhere", 2049, true, true),
    ] {
        let refused = storage.mount_nfs(&sys, &request(other)).unwrap_err();
        assert!(
            format!("{refused:?}").contains("data is mounted"),
            "{refused:?}"
        );
        assert!(sys.calls().is_empty());
    }
}

/// The memory of one sandbox starts another, whose generations count from the start and whose
/// volume of the same name is another one: nothing of the first is kept, nor held against it.
#[test]
fn a_live_mount_of_the_run_before_a_restore_is_made_again_whatever_its_generation_was() {
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    let mounted = |generation, path, port| {
        let request = request_of(generation, vec![live("data", path, port, false, false)]);
        storage.mount_nfs(&sys, &request).map(|_| sys.calls())
    };
    mounted(3, "/data", 2049).unwrap();
    storage.restored();
    let calls = mounted(1, "/data", 2051).unwrap();
    assert_eq!(calls[0], "unmount /data force=true");
    assert!(calls[1].contains("port=2051"), "{calls:#?}");
    // The restored run is held to its own generations from here on.
    assert!(mounted(1, "/data", 2052).is_err());

    // Elsewhere: the first one goes, and its placeholder stays.
    storage.restored();
    let calls = mounted(1, "/volume", 2053).unwrap();
    assert_eq!(calls[0], "unmount /data force=true");
    assert_eq!(sys.top("/data").unwrap().source, PLACEHOLDER_SOURCE);
    assert_eq!(sys.top("/volume").unwrap().fstype, "nfs");

    // A pause before it was asked for again: no server answers a strict unmount.
    storage.restored();
    let unmount = UnmountNfsRequest {
        generation: 2,
        names: vec!["data".into()],
    };
    storage.unmount_nfs(&sys, &unmount).unwrap();
    assert_eq!(sys.calls(), ["unmount /volume force=true"]);
}

/// The guest runs on after a refused capture: it has the mounts it had, with no request between.
#[test]
fn a_busy_live_mount_gives_back_those_unmounted_before_it() {
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    let names = ["a", "b", "c"];
    let mounts = || {
        let mount = |(i, name): (usize, &&str)| {
            let port = 2049 + u32::try_from(i).unwrap();
            live(name, &format!("/{name}"), port, false, false)
        };
        names.iter().enumerate().map(mount).collect()
    };
    storage.mount_nfs(&sys, &request_of(1, mounts())).unwrap();
    sys.calls();
    sys.busy.lock().push("/c".into());
    // The server of one of them does not answer: that one is asked for again.
    sys.unreachable.lock().push("/b".into());
    let unmount = UnmountNfsRequest {
        generation: 1,
        names: names.map(String::from).to_vec(),
    };
    let refused = storage.unmount_nfs(&sys, &unmount).unwrap_err();
    assert!(format!("{refused:?}").contains("42 (python3)"));
    let calls = sys.calls();
    assert_eq!(calls.len(), 3, "{calls:#?}");
    assert!(calls[2].starts_with("mount nfs 169.254.0.21:/ /a"));
    sys.unreachable.lock().clear();
    storage.mount_nfs(&sys, &request_of(1, mounts())).unwrap();
    let calls = sys.calls();
    assert_eq!(calls.len(), 1, "{calls:#?}");
    assert!(calls[0].starts_with("mount nfs 169.254.0.21:/ /b"));
}

#[test]
fn a_process_that_only_maps_a_file_of_a_mount_is_named() {
    let proc = tempfile::tempdir().unwrap();
    let process = |pid: &str, command: &str, maps: &str| {
        let dir = proc.path().join(pid);
        std::fs::create_dir_all(dir.join("fd")).unwrap();
        std::fs::write(dir.join("comm"), command).unwrap();
        std::fs::write(dir.join("maps"), maps).unwrap();
        dir
    };
    process(
        "12",
        "sqlite3\n",
        "7f00-7f10 rw-s 00000000 00:2a 9 /data/a file.db\n7f20-7f30 r-xp 00000000 08:01 3 /lib/libc.so\n",
    );
    process(
        "13",
        "cat\n",
        "7f00-7f10 r--p 00000000 08:01 4 /database/x\n",
    );
    let proc_path = proc.path().to_str().unwrap();
    assert_eq!(holders_in(proc_path, "/data"), ["12 (sqlite3)"]);
    // One that holds a file open is named alone.
    let open = process("14", "vi\n", "");
    std::os::unix::fs::symlink("/data/b", open.join("fd/3")).unwrap();
    assert_eq!(holders_in(proc_path, "/data"), ["14 (vi)"]);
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
    assert!(answer.mount_us.is_some());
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
    // An overlay takes no `nodev` from the tree below it.
    assert!(calls[2].contains("nodev: true"), "{}", calls[2]);

    // A writable mount whose toolkit names no upper is refused.
    let mut bad = request.clone();
    bad.mounts[1].toolkit = "../x".into();
    assert!(storage.mount_toolkits(&sys, &bad).is_err());
    let mut reserved = request;
    reserved.mounts[0].path = "/proc/x".into();
    assert!(storage.mount_toolkits(&sys, &reserved).is_err());
}

fn two_toolkits() -> MountToolkitsRequest {
    let mount = |index: u32, path: &str, mode| ToolkitGuestMount {
        index,
        path: path.into(),
        mode,
        toolkit: format!("tk-{index}"),
    };
    MountToolkitsRequest {
        server: "169.254.0.21".into(),
        port: 2048,
        mounts: vec![
            mount(0, "/opt/tools", ToolkitGuestMountMode::Ro),
            mount(1, "/opt/sdk", ToolkitGuestMountMode::Rw),
        ],
    }
}

/// What is mounted at a toolkit's path is kept only where it is that toolkit.
#[test]
fn a_toolkit_is_not_taken_for_whatever_is_mounted_at_its_path() {
    let request = two_toolkits();
    let foreign = [
        ("/opt/tools", "ext4", "/dev/vdb", ""),
        // A live mount, and another toolkit of the same server.
        ("/opt/tools", "nfs", "169.254.0.21:/", ""),
        ("/opt/tools", "nfs", "169.254.0.21:/mounts/1", ""),
        ("/opt/sdk", "overlay", "overlay", ""),
        (
            "/opt/sdk",
            "overlay",
            "agentrun-toolkit",
            "lowerdir=/run/agentrun-storage/toolkits/0",
        ),
    ];
    for (point, fstype, source, data) in foreign {
        let sys = FakeSys::default();
        sys.mount(source, point, fstype, Flags::default(), data)
            .unwrap();
        let storage = Storage::new(Places::root(), None);
        let error = storage.mount_toolkits(&sys, &request).unwrap_err();
        assert!(
            error.message.contains(&format!("{point} holds")),
            "{error:?}"
        );
    }
    // A `tmpfs` of the image's own is covered.
    let sys = FakeSys::default();
    sys.mount("tmpfs", "/opt/tools", "tmpfs", Flags::default(), "")
        .unwrap();
    let storage = Storage::new(Places::root(), None);
    storage.mount_toolkits(&sys, &request).unwrap();
    assert_eq!(sys.top("/opt/tools").unwrap().fstype, "nfs");
}

/// A guest that boots again over its disks mounts its toolkits over the uppers it had: what its
/// user gave a toolkit's root stays.
#[test]
fn the_upper_of_an_earlier_boot_keeps_its_attributes() {
    const UPPER: &str = "/var/lib/agentrun/toolkit-uppers/tk-1/upper";
    let request = two_toolkits();
    let first = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    storage.mount_toolkits(&first, &request).unwrap();
    assert_eq!(first.present.lock().as_slice(), [UPPER]);
    assert!(first.attributes.lock().contains_key(UPPER));

    let second = FakeSys::default();
    second.present.lock().push(UPPER.to_owned());
    let storage = Storage::new(Places::root(), None);
    storage.mount_toolkits(&second, &request).unwrap();
    assert!(second.attributes.lock().is_empty());
    assert_eq!(second.top("/opt/sdk").unwrap().fstype, "overlay");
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
    // A name whose image cannot be read is there: the answer carries the cause.
    let third = MountExportRequest {
        name: "third".into(),
        ..second
    };
    sys.unreadable.lock().push("/exports/third".into());
    let error = storage.mount_export(&sys, &third).unwrap_err();
    assert!(
        error.message.contains("cannot look the export third up"),
        "{error:?}"
    );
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
        assert!(sys.lookup(&format!("{tree_path}/escape")).is_ok());
        assert!(sys.lookup(&format!("{tree_path}/escape/passwd")).is_err());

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
fn a_bound_of_a_mount_that_is_not_cached_is_refused_before_anything_is_mounted() {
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

fn disk(name: &str, device: &str, path: &str) -> MountBlockRequest {
    MountBlockRequest {
        generation: 1,
        name: name.into(),
        device: device.into(),
        guest_path: path.into(),
        fs: BlockFilesystem::Ext4,
        root: None,
    }
}

fn write_back(name: &str) -> WriteBackBlockRequest {
    WriteBackBlockRequest {
        name: Some(name.into()),
    }
}

/// Makes the next write-back hang: the first end tells that it began, the second lets it go.
fn hang(sys: &FakeSys) -> (std::sync::mpsc::Receiver<()>, std::sync::mpsc::Sender<()>) {
    let (begun, has_begun) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel();
    *sys.hang.lock() = Some((begun, released));
    (has_begun, release)
}

#[test]
fn a_write_back_syncs_the_disk_s_own_filesystem_and_names_what_it_cannot() {
    let sys = FakeSys::default();
    let storage = Storage::new(Places::root(), None);
    use agentrun_guest_wire::AgentErrorCode;
    // Unknown, and never mounted.
    let unknown = storage
        .write_back_block(&sys, &write_back("work"))
        .unwrap_err();
    assert_eq!(unknown.code, AgentErrorCode::NotFound);
    storage
        .mount_block(&sys, &disk("work", "/dev/vdb", "/work"))
        .unwrap();
    sys.calls();
    // Mounted: one syncfs of the path, and nothing else is written back or frozen.
    let answer = storage.write_back_block(&sys, &write_back("work")).unwrap();
    assert_eq!(answer.name.as_deref(), Some("work"));
    assert_eq!(sys.calls(), ["syncfs /work"]);
    // Each call writes back what is dirty by then: none is answered from an earlier one.
    storage.write_back_block(&sys, &write_back("work")).unwrap();
    assert_eq!(sys.calls(), ["syncfs /work"]);
    // A device that fails is the call's failure, and the next call tries again.
    sys.broken.lock().push("/dev/vdb".into());
    let failed = storage
        .write_back_block(&sys, &write_back("work"))
        .unwrap_err();
    assert_eq!(failed.code, AgentErrorCode::Internal);
    assert!(failed.message.contains("/dev/vdb"), "{failed:?}");
    sys.broken.lock().clear();
    storage.write_back_block(&sys, &write_back("work")).unwrap();
    sys.calls();
    // Another filesystem over the path: a sync there would write the wrong disk back.
    sys.mount("tmpfs", "/work", "tmpfs", Flags::default(), "")
        .unwrap();
    sys.calls();
    let covered = storage
        .write_back_block(&sys, &write_back("work"))
        .unwrap_err();
    assert_eq!(covered.code, AgentErrorCode::Conflict);
    assert_eq!(
        covered.message,
        "the scratch disk work has another filesystem mounted over its path /work"
    );
    assert_eq!(sys.calls(), ["covered /work"]);
    sys.unmount("/work", false).unwrap();
    // Unmounted: parked, and no longer a disk to write back.
    storage
        .unmount_block(
            &sys,
            &UnmountBlockRequest {
                generation: 1,
                name: "work".into(),
            },
        )
        .unwrap();
    let parked = storage
        .write_back_block(&sys, &write_back("work"))
        .unwrap_err();
    assert_eq!(parked.code, AgentErrorCode::NotFound);
}

#[test]
fn a_write_back_that_hangs_holds_no_other_disk_and_its_own_unmount_answers_busy() {
    let sys = Arc::new(FakeSys::default());
    let storage = Arc::new(
        Storage::new(Places::root(), None).with_write_back_wait(Duration::from_millis(40)),
    );
    storage
        .mount_block(&*sys, &disk("work", "/dev/vdb", "/work"))
        .unwrap();
    let (has_begun, release) = hang(&sys);
    let hung = {
        let (sys, storage) = (Arc::clone(&sys), Arc::clone(&storage));
        std::thread::spawn(move || storage.write_back_block(&*sys, &write_back("work")))
    };
    has_begun.recv().unwrap();
    // The list answers, and another disk is mounted, written back and unmounted.
    assert_eq!(storage.scratch_devices(), ["/dev/vdb"]);
    storage
        .mount_block(&*sys, &disk("other", "/dev/vdc", "/other"))
        .unwrap();
    storage
        .write_back_block(&*sys, &write_back("other"))
        .unwrap();
    let other = UnmountBlockRequest {
        generation: 1,
        name: "other".into(),
    };
    storage.unmount_block(&*sys, &other).unwrap();
    // The unmount of the disk that is written back waits its bound and answers busy; the
    // disk stays mounted.
    let unmount = UnmountBlockRequest {
        generation: 1,
        name: "work".into(),
    };
    let busy = storage.unmount_block(&*sys, &unmount).unwrap_err();
    assert_eq!(busy.code, agentrun_guest_wire::AgentErrorCode::Conflict);
    assert_eq!(
        busy.message,
        "the scratch disk work is busy: it is being written back"
    );
    assert_eq!(sys.top("/work").unwrap().source, "/dev/vdb");
    // The write-back ends: it answers, and the unmount works.
    release.send(()).unwrap();
    hung.join().unwrap().unwrap();
    storage.unmount_block(&*sys, &unmount).unwrap();
    assert!(sys.top("/work").unwrap().read_only, "parked");
}

#[test]
fn a_write_back_that_comes_while_one_runs_begins_after_it() {
    let sys = Arc::new(FakeSys::default());
    let storage = Arc::new(Storage::new(Places::root(), None));
    storage
        .mount_block(&*sys, &disk("work", "/dev/vdb", "/work"))
        .unwrap();
    sys.calls();
    let (has_begun, release) = hang(&sys);
    let call = |sys: &Arc<FakeSys>, storage: &Arc<Storage>| {
        let (sys, storage) = (Arc::clone(sys), Arc::clone(storage));
        std::thread::spawn(move || storage.write_back_block(&*sys, &write_back("work")))
    };
    let first = call(&sys, &storage);
    has_begun.recv().unwrap();
    // The guest writes, and asks again while the first still runs: a second syncfs begins
    // after the first ended, and two calls that waited together share it.
    let second = call(&sys, &storage);
    let third = call(&sys, &storage);
    std::thread::sleep(Duration::from_millis(30));
    assert_eq!(sys.calls(), ["syncfs /work"], "one runs, the others wait");
    release.send(()).unwrap();
    for call in [first, second, third] {
        call.join().unwrap().unwrap();
    }
    let after = sys.calls();
    assert!(
        !after.is_empty() && after.len() <= 2 && after.iter().all(|call| call == "syncfs /work"),
        "{after:?}"
    );
}

#[test]
fn a_write_back_without_a_name_syncs_the_filesystem_under_the_root_s_overlay() {
    use agentrun_guest_wire::AgentErrorCode;
    use agentrun_guest_wire::operations::WriteBackBlockRequest;
    let root = WriteBackBlockRequest::default();
    let sys = FakeSys::default();
    // A guest whose root is no disk: there is nothing under an overlay to write back.
    let storage = Storage::new(Places::root(), None);
    let none = storage.write_back_block(&sys, &root).unwrap_err();
    assert_eq!(none.code, AgentErrorCode::NotFound);

    let storage =
        Storage::new(Places::root(), None).with_root_device_of(Some("/dev/vda".to_owned()));
    sys.mount("/dev/vda", ROOT_DISK_PATH, "ext4", Flags::default(), "")
        .unwrap();
    sys.calls();
    // The disk under the overlay, not the overlay: a sync of a volatile overlay writes nothing.
    let answer = storage.write_back_block(&sys, &root).unwrap();
    assert_eq!(answer.name, None);
    assert_eq!(sys.calls(), [format!("syncfs {ROOT_DISK_PATH}")]);
    // Each call writes back what is dirty by then.
    storage.write_back_block(&sys, &root).unwrap();
    assert_eq!(sys.calls(), [format!("syncfs {ROOT_DISK_PATH}")]);
    // A device that fails is the call's failure, and no name of a disk is in the message.
    sys.broken.lock().push("/dev/vda".into());
    let failed = storage.write_back_block(&sys, &root).unwrap_err();
    assert_eq!(failed.code, AgentErrorCode::Internal);
    assert!(failed.message.contains("/dev/vda"), "{failed:?}");
    sys.broken.lock().clear();
    // Another filesystem over the path: the root's own disk is not the one on top.
    sys.mount("tmpfs", ROOT_DISK_PATH, "tmpfs", Flags::default(), "")
        .unwrap();
    sys.calls();
    let covered = storage.write_back_block(&sys, &root).unwrap_err();
    assert_eq!(covered.code, AgentErrorCode::Conflict);
    assert!(covered.message.contains(ROOT_DISK_PATH), "{covered:?}");
    // A disk of the same guest is written back by name, as before.
    storage
        .mount_block(&sys, &disk("work", "/dev/vdb", "/work"))
        .unwrap();
    sys.calls();
    storage.write_back_block(&sys, &write_back("work")).unwrap();
    assert_eq!(sys.calls(), ["syncfs /work"]);
}
